//! GitHub Copilot, in its app and in the terminal.
//!
//! Every session has a folder in `session-state/`. Only `events.jsonl` and `workspace.yaml` in it are
//! opened, and the names of the lock files are read. The databases next to it hold sign-in data, so
//! those are never opened.

mod events;
mod todos;
mod tools;

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use super::{text::shorten, Reader};
use crate::{
    model::{Agent, Source, Status, Subagent, Target, Tool},
    platform::{self, Process},
};
use events::{Facts, Log, Turn};

/// Looking through all folders is the slow part, so that is not done every time.
const LIST_EVERY_MS: i64 = 3_000;
/// How many sessions to follow: the ones that were written to last.
const SESSIONS: usize = 30;

/// What `workspace.yaml` says about a session.
#[derive(Debug, Default, PartialEq)]
struct Workspace {
    client: Option<String>,
    name: Option<String>,
    cwd: Option<String>,
}

#[derive(Default)]
struct Session {
    log: Log,
    workspace: Workspace,
    workspace_changed: Option<SystemTime>,
    /// The processes that say they have this session open. One that crashed stays in the list.
    opened_by: Vec<u32>,
}

#[derive(Default)]
struct Known {
    sessions: HashMap<PathBuf, Session>,
    listed_at: Option<i64>,
}

pub struct CopilotReader {
    home: Option<PathBuf>,
    known: Mutex<Known>,
    processes: fn() -> Option<Vec<Process>>,
}

/// Every program that Copilot can run as. The app has its own, and older versions of the CLI run in Node.js.
fn processes() -> Option<Vec<Process>> {
    let mut all = Vec::new();
    for name in ["copilot", "copilot-runtime", "node"] {
        all.extend(platform::processes_named(name)?);
    }
    Some(all)
}

impl CopilotReader {
    pub fn new() -> Self {
        let home = std::env::var_os("COPILOT_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".copilot")));
        Self {
            home,
            known: Mutex::default(),
            processes,
        }
    }
}

impl Reader for CopilotReader {
    fn name(&self) -> &'static str {
        "GitHub Copilot"
    }

    fn tool(&self) -> Option<Tool> {
        Some(Tool::Copilot)
    }

    fn read(&self, now: i64) -> Result<Vec<Agent>, String> {
        let Some(home) = &self.home else { return Ok(vec![]) };
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.update(home, now).map_err(|e| e.to_string())?;
        if known.sessions.is_empty() {
            return Ok(vec![]);
        }
        let running = Running((self.processes)());
        let agents = known.sessions.iter().filter_map(|(folder, session)| {
            let id = folder.file_name()?.to_str().filter(|id| is_safe_id(id))?;
            session.agent(id, &running)
        });
        Ok(agents.collect())
    }
}

impl Known {
    fn update(&mut self, home: &Path, now: i64) -> io::Result<()> {
        if self.listed_at.is_none_or(|at| now - at >= LIST_EVERY_MS) {
            let latest = latest_sessions(&home.join("session-state"))?;
            self.listed_at = Some(now);
            self.sessions.retain(|folder, _| latest.contains(folder));
            for folder in latest {
                self.sessions.entry(folder).or_default();
            }
        }
        for (folder, session) in &mut self.sessions {
            session.update(folder);
        }
        Ok(())
    }
}

