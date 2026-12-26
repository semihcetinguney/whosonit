//! Codex, in its app and in the terminal.
//!
//! Every chat has a file in `sessions/<year>/<month>/<day>/`, and `session_index.jsonl` has the titles.
//! Nothing else in the folder is opened. Older chats are compressed, and those are never active.

mod plan;
mod rollout;
mod tools;

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use serde::Deserialize;

use super::{jsonl::Follower, Reader};
use crate::{
    model::{Agent, Source, Status, Subagent, Target, Tool},
    platform::{self, Process},
};
use rollout::{Facts, Meta, Rollout, Turn};

/// Looking through all folders is the slow part, so that is not done every time.
const LIST_EVERY_MS: i64 = 3_000;
/// How many chats to follow: the ones that were written to last, subagents included.
const FILES: usize = 40;

#[derive(Default)]
struct Known {
    files: HashMap<PathBuf, Rollout>,
    listed_at: Option<i64>,
    titles: HashMap<String, String>,
    index: Follower,
}

pub struct CodexReader {
    home: Option<PathBuf>,
    known: Mutex<Known>,
    processes: fn() -> Option<Vec<Process>>,
}

#[derive(Deserialize)]
struct Title {
    id: String,
    thread_name: Option<String>,
}

impl CodexReader {
    pub fn new() -> Self {
        let home = std::env::var_os("CODEX_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".codex")));
        Self {
            home,
            known: Mutex::default(),
            processes: || platform::processes_named("codex"),
        }
    }
}

impl Reader for CodexReader {
    fn name(&self) -> &'static str {
        "Codex"
    }

    fn tool(&self) -> Option<Tool> {
        Some(Tool::Codex)
    }

    fn read(&self, now: i64) -> Result<Vec<Agent>, String> {
        let Some(home) = &self.home else { return Ok(vec![]) };
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.update(home, now).map_err(|e| e.to_string())?;
        let running = Running((self.processes)());

        let chats: Vec<(&Meta, &Facts)> = known
            .files
            .values()
            .filter_map(|r| Some((r.facts.meta.as_ref()?, &r.facts)))
            .collect();
        let parents: HashMap<&str, &str> = chats
            .iter()
            .filter_map(|(m, _)| Some((m.id.as_str(), m.parent_thread_id.as_deref()?)))
            .collect();

        let mut subagents: HashMap<&str, Vec<Subagent>> = HashMap::new();
        for (meta, facts) in &chats {
            // Codex also starts chats of its own, to review approvals. Those are not subagents.
            if meta.parent_thread_id.is_none() || meta.thread_source.as_deref() != Some("subagent") {
                continue;
            }
            let Some(source) = source(&meta.originator) else {
                continue;
            };
            if let Some(subagent) = subagent(meta, facts, running.is_live(source, facts)) {
                subagents
                    .entry(top_parent(&meta.id, &parents))
                    .or_default()
                    .push(subagent);
            }
        }

        let mut agents = Vec::new();
        for (meta, facts) in &chats {
            if meta.parent_thread_id.is_some() || !is_safe_id(&meta.id) {
                continue;
            }
            let Some(source) = source(&meta.originator) else {
                continue;
            };
            let mut subagents = subagents.remove(meta.id.as_str()).unwrap_or_default();
            subagents.sort_by(|a, b| (a.started_at, &a.id).cmp(&(b.started_at, &b.id)));
            let title = known.titles.get(&meta.id).map(String::as_str);
            agents.extend(agent(meta, facts, source, title, subagents, &running));
        }
        Ok(agents)
    }
}

impl Known {
    fn update(&mut self, home: &Path, now: i64) -> io::Result<()> {
        if self.listed_at.is_none_or(|at| now - at >= LIST_EVERY_MS) {
            let latest = latest_files(&home.join("sessions"))?;
            self.listed_at = Some(now);
            self.files.retain(|path, _| latest.contains(path));
            for path in latest {
                self.files.entry(path).or_default();
            }
        }
        // A file that can't be read now is tried again next time.
        for (path, rollout) in &mut self.files {
            let _ = rollout.update(path);
        }
        let _ = self.index.read_new(
            &home.join("session_index.jsonl"),
            &mut self.titles,
            HashMap::clear,
            |titles, line| {
                // A new title is added at the end, so the last one counts.
                if let Ok(title) = serde_json::from_slice::<Title>(line) {
                    if let Some(name) = title.thread_name.filter(|n| !n.trim().is_empty()) {
                        titles.insert(title.id, name.trim().to_string());
                    }
                }
            },
        );
        Ok(())
    }
}

