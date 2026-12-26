//! Claude Code, in the Code tab of the Claude app and in the terminal.
//!
//! Each running session has a status file, `sessions/<pid>.json`. The transcript in `projects/`
//! adds the title, the current action and errors. Nothing else in the folder is opened.

mod tools;
mod transcript;

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;

use super::Reader;
use crate::{
    model::{Agent, Source, Status, Subagent, Target, Tool},
    platform,
};
use transcript::{Facts, Transcript};

/// A subagent that was cut off never gets marked as finished. Hide it once it has been silent for this long.
const SUBAGENT_SILENT: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    pid: u32,
    session_id: String,
    #[serde(default)]
    cwd: String,
    started_at: i64,
    /// When the system started the process. On Windows this tells a session from a later process with the same number.
    proc_start: Option<String>,
    entrypoint: Option<String>,
    name: Option<String>,
    name_source: Option<String>,
    status: Option<String>,
    status_updated_at: Option<i64>,
    waiting_for: Option<String>,
}

#[derive(Deserialize)]
struct SubagentInfo {
    description: Option<String>,
    #[serde(default)]
    finished: Option<bool>,
}

#[derive(Default)]
struct Known {
    session: Option<Session>,
    path: Option<PathBuf>,
    transcript: Transcript,
    subagents: HashMap<String, Transcript>,
    finished: HashSet<String>,
}

pub struct ClaudeReader {
    home: Option<PathBuf>,
    history: Mutex<History>,
    /// By status file name.
    known: Mutex<HashMap<String, Known>>,
    is_running: fn(&Session) -> bool,
}

fn is_running(session: &Session) -> bool {
    let started = session.proc_start.as_deref().and_then(|s| s.parse().ok());
    platform::is_running(session.pid, started, session.started_at)
}

fn millis(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

impl ClaudeReader {
    pub fn new() -> Self {
        let home = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".claude")));
        Self {
            home,
            history: Mutex::default(),
            known: Mutex::default(),
            is_running,
        }
    }
}

impl Reader for ClaudeReader {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    fn tool(&self) -> Option<Tool> {
        Some(Tool::ClaudeCode)
    }

    fn read(&self, now: i64) -> Result<Vec<Agent>, String> {
        let Some(home) = &self.home else { return Ok(vec![]) };
        let files = match fs::read_dir(home.join("sessions")) {
            Ok(files) => Some(files),
            // Nothing is running, or Claude Code is not installed.
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.to_string()),
        };
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let mut agents = Vec::new();
        let mut seen = HashSet::new();
        for file in files.into_iter().flatten().flatten() {
            let path = file.path();
            // The folder also holds keys. Only the status files are ours to read.
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let name = file.file_name().to_string_lossy().into_owned();
            let entry = known.entry(name.clone()).or_default();
            seen.insert(name);
            // A file that is just being written can't be read. Keep what we knew for a moment.
            if let Some(session) = fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Session>(&b).ok())
            {
                if entry
                    .session
                    .as_ref()
                    .is_some_and(|s| s.session_id != session.session_id)
                {
                    *entry = Known::default();
                }
                entry.session = Some(session);
            }
            agents.extend(entry.agent(home, now, self.is_running));
        }
        known.retain(|name, _| seen.contains(name));

        // Sessions in the list already, and the processes of the open ones that wait for a new message.
        let active: HashSet<_> = agents.iter().map(|a| a.info.id.clone()).collect();
        let open = known
            .values()
            .filter_map(|k| k.session.as_ref())
            .filter(|s| (self.is_running)(s));
        let open: HashMap<_, _> = open.map(|s| (s.session_id.clone(), s.pid)).collect();
        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        agents.extend(
            history
                .finished(home, now, &open)
                .filter(|a| !active.contains(&a.info.id)),
        );
        Ok(agents)
    }
}

/// Transcripts that were written to last. They also cover sessions that are closed by now.
#[derive(Default)]
struct History {
    files: HashMap<PathBuf, Transcript>,
    listed_at: Option<i64>,
}

impl History {
    /// Looking through all folders is the slow part, so that is not done every time.
    const LIST_EVERY_MS: i64 = 5_000;
    /// More than are shown, because some are still active or were interrupted.
    const FILES: usize = 30;