/// Sessions without events are not listed. Copilot makes those for its own use.
fn latest_sessions(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(folder) {
        // Copilot is not installed, or was never used.
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        entries => entries?,
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            // Windows keeps an old time in the folder while a file is open, so ask the file itself.
            let events = fs::metadata(entry.path().join("events.jsonl")).ok()?;
            Some((events.modified().ok()?, entry.path()))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    Ok(found.into_iter().take(SESSIONS).map(|(_, path)| path).collect())
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Reads the few simple values that we need. The file has no nesting around them.
fn parse_workspace(yaml: &str) -> Workspace {
    let value = |key: &str| {
        let mut lines = yaml.lines();
        let rest = lines.find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?.trim();
        let text = if rest.starts_with(['|', '>']) {
            // The text is on the next lines. The first one is enough.
            lines.map(str::trim).find(|l| !l.is_empty())?.to_string()
        } else if let Some(inside) = rest.strip_prefix('\'') {
            inside.strip_suffix('\'').unwrap_or(inside).replace("''", "'")
        } else if rest.starts_with('"') {
            // Text in double quotes is written as in JSON, apart from rare characters.
            serde_json::from_str(rest).unwrap_or_else(|_| rest.trim_matches('"').to_string())
        } else {
            rest.to_string()
        };
        let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
        (line != "null" && line != "~").then(|| line.to_string())
    };
    Workspace {
        // A session can move between the app and the terminal.
        client: value("last_client_name").or_else(|| value("client_name")),
        name: value("name"),
        cwd: value("cwd"),
    }
}

/// The programs that run now. None if that is not known.
struct Running(Option<Vec<Process>>);

impl Running {
    /// The process that has a session open in a terminal.
    fn terminal(&self, session: &Session) -> Option<&Process> {
        let processes = self.0.iter().flatten();
        processes.into_iter().find(|p| session.opened_by.contains(&p.pid))
    }

    /// Copilot does not record it when it crashes in the middle of a turn. Such a turn is left over
    /// from before every Copilot that runs now.
    fn is_live(&self, source: Source, session: &Session) -> bool {
        let Some(processes) = &self.0 else { return true };
        let last_at = session.log.facts.last_at;
        if source == Source::CopilotCli {
            return self.terminal(session).is_some_and(|p| p.started_at <= last_at);
        }
        processes.iter().any(|p| {
            let from_app = p
                .parent
                .as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case("github.exe") || n == "GitHub Copilot.app");
            from_app && p.started_at <= last_at
        })
    }
}

impl Session {
    /// A file that can't be read now is tried again next time.
    fn update(&mut self, folder: &Path) {
        let _ = self.log.update(&folder.join("events.jsonl"));

        let path = folder.join("workspace.yaml");
        let changed = fs::metadata(&path).and_then(|m| m.modified()).ok();
        if changed.is_some() && changed != self.workspace_changed {
            if let Ok(yaml) = fs::read_to_string(&path) {
                self.workspace = parse_workspace(&yaml);
                self.workspace_changed = changed;
            }
        }
        if let Ok(files) = fs::read_dir(folder) {
            // Such as inuse.1234.lock
            let pid = |name: &str| name.strip_prefix("inuse.")?.strip_suffix(".lock")?.parse().ok();
            self.opened_by = files.flatten().filter_map(|f| pid(f.file_name().to_str()?)).collect();
        }
    }

    fn source(&self) -> Option<Source> {
        match self.workspace.client.as_deref()? {
            "github/autopilot" => Some(Source::CopilotApp),
            "github/cli" => Some(Source::CopilotCli),
            // Such as the app looking for plugins.
            _ => None,
        }
    }

    fn title(&self) -> String {
        let folder = self.workspace.cwd.as_deref();
        let folder = folder.and_then(|c| c.rsplit(['/', '\\']).find(|p| !p.is_empty()));
        let name = self.workspace.name.as_deref();
        match (name.or(self.log.facts.first_prompt.as_deref()), folder) {
            // Until Copilot has a name for it, this is the whole message of the user.
            (Some(name), _) => shorten(name, 80),
            (None, Some(folder)) => format!("Chat in {folder}"),
            (None, None) => "Copilot chat".into(),
        }
    }

    fn agent(&self, id: &str, running: &Running) -> Option<Agent> {
        let source = self.source()?;
        let facts = &self.log.facts;
        let live = running.is_live(source, self);
        let subagents = if live { subagents(id, facts) } else { vec![] };
        let blocked = subagents.iter().find(|s| s.status == Status::NeedsInput);

        let (status, action, since) = match (&facts.turn, facts.work.needs(), blocked) {
            (Turn::Failed(text, at), _, _) => (Status::Error, *text, *at),
            (Turn::Open, Some((text, at)), _) if live => (Status::NeedsInput, text, at),
            (_, _, Some(sub)) => (Status::NeedsInput, sub.action.as_str(), sub.status_since),
            (Turn::Open, _, _) if live && subagents.is_empty() => (Status::Working, facts.work.action(), facts.turn_at),
            _ if !subagents.is_empty() => (Status::Working, "Waiting for subagents", facts.turn_at),
            (Turn::Done(at), _, _) => (Status::Done, facts.reply.as_deref().unwrap_or("Finished"), *at),
            // Interrupted, never started, or cut off when Copilot crashed.
            _ => return None,
        };
        let target = match source {
            Source::CopilotApp => Target::Link {
                url: format!("ghapp://sessions/{id}"),
            },
            _ => running
                .terminal(self)
                .map_or(Target::Closed, |p| Target::Window { pid: p.pid }),
        };
        let info = Subagent {
            id: format!("copilot:{id}"),
            title: self.title(),
            action: action.into(),
            step: facts.todos.current().filter(|_| status != Status::Done),
            status,
            started_at: facts.turn_at,
            status_since: since,
        };
        Some(Agent {
            info,
            source,
            subagents: if status == Status::Error { vec![] } else { subagents },
            target,
        })
    }
}

fn subagents(id: &str, facts: &Facts) -> Vec<Subagent> {
    let subagents = facts.subagents.iter().map(|sub| {
        let (status, action, since) = match sub.work.needs() {
            Some((text, at)) => (Status::NeedsInput, text, at),
            None => (Status::Working, sub.work.action(), sub.started_at),
        };
        Subagent {
            id: format!("copilot:{id}:{}", sub.id),
            title: sub.title.clone(),
            action: action.into(),
            // Subagents work on the list of Copilot itself.
            step: None,
            status,
            started_at: sub.started_at,
            status_since: since,
        }
    });
    subagents.collect()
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
            process(1, START - 9000, "github.exe"),
            process(2, START - 9000, "node.exe"),
        ])
    }

    struct Fixture {
        dir: tempfile::TempDir,
        reader: CopilotReader,
    }

    impl Fixture {
        fn new(processes: fn() -> Option<Vec<Process>>) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let reader = CopilotReader {
                home: Some(dir.path().into()),
                known: Mutex::default(),
                processes,
            };
            Self { dir, reader }
        }

        fn session(&self, id: &str, workspace: &str, events: &[(&str, Value)]) -> PathBuf {
            let folder = self.dir.path().join("session-state").join(id);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("workspace.yaml"), workspace).unwrap();
            let line = |(i, (kind, data)): (usize, &(&str, Value))| {
                let mut event =
                    json!({"type": kind, "timestamp": format!("2030-01-01T10:00:{:02}Z", i + 1), "data": data});
                if data["agent"].is_string() {
                    event["agentId"] = data["agent"].clone();
                }
                format!("{event}\n")
            };
            let text: String = events.iter().enumerate().map(line).collect();
            fs::write(folder.join("events.jsonl"), text).unwrap();
            folder
        }

        fn read(&self) -> Vec<Agent> {
            self.reader.read(START + 10_000).unwrap()
        }
    }

    const APP: &str = "client_name: github/autopilot\nname: Fix the shop\n";
    const CLI: &str = "client_name: github/cli\ncwd: C:\\code\\shop\n";

    fn asks() -> (&'static str, Value) {
        ("user.message", json!({"content": "Fix the cart total"}))
    }

    fn answers() -> [(&'static str, Value); 2] {
        [
            ("assistant.message", json!({"content": "All good"})),
            ("assistant.turn_end", json!({})),
        ]
    }

    #[test]
    fn shows_a_session_of_the_app_with_a_link() {
        let f = Fixture::new(both_open);
        f.session("a-1", APP, &[asks()]);
        let agent = &f.read()[0];
        assert_eq!(
            (agent.info.title.as_str(), agent.info.status),
            ("Fix the shop", Status::Working)
        );
        assert_eq!(agent.source, Source::CopilotApp);
        let url = "ghapp://sessions/a-1".to_string();
        assert_eq!(agent.target, Target::Link { url });
    }

    #[test]
    fn shows_a_session_in_a_terminal_that_is_still_open() {
        let f = Fixture::new(both_open);
        let open = f.session("c-1", CLI, &[asks()]);
        fs::write(open.join("inuse.2.lock"), "2").unwrap();
        // This one crashed. Its process is gone, but the lock file is still there.
        let crashed = f.session("c-2", CLI, &[asks()]);
        fs::write(crashed.join("inuse.99.lock"), "99").unwrap();
        let agents = f.read();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].info.title, "Fix the cart total");
        assert_eq!(agents[0].target, Target::Window { pid: 2 });
    }

    #[test]
    fn keeps_a_finished_session_after_the_terminal_closed() {
        let f = Fixture::new(both_open);
        let [message, end] = answers();
        f.session("c-1", CLI, &[asks(), message, end, ("session.shutdown", json!({}))]);
        let agent = &f.read()[0];
        assert_eq!((agent.info.status, &*agent.info.action), (Status::Done, "All good"));
        assert_eq!(agent.target, Target::Closed);
    }

    #[test]
    fn hides_a_turn_from_before_the_app_was_started_again() {
        let f = Fixture::new(|| Some(vec![process(1, START + 60_000, "github.exe")]));
        f.session("a-1", APP, &[asks()]);
        assert!(f.read().is_empty());
    }

    #[test]
    fn hides_sessions_that_copilot_makes_for_itself() {
        let f = Fixture::new(both_open);
        let plugins = "client_name: github-copilot-app-plugin-management\n";
        f.session("p-1", plugins, &[asks()]);
        assert!(f.read().is_empty());
    }

    #[test]
    fn a_background_subagent_keeps_the_session_active() {
        let f = Fixture::new(both_open);
        let started = json!({"agent": "s", "agentDescription": "Check prices", "executionMode": "background"});
        let [message, end] = answers();
        let mut events = vec![asks(), ("subagent.started", started), message, end];
        f.session("a-1", APP, &events);
        let agent = &f.read()[0];
        assert_eq!(
            (agent.info.status, &*agent.info.action),
            (Status::Working, "Waiting for subagents")
        );
        assert_eq!(agent.subagents[0].title, "Check prices");

        let request = json!({"agent": "s", "requestId": "r", "permissionRequest": {"kind": "url"}});
        events.push(("permission.requested", request));
        f.session("a-1", APP, &events);
        let agent = &f.read()[0];
        assert_eq!(
            (agent.info.status, &*agent.info.action),
            (Status::NeedsInput, "Asks to open a web page")
        );
        assert_eq!(agent.subagents[0].status, Status::NeedsInput);
    }

    #[test]
    fn reads_names_however_they_are_written() {
        let name = |yaml: &str| parse_workspace(yaml).name;
        assert_eq!(
            name("id: 1\nname: Fix: it\nuser_named: true").as_deref(),
            Some("Fix: it")
        );
        assert_eq!(name("name: 'PR #1: it''s ok'").as_deref(), Some("PR #1: it's ok"));
        assert_eq!(name("name: \"say \\\"hi\\\"\\nmore\"").as_deref(), Some("say \"hi\""));
        assert_eq!(name("name: |-\n  First\n  Second\ncwd: x").as_deref(), Some("First"));
        assert_eq!(name("user_named: false\nname: null"), None);
        let moved = parse_workspace("client_name: github/cli\nlast_client_name: github/autopilot\n");
        assert_eq!(moved.client.as_deref(), Some("github/autopilot"));
    }

    #[test]
    fn is_empty_without_copilot() {
        let f = Fixture::new(|| None);
        assert!(f.read().is_empty());
    }
}