/// A chat stays in the folder of the day it started, so all days have to be checked.
fn latest_files(sessions: &Path) -> io::Result<Vec<PathBuf>> {
    fn add(folder: &Path, depth: u8, found: &mut Vec<(SystemTime, PathBuf)>) -> io::Result<()> {
        for entry in fs::read_dir(folder)?.flatten() {
            let path = entry.path();
            if depth > 0 {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    let _ = add(&path, depth - 1, found);
                }
            } else if path.extension().is_some_and(|e| e == "jsonl") {
                // Windows keeps an old time in the folder while a file is open, so ask the file itself.
                if let Ok(time) = fs::metadata(&path).and_then(|m| m.modified()) {
                    found.push((time, path));
                }
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    match add(sessions, 3, &mut found) {
        // Codex is not installed, or was never used.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        result => result?,
    }
    found.sort_by(|a, b| b.cmp(a));
    Ok(found.into_iter().take(FILES).map(|(_, path)| path).collect())
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn source(originator: &str) -> Option<Source> {
    match originator {
        "Codex Desktop" | "codex_work_desktop" => Some(Source::CodexApp),
        "codex-tui" | "codex_cli_rs" | "codex_exec" => Some(Source::CodexCli),
        _ => None,
    }
}

/// Follows subagents of subagents up to the chat that the user started.
fn top_parent<'a>(id: &'a str, parents: &HashMap<&'a str, &'a str>) -> &'a str {
    let mut current = id;
    // The limit is only there in case the chats form a circle.
    for _ in 0..16 {
        match parents.get(current) {
            Some(parent) => current = parent,
            None => break,
        }
    }
    current
}

/// The Codex programs that run now. None if that is not known.
struct Running(Option<Vec<Process>>);

fn is_from_app(process: &Process) -> bool {
    process
        .parent
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case("ChatGPT.exe") || ["ChatGPT.app", "Codex.app"].contains(&p))
}

impl Running {
    /// Codex does not record it when it is closed in the middle of a turn. Such a turn is left over
    /// from before every Codex that runs now.
    fn is_live(&self, source: Source, facts: &Facts) -> bool {
        let Some(processes) = &self.0 else { return true };
        processes
            .iter()
            .any(|p| is_from_app(p) == (source == Source::CodexApp) && p.started_at <= facts.last_at)
    }

    /// The terminal program of a chat. Codex does not record which one it is, so with several open
    /// this takes the one that started last before the chat did.
    fn terminal(&self, facts: &Facts) -> Option<u32> {
        let in_terminal = |p: &&Process| {
            // Codex also starts helpers of its own.
            let helper = p
                .parent
                .as_deref()
                .is_none_or(|n| n.eq_ignore_ascii_case("codex.exe") || n == "codex");
            !helper && !is_from_app(p) && p.started_at <= facts.last_at
        };
        let found = || self.0.iter().flatten().filter(in_terminal);
        found()
            .filter(|p| p.started_at <= facts.created_at)
            .max_by_key(|p| p.started_at)
            .or_else(|| found().max_by_key(|p| p.started_at))
            .map(|p| p.pid)
    }
}

fn subagent(meta: &Meta, facts: &Facts, live: bool) -> Option<Subagent> {
    if facts.turn != Turn::Open || !live {
        return None;
    }
    let (status, action, since) = match facts.approval() {
        Some(approval) => (Status::NeedsInput, approval, facts.last_at),
        None => (Status::Working, facts.action(), facts.turn_at),
    };
    // Such as /root/check_prices.
    let task = meta.agent_path.as_deref().and_then(|p| p.rsplit('/').next());
    let name = task.filter(|t| !t.is_empty()).or(meta.agent_nickname.as_deref());
    let title = name.unwrap_or("subagent").replace('_', " ");
    let mut letters = title.chars();
    let title = letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default();
    Some(Subagent {
        id: format!("codex:{}", meta.id),
        title,
        action: action.into(),
        step: facts.plan.current(),
        status,
        started_at: facts.turn_at,
        status_since: since,
    })
}