    fn finished<'a>(
        &'a mut self,
        home: &Path,
        now: i64,
        open: &'a HashMap<String, u32>,
    ) -> impl Iterator<Item = Agent> + 'a {
        if self.listed_at.is_none_or(|at| now - at >= Self::LIST_EVERY_MS) {
            self.listed_at = Some(now);
            let latest = latest_transcripts(home, Self::FILES);
            self.files.retain(|path, _| latest.contains(path));
            for path in latest {
                self.files.entry(path).or_default();
            }
        }
        self.files.iter_mut().filter_map(|(path, transcript)| {
            transcript.update(path).ok()?;
            let facts = &transcript.facts;
            let id = path.file_stem()?.to_str()?;
            let done_at = facts.done_at?;
            Some(Agent {
                info: Subagent {
                    id: format!("claude:{id}"),
                    title: title(None, facts.cwd.as_deref().unwrap_or_default(), facts),
                    action: facts.reply.clone().unwrap_or_else(|| "Finished".into()),
                    step: None,
                    status: Status::Done,
                    started_at: facts.turn_at.unwrap_or(done_at),
                    status_since: done_at,
                },
                source: source(facts.entrypoint.as_deref())?,
                subagents: vec![],
                target: open.get(id).map_or(Target::Closed, |pid| Target::Window { pid: *pid }),
            })
        })
    }
}

fn latest_transcripts(home: &Path, count: usize) -> Vec<PathBuf> {
    let folders = fs::read_dir(home.join("projects")).into_iter().flatten().flatten();
    let files = folders.flat_map(|d| fs::read_dir(d.path()).into_iter().flatten().flatten());
    let mut found: Vec<_> = files
        .filter(|f| f.path().extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found.into_iter().take(count).map(|(_, path)| path).collect()
}

fn source(entrypoint: Option<&str>) -> Option<Source> {
    match entrypoint? {
        "claude-desktop" => Some(Source::ClaudeCodeTab),
        "cli" => Some(Source::ClaudeCodeTerminal),
        _ => None,
    }
}

/// Claude names the folder after the working directory. If that changed, look everywhere.
fn find_transcript(home: &Path, session: &Session) -> Option<PathBuf> {
    let projects = home.join("projects");
    let file = format!("{}.jsonl", session.session_id);
    let folder: String = session
        .cwd
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let expected = projects.join(folder).join(&file);
    if expected.is_file() {
        return Some(expected);
    }
    fs::read_dir(projects)
        .ok()?
        .flatten()
        .map(|d| d.path().join(&file))
        .find(|p| p.is_file())
}

impl Known {
    fn agent(&mut self, home: &Path, now: i64, is_running: fn(&Session) -> bool) -> Option<Agent> {
        let session = self.session.clone()?;
        let source = source(session.entrypoint.as_deref())?;
        let status = session.status.as_deref()?;
        if !is_safe_id(&session.session_id) || !is_running(&session) {
            return None;
        }

        if self.path.is_none() {
            self.path = find_transcript(home, &session);
        }
        if let Some(path) = &self.path {
            if self.transcript.update(path).is_err() {
                self.path = None;
            }
        }
        let facts = &self.transcript.facts;
        let changed = session.status_updated_at.unwrap_or(session.started_at);
        let (status, since) = match (status, &facts.error) {
            ("busy", _) => (Status::Working, changed),
            ("waiting", _) => (Status::NeedsInput, changed),
            ("idle", Some((_, at))) => (Status::Error, *at),
            _ => return None,
        };
        // A derived name is only the folder with a code behind it.
        let name = session
            .name
            .as_deref()
            .filter(|_| session.name_source.as_deref() != Some("derived"));
        let title = title(name, &session.cwd, facts);
        let started_at = facts.turn_at.unwrap_or(changed).max(session.started_at);

        let subagents = if status == Status::Error {
            vec![]
        } else {
            self.running_subagents(&session, now)
        };
        let facts = &self.transcript.facts;
        let action = match (status, &facts.error) {
            (Status::NeedsInput, _) => waiting_text(session.waiting_for.as_deref(), facts),
            (Status::Error, Some((text, _))) => text.clone(),
            _ if facts.turn_ended() && !subagents.is_empty() => "Waiting for subagents".into(),
            _ => facts.action().into(),
        };
        Some(Agent {
            info: Subagent {
                id: format!("claude:{}", session.session_id),
                title,
                action,
                step: facts.step(),
                status,
                started_at,
                status_since: since,
            },
            source,
            subagents,
            target: Target::Window { pid: session.pid },
        })
    }

    fn running_subagents(&mut self, session: &Session, now: i64) -> Vec<Subagent> {
        let Some(folder) = self.path.as_ref().map(|p| p.with_extension("").join("subagents")) else {
            return vec![];
        };
        let Ok(files) = fs::read_dir(&folder) else {
            return vec![];
        };
        let mut found = Vec::new();
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".meta.json") else {
                continue;
            };
            if self.finished.contains(id) {
                continue;
            }
            let Some(info) = fs::read(file.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<SubagentInfo>(&b).ok())
            else {
                continue;
            };
            let path = folder.join(format!("{id}.jsonl"));
            let written = fs::metadata(&path).and_then(|m| m.modified()).map_or(0, millis);
            // From before this session was reopened, so it can't be running anymore.
            let left_over = written < session.started_at;
            if info.finished == Some(true) || left_over {
                self.finished.insert(id.to_string());
                self.subagents.remove(id);
                continue;
            }
            if now - written > SUBAGENT_SILENT.as_millis() as i64 {
                continue;
            }
            let transcript = self.subagents.entry(id.to_string()).or_default();
            let _ = transcript.update(&path);
            let started_at = transcript.facts.first_at.unwrap_or(written);
            found.push(Subagent {
                id: format!("claude:{}:{id}", session.session_id),
                title: info
                    .description
                    .filter(|d| !d.trim().is_empty())
                    .unwrap_or_else(|| "Subagent".into()),
                action: transcript.facts.action().into(),
                step: transcript.facts.step(),
                status: Status::Working,
                started_at,
                status_since: started_at,
            });
        }
        found.sort_by(|a, b| (a.started_at, &a.id).cmp(&(b.started_at, &b.id)));
        found
    }
}

fn title(name: Option<&str>, cwd: &str, facts: &Facts) -> String {
    let folder = cwd.rsplit(['/', '\\']).find(|p| !p.is_empty());
    match (facts.title().or(name.filter(|n| !n.trim().is_empty())), folder) {
        (Some(title), _) => title.to_string(),
        (None, Some(folder)) => format!("Session in {folder}"),
        (None, None) => "Claude session".into(),
    }
}

fn waiting_text(waiting_for: Option<&str>, facts: &Facts) -> String {
    match (waiting_for, facts.calls.first()) {
        // Permission is asked for one call at a time, starting with the oldest.
        (Some("permission prompt"), Some(call)) => call.asking.clone(),
        (Some("permission prompt"), None) => "Asks for permission".into(),
        (_, Some(call)) if call.asking == call.working => call.asking.clone(),
        _ => "Waiting for your answer".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const START: i64 = 1_893_492_000_000; // 2030-01-01T10:00:00Z

    struct Fixture {
        dir: tempfile::TempDir,
        reader: ClaudeReader,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let reader = ClaudeReader {
                home: Some(dir.path().into()),
                history: Mutex::default(),
                known: Mutex::default(),
                is_running: |s| s.pid != 999,
            };
            Self { dir, reader }
        }

        fn write(&self, path: &str, lines: &[Value]) {
            let path = self.dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
        }

        fn session(&self, pid: u32, extra: Value) {
            let mut s = json!({"pid": pid, "sessionId": "abc-1", "cwd": "C:\\code\\my.shop", "startedAt": START,
                "entrypoint": "cli", "name": "my-shop-1f", "nameSource": "derived", "statusUpdatedAt": START + 9000});
            s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            self.write(&format!("sessions/{pid}.json"), &[s]);
        }

        fn transcript(&self, last: Value) {
            self.write(
                "projects/C--code-my-shop/abc-1.jsonl",
                &[
                    json!({"type": "user", "timestamp": "2030-01-01T10:00:05Z", "origin": {"kind": "human"}, "message": {"content": "Hi"}}),
                    json!({"type": "ai-title", "aiTitle": "Fix the shop"}),
                    last,
                ],
            );
        }

        fn read(&self) -> Vec<Agent> {
            self.reader.read(START + 10_000).unwrap()
        }
    }

    fn edit() -> Value {
        json!({"type": "assistant", "message": {"stop_reason": "tool_use", "content":
            [{"type": "tool_use", "id": "t", "name": "Edit", "input": {"file_path": "C:\\code\\my.shop\\cart.ts"}}]}})
    }

    #[test]
    fn shows_a_working_session() {
        let f = Fixture::new();
        f.session(1, json!({"status": "busy"}));
        f.transcript(edit());
        let agents = f.read();
        let info = &agents[0].info;
        assert_eq!(
            (info.title.as_str(), info.action.as_str()),
            ("Fix the shop", "Editing cart.ts")
        );
        assert_eq!((info.status, info.started_at), (Status::Working, START + 5000));
        assert_eq!(agents[0].source, Source::ClaudeCodeTerminal);
        assert_eq!(agents[0].target, Target::Window { pid: 1 });
    }

    #[test]
    fn shows_what_it_waits_for() {
        let f = Fixture::new();
        f.transcript(edit());
        f.session(
            1,
            json!({"status": "waiting", "waitingFor": "permission prompt", "entrypoint": "claude-desktop"}),
        );
        let agents = f.read();
        assert_eq!(agents[0].info.status, Status::NeedsInput);
        assert_eq!(agents[0].info.action, "Asks to edit cart.ts");
        assert_eq!(agents[0].source, Source::ClaudeCodeTab);
        f.session(1, json!({"status": "waiting", "waitingFor": "something new"}));
        assert_eq!(f.read()[0].info.action, "Waiting for your answer");
    }

    #[test]
    fn an_idle_session_without_an_answer_only_shows_after_an_error() {
        let f = Fixture::new();
        f.session(1, json!({"status": "idle"}));
        f.transcript(json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": []}}));
        assert!(f.read().is_empty());
        let f = Fixture::new();
        f.session(1, json!({"status": "idle"}));
        f.transcript(json!({"type": "assistant", "timestamp": "2030-01-01T10:00:08Z", "isApiErrorMessage": true, "error": "rate_limit"}));
        let info = &f.read()[0].info;
        assert_eq!((info.status, info.status_since), (Status::Error, START + 8000));
        assert_eq!(info.action, "Usage limit reached");
    }

    #[test]
    fn shows_finished_sessions_open_or_closed() {
        let f = Fixture::new();
        let answer = json!({"type": "assistant", "timestamp": "2030-01-01T10:00:09Z", "entrypoint": "cli", "cwd": "C:\\code\\my.shop",
            "message": {"stop_reason": "end_turn", "content": [{"type": "text", "text": "**The cart works.**"}]}});
        f.transcript(answer);
        let agents = f.read();
        let info = &agents[0].info;
        assert_eq!((info.status, info.status_since), (Status::Done, START + 9000));
        assert_eq!(
            (info.title.as_str(), info.action.as_str()),
            ("Fix the shop", "The cart works.")
        );
        assert_eq!(agents[0].target, Target::Closed);

        f.session(1, json!({"status": "idle"}));
        assert_eq!(f.read()[0].target, Target::Window { pid: 1 });

        // Working again: listed once.
        f.session(1, json!({"status": "busy"}));
        let agents = f.read();
        assert_eq!((agents.len(), agents[0].info.status), (1, Status::Working));
    }

    #[test]
    fn ignores_closed_and_other_sessions() {
        let f = Fixture::new();
        f.session(999, json!({"status": "busy"}));
        f.session(2, json!({"status": "busy", "entrypoint": "something-else"}));
        f.session(3, json!({"status": "busy", "sessionId": "../../secret"}));
        f.write("sessions/4.key", &[json!("not ours")]);
        f.write("sessions/5.json", &[json!("not a session")]);
        assert!(f.read().is_empty());
    }

    #[test]
    fn works_without_a_transcript_or_claude() {
        let f = Fixture::new();
        assert!(f.read().is_empty());
        f.session(1, json!({"status": "busy"}));
        let info = &f.read()[0].info;
        assert_eq!(
            (info.title.as_str(), info.action.as_str()),
            ("Session in my.shop", "Thinking")
        );
    }

    #[test]
    fn shows_only_running_subagents() {
        let f = Fixture::new();
        // The subagent files are written now, so the session has to have started before now.
        f.session(1, json!({"status": "busy", "startedAt": 1000}));
        f.transcript(json!({"type": "assistant", "message": {"stop_reason": "end_turn", "content": []}}));
        let folder = "projects/C--code-my-shop/abc-1/subagents";
        for (id, finished) in [("agent-a", json!(null)), ("agent-b", json!(true))] {
            f.write(&format!("{folder}/{id}.jsonl"), &[edit()]);
            f.write(
                &format!("{folder}/{id}.meta.json"),
                &[json!({"description": "Check the cart", "finished": finished})],
            );
        }
        let read = |now| f.reader.read(now).unwrap().remove(0);
        let now = millis(SystemTime::now());
        let agent = read(now);
        assert_eq!(agent.info.action, "Waiting for subagents");
        assert_eq!(agent.subagents.len(), 1);
        assert_eq!(
            (agent.subagents[0].title.as_str(), agent.subagents[0].action.as_str()),
            ("Check the cart", "Editing cart.ts")
        );
        assert!(read(now + 31 * 60_000).subagents.is_empty());
    }
}