fn agent(
    meta: &Meta,
    facts: &Facts,
    source: Source,
    title: Option<&str>,
    subagents: Vec<Subagent>,
    running: &Running,
) -> Option<Agent> {
    let live = running.is_live(source, facts);
    let open = facts.turn == Turn::Open;
    let blocked = subagents.iter().find(|s| s.status == Status::NeedsInput);
    let (status, action, since) = match (&facts.turn, &facts.question, facts.approval()) {
        (Turn::Failed(text, at), _, _) => (Status::Error, *text, *at),
        (_, Some((question, at)), _) if live => (Status::NeedsInput, question.as_str(), *at),
        (Turn::Open, _, Some(approval)) if live => (Status::NeedsInput, approval, facts.last_at),
        _ if blocked.is_some() => {
            let blocked = blocked?;
            (Status::NeedsInput, blocked.action.as_str(), blocked.status_since)
        }
        (Turn::Open, _, _) if live => (Status::Working, facts.action(), facts.turn_at),
        _ if !subagents.is_empty() => (Status::Working, "Waiting for subagents", facts.turn_at),
        (Turn::Done(at), _, _) => (Status::Done, facts.reply.as_deref().unwrap_or("Finished"), *at),
        // Interrupted, never started, or cut off when Codex was closed.
        _ => return None,
    };
    let folder = meta.cwd.rsplit(['/', '\\']).find(|p| !p.is_empty());
    let title = match (title.or(facts.first_prompt()), folder) {
        (Some(title), _) => title.to_string(),
        (None, Some(folder)) => format!("Chat in {folder}"),
        (None, None) => "Codex chat".into(),
    };
    let target = match source {
        Source::CodexApp => Target::Link {
            url: format!("codex://threads/{}", meta.id),
        },
        _ => running
            .terminal(facts)
            .map_or(Target::Closed, |pid| Target::Window { pid }),
    };
    let action = action.to_string();
    Some(Agent {
        info: Subagent {
            id: format!("codex:{}", meta.id),
            title,
            action,
            step: facts.plan.current().filter(|_| status != Status::Done),
            status,
            started_at: facts.turn_at,
            status_since: since,
        },
        source,
        subagents: if open || status != Status::Error {
            subagents
        } else {
            vec![]
        },
        target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const START: i64 = 1_893_492_000_000; // 2030-01-01T10:00:00Z

    fn process(pid: u32, started_at: i64, parent: &str) -> Process {
        Process {
            pid,
            started_at,
            parent: Some(parent.into()),
        }
    }

    fn both_open() -> Option<Vec<Process>> {
        Some(vec![
            process(1, START - 9000, "ChatGPT.exe"),
            process(2, START - 9000, "node.exe"),
            process(3, START - 5000, "node.exe"),
            process(4, START - 4000, "codex.exe"),
            process(5, START + 60_000, "node.exe"),
        ])
    }

    struct Fixture {
        dir: tempfile::TempDir,
        reader: CodexReader,
    }

    impl Fixture {
        fn new(processes: fn() -> Option<Vec<Process>>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let reader = CodexReader {
                home: Some(dir.path().into()),
                known: Mutex::default(),
                processes,
            };
            Self { dir, reader }
        }

        fn chat(&self, id: &str, originator: &str, extra: Value, events: &[Value]) {
            let folder = self.dir.path().join("sessions/2030/01/01");
            fs::create_dir_all(&folder).unwrap();
            let mut meta =
                json!({"id": id, "originator": originator, "thread_source": "user", "cwd": "C:\\code\\shop"});
            meta.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let mut lines = vec![json!({"timestamp": "2030-01-01T10:00:00Z", "type": "session_meta", "payload": meta})];
            for (i, event) in events.iter().enumerate() {
                let kind = if event["call_id"].is_string() {
                    "response_item"
                } else {
                    "event_msg"
                };
                lines.push(
                    json!({"timestamp": format!("2030-01-01T10:00:{:02}Z", i + 1), "type": kind, "payload": event}),
                );
            }
            let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
            fs::write(folder.join(format!("rollout-{id}.jsonl")), text).unwrap();
        }

        fn read(&self) -> Vec<Agent> {
            self.reader.read(START + 10_000).unwrap()
        }
    }

    fn started() -> Value {
        json!({"type": "task_started"})
    }

    fn finished() -> Value {
        json!({"type": "task_complete", "last_agent_message": "All good"})
    }

    #[test]
    fn shows_a_working_chat_with_its_latest_title() {
        let f = Fixture::new(both_open);
        let call = json!({"type": "custom_tool_call", "name": "exec", "call_id": "a", "input": "tools.exec_command({cmd:\"npm test\"})"});
        f.chat("a-1", "Codex Desktop", json!({}), &[started(), call]);
        fs::write(
            f.dir.path().join("session_index.jsonl"),
            "{\"id\":\"a-1\",\"thread_name\":\"Old\"}\n{\"id\":\"a-1\",\"thread_name\":\"Fix the shop\"}\n",
        )
        .unwrap();
        let agent = &f.read()[0];
        assert_eq!(agent.info.title, "Fix the shop");
        assert_eq!(agent.info.action, "Running npm test");
        assert_eq!(
            (agent.info.status, agent.info.started_at),
            (Status::Working, START + 1000)
        );
        assert_eq!(agent.source, Source::CodexApp);
        assert_eq!(
            agent.target,
            Target::Link {
                url: "codex://threads/a-1".into()
            }
        );
    }

    #[test]
    fn finds_the_terminal_that_was_open_when_the_chat_started() {
        let f = Fixture::new(both_open);
        f.chat("c-1", "codex-tui", json!({}), &[started()]);
        let agent = &f.read()[0];
        assert_eq!(agent.info.title, "Chat in shop");
        assert_eq!(agent.target, Target::Window { pid: 3 });
    }

    #[test]
    fn hides_a_turn_that_was_cut_off_and_keeps_finished_ones() {
        let f = Fixture::new(|| Some(vec![process(1, START + 60_000, "ChatGPT.exe")]));
        f.chat("a-1", "Codex Desktop", json!({}), &[started()]);
        f.chat("c-1", "codex-tui", json!({}), &[started(), finished()]);
        let agents = f.read();
        assert_eq!(agents.len(), 1);
        assert_eq!(
            (agents[0].info.status, &*agents[0].info.action),
            (Status::Done, "All good")
        );
        assert_eq!(agents[0].target, Target::Closed);
    }

    #[test]
    fn puts_running_subagents_under_the_chat_that_the_user_started() {
        let f = Fixture::new(both_open);
        let sub = |parent: &str, task: &str| json!({"parent_thread_id": parent, "thread_source": "subagent", "agent_path": format!("/root/{task}")});
        f.chat("p", "Codex Desktop", json!({}), &[started(), finished()]);
        f.chat("s-1", "Codex Desktop", sub("p", "check_prices"), &[started()]);
        f.chat("s-2", "Codex Desktop", sub("s-1", "deeper"), &[started()]);
        f.chat("s-3", "Codex Desktop", sub("p", "ready"), &[started(), finished()]);
        f.chat(
            "g",
            "Codex Desktop",
            json!({"parent_thread_id": "p", "thread_source": "guardian_review"}),
            &[started()],
        );
        let agents = f.read();
        assert_eq!(agents.len(), 1);
        assert_eq!(
            (agents[0].info.status, &*agents[0].info.action),
            (Status::Working, "Waiting for subagents")
        );
        let titles: Vec<_> = agents[0].subagents.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Check prices", "Deeper"]);
    }

    #[test]
    fn a_question_needs_input_also_after_the_turn() {
        let f = Fixture::new(both_open);
        let ask = json!({"type": "function_call", "name": "request_user_input_async", "call_id": "q",
            "arguments": "{\"questions\":[{\"title\":\"Which color?\"}]}"});
        f.chat("a-1", "Codex Desktop", json!({}), &[started(), ask, finished()]);
        let info = &f.read()[0].info;
        assert_eq!((info.status, &*info.action), (Status::NeedsInput, "Which color?"));
    }

    #[test]
    fn is_empty_without_codex() {
        let f = Fixture::new(|| None);
        assert!(f.read().is_empty());
    }
}
