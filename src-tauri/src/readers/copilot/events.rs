//! What we need from a Copilot session file: the current turn, tool calls, permissions and subagents.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::{
    todos::Todos,
    tools::{describe, permission, Call},
};
use crate::readers::{
    jsonl::Follower,
    text::{keep_best_prompt, millis, plain_line, shorten},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    /// Set if the event is about a subagent.
    agent_id: Option<String>,
    #[serde(default)]
    data: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Turn {
    #[default]
    None,
    Open,
    Done(i64),
    Failed(&'static str, i64),
    /// The user interrupted it, or Copilot was closed.
    Stopped,
}

#[derive(Debug)]
struct Permission {
    id: String,
    call: Option<String>,
    text: String,
    at: i64,
}

/// What Copilot itself or one of its subagents is doing.
#[derive(Debug, Default)]
pub struct Work {
    /// Tool calls without a result yet, oldest first.
    calls: Vec<Call>,
    permissions: Vec<Permission>,
}

#[derive(Debug)]
pub struct Sub {
    pub id: String,
    pub title: String,
    pub started_at: i64,
    /// Keeps running when Copilot's own turn ends.
    background: bool,
    pub work: Work,
}

#[derive(Debug, Default)]
pub struct Log {
    follower: Follower,
    pub facts: Facts,
}

#[derive(Debug, Default)]
pub struct Facts {
    pub turn: Turn,
    pub turn_at: i64,
    /// When something was last written.
    pub last_at: i64,
    pub work: Work,
    /// The subagents that are running, oldest first.
    pub subagents: Vec<Sub>,
    /// The current answer asks for tools, so another answer follows.
    continues: bool,
    pub first_prompt: Option<String>,
    pub todos: Todos,
    /// First line of the last answer.
    pub reply: Option<String>,
}

/// Most of the file never matters to us, and some lines are very large. Checked before parsing.
fn is_useful(line: &[u8]) -> bool {
    const SKIP: [&[u8]; 8] = [
        b"{\"type\":\"hook.",
        b"{\"type\":\"session.usage_",
        b"{\"type\":\"session.fusion_",
        b"{\"type\":\"session.tool_",
        b"{\"type\":\"session.binary_asset",
        b"{\"type\":\"system.message",
        b"{\"type\":\"instruction.",
        b"{\"type\":\"skill.",
    ];
    !SKIP.iter().any(|s| line.starts_with(s))
}

fn error_text(kind: &str) -> &'static str {
    match kind {
        "authentication" | "authorization" => "Needs you to sign in again",
        "quota" => "Usage limit reached",
        "rate_limit" => "Too many requests right now",
        "context_limit" => "The chat is too long",
        _ => "Stopped by an error",
    }
}

fn text<'a>(data: &'a Value, key: &str) -> &'a str {
    data[key].as_str().unwrap_or_default()
}

impl Log {
    pub fn update(&mut self, path: &Path) -> std::io::Result<()> {
        self.follower.read_new(
            path,
            &mut self.facts,
            |facts| *facts = Facts::default(),
            |facts, line| {
                if is_useful(line) {
                    if let Ok(event) = serde_json::from_slice(line) {
                        facts.add(event);
                    }
                }
            },
        )
    }
}

impl Work {
    /// What it is doing now.
    pub fn action(&self) -> &str {
        self.calls.last().map_or("Thinking", |c| &c.working)
    }

    /// What it needs from the user, and since when.
    pub fn needs(&self) -> Option<(&str, i64)> {
        let permission = self.permissions.first().map(|p| (p.text.as_str(), p.at));
        permission.or_else(|| self.calls.iter().find_map(|c| Some((c.asks.as_deref()?, c.at))))
    }

    fn add(&mut self, kind: &str, data: &Value, at: i64) {
        match kind {
            "tool.execution_start" => {
                self.calls.push(describe(
                    text(data, "toolCallId"),
                    text(data, "toolName"),
                    &data["arguments"],
                    at,
                ));
            }
            "tool.execution_complete" => {
                let id = text(data, "toolCallId");
                self.calls.retain(|c| c.id != id);
                self.permissions.retain(|p| p.call.as_deref() != Some(id));
            }
            "permission.requested" => {
                let request = &data["permissionRequest"];
                self.permissions.push(Permission {
                    id: text(data, "requestId").into(),
                    call: request["toolCallId"].as_str().map(Into::into),
                    text: permission(request),
                    at,
                });
            }
            _ => {}
        }
    }
}

impl Facts {
    fn add(&mut self, event: Event) {
        let at = event.timestamp.as_deref().and_then(millis).unwrap_or(self.last_at);
        self.last_at = at;
        let (kind, data) = (event.kind.as_str(), &event.data);
        self.todos.add(kind, data);
        // The answer to a request is not always marked with the subagent that asked.
        if kind == "permission.completed" {
            let id = text(data, "requestId");
            self.work.permissions.retain(|p| p.id != id);
            for sub in &mut self.subagents {
                sub.work.permissions.retain(|p| p.id != id);
            }
            return;
        }
        match event.agent_id {
            Some(id) => self.add_subagent(id, kind, data, at),
            None => self.add_own(kind, data, at),
        }
    }

    fn add_subagent(&mut self, id: String, kind: &str, data: &Value, at: i64) {
        match kind {
            "subagent.started" => {
                self.subagents.retain(|s| s.id != id);
                let names = [text(data, "agentDescription"), text(data, "agentDisplayName")];
                // An agent that is made for one kind of work has a long general description.
                let name = names
                    .into_iter()
                    .find(|n| !n.trim().is_empty() && n.chars().count() <= 60);
                self.subagents.push(Sub {
                    id,
                    title: name.unwrap_or("Subagent").trim().into(),
                    started_at: at,
                    background: data["executionMode"] == "background",
                    work: Work::default(),
                });
            }
            "subagent.completed" | "subagent.failed" | "abort" => self.subagents.retain(|s| s.id != id),
            _ => {
                if let Some(sub) = self.subagents.iter_mut().find(|s| s.id == id) {
                    sub.work.add(kind, data, at);
                }
            }
        }
    }

    fn end_turn(&mut self, turn: Turn) {
        self.turn = turn;
        self.work = Work::default();
        self.continues = false;
    }

    fn open_turn(&mut self, at: i64) {
        if self.turn == Turn::Open {
            return;
        }
        // A message that was waiting, or autopilot, goes on right after the last answer.
        let goes_on = matches!(self.turn, Turn::Done(done) if at - done < 1000);
        if !goes_on {
            self.turn_at = at;
        }
        self.end_turn(Turn::Open);
        self.reply = None;
    }

    fn add_own(&mut self, kind: &str, data: &Value, at: i64) {
        match kind {
            "user.message" => {
                self.open_turn(at);
                // Copilot sends messages of its own to keep going.
                if data["source"].as_str() != Some("autopilot") {
                    let mut lines = text(data, "content").lines().map(str::trim);
                    let line = lines.find(|l| !l.is_empty() && !l.starts_with('<'));
                    keep_best_prompt(&mut self.first_prompt, line.map(|l| shorten(l, 80)));
                }
            }
            "assistant.turn_start" => {
                self.open_turn(at);
                self.continues = false;
            }
            "assistant.message" => {
                self.open_turn(at);
                self.continues |= data["toolRequests"].as_array().is_some_and(|t| !t.is_empty());
                if let Some(line) = plain_line(text(data, "content")) {
                    self.reply = Some(line);
                }
            }
            "session.task_complete" => {
                self.continues = false;
                if let Some(line) = plain_line(text(data, "summary")) {
                    self.reply = Some(line);
                }
            }
            "assistant.turn_end" if self.turn == Turn::Open && !self.continues => self.end_turn(Turn::Done(at)),
            "session.error" => self.end_turn(Turn::Failed(error_text(text(data, "errorType")), at)),
            // The user signed in again.
            "session.info" if data["infoType"] == "authentication" && matches!(self.turn, Turn::Failed(..)) => {
                self.end_turn(Turn::None);
            }
            "abort" => {
                self.end_turn(Turn::Stopped);
                self.subagents.retain(|s| s.background);
            }
            // After a restart nothing from before is still running.
            "session.shutdown" | "session.resume" => {
                self.subagents.clear();
                if self.turn == Turn::Open {
                    self.end_turn(Turn::Stopped);
                }
            }
            _ => self.work.add(kind, data, at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts(events: &[(&str, Value)]) -> Facts {
        let mut facts = Facts::default();
        for (i, (kind, data)) in events.iter().enumerate() {
            let mut event = json!({"type": kind, "timestamp": format!("2030-01-01T10:00:{:02}Z", i * 2), "data": data});
            // Only for these tests: the subagent is given inside the data.
            event["agentId"] = data["agent"].clone();
            facts.add(serde_json::from_value(event).unwrap());
        }
        facts
    }

    fn asks() -> (&'static str, Value) {
        ("user.message", json!({"content": "Fix the cart total"}))
    }

    fn says(text: &str, tools: usize) -> (&'static str, Value) {
        (
            "assistant.message",
            json!({"content": text, "toolRequests": vec![json!({}); tools]}),
        )
    }

    fn start() -> (&'static str, Value) {
        ("assistant.turn_start", json!({}))
    }

    fn end() -> (&'static str, Value) {
        ("assistant.turn_end", json!({}))
    }

    fn call(id: &str, name: &str, input: Value) -> (&'static str, Value) {
        (
            "tool.execution_start",
            json!({"toolCallId": id, "toolName": name, "arguments": input}),
        )
    }

    fn result(id: &str) -> (&'static str, Value) {
        ("tool.execution_complete", json!({"toolCallId": id}))
    }

    #[test]
    fn is_done_only_after_an_answer_without_tools() {
        let mut events = vec![asks(), start(), says("Let me look", 0), says("", 1)];
        events.push(call("a", "view", json!({"path": "cart.ts"})));
        assert_eq!(facts(&events).work.action(), "Reading cart.ts");
        events.extend([result("a"), end()]);
        let f = facts(&events);
        assert_eq!((&f.turn, f.work.action()), (&Turn::Open, "Thinking"));
        events.extend([start(), says("**Fixed.**\nMore", 0), end()]);
        let f = facts(&events);
        assert!(matches!(f.turn, Turn::Done(_)));
        assert_eq!(f.reply.as_deref(), Some("Fixed."));
    }

    #[test]
    fn follows_the_to_do_list_of_copilot_and_its_subagents() {
        let done = |id: &str| ("tool.execution_complete", json!({"toolCallId": id, "success": true}));
        let list = "INSERT INTO todos (id, title) VALUES ('a', 'A'), ('b', 'B')";
        let mut events = vec![asks(), start(), call("a", "sql", json!({"query": list})), done("a")];
        assert_eq!(facts(&events).todos.current().unwrap().number, 1);
        let mut update = call(
            "b",
            "sql",
            json!({"query": "UPDATE todos SET status = 'done' WHERE id = 'a'"}),
        );
        update.1["agent"] = json!("one");
        events.extend([update, done("b")]);
        assert_eq!(facts(&events).todos.current().unwrap().number, 2);
    }

    #[test]
    fn autopilot_is_done_when_it_says_so() {
        let done = ("session.task_complete", json!({"summary": "All fixed"}));
        let events = [
            asks(),
            start(),
            says("", 1),
            call("a", "task_complete", json!({})),
            result("a"),
            done,
            end(),
        ];
        let f = facts(&events);
        assert!(matches!(f.turn, Turn::Done(_)));
        assert_eq!(f.reply.as_deref(), Some("All fixed"));
    }

    #[test]
    fn a_permission_needs_input_until_it_is_answered() {
        let request =
            json!({"requestId": "r", "permissionRequest": {"kind": "write", "toolCallId": "a", "fileName": "cart.ts"}});
        let mut events = vec![
            asks(),
            start(),
            says("", 1),
            call("a", "edit", json!({"path": "cart.ts"})),
        ];
        events.push(("permission.requested", request));
        let f = facts(&events);
        assert_eq!(f.work.needs().unwrap().0, "Asks to edit cart.ts");
        events.push(("permission.completed", json!({"requestId": "r"})));
        let f = facts(&events);
        assert_eq!((f.work.needs(), f.work.action()), (None, "Editing cart.ts"));
    }

    #[test]
    fn a_question_needs_input_until_it_is_answered() {
        let mut events = vec![asks(), start(), says("", 1)];
        events.push(call("q", "ask_user", json!({"message": "Which color?"})));
        assert_eq!(facts(&events).work.needs().unwrap().0, "Which color?");
        events.push(result("q"));
        assert!(facts(&events).work.needs().is_none());
    }

    #[test]
    fn follows_subagents_apart_from_copilot_itself() {
        let sub = |kind: &'static str, id: &str, extra: Value| {
            let mut data = json!({"agent": id});
            data.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            (kind, data)
        };
        let started = |id: &str, mode: &str| {
            sub(
                "subagent.started",
                id,
                json!({"agentDescription": format!("Check {id}"), "executionMode": mode}),
            )
        };
        let mut events = vec![
            asks(),
            start(),
            says("", 2),
            started("one", "sync"),
            started("two", "background"),
            sub(
                "tool.execution_start",
                "one",
                json!({"toolCallId": "x", "toolName": "rg", "arguments": {}}),
            ),
            sub(
                "permission.requested",
                "two",
                json!({"requestId": "r", "permissionRequest": {"kind": "url"}}),
            ),
        ];
        let f = facts(&events);
        assert_eq!((f.subagents.len(), f.work.action()), (2, "Thinking"));
        assert_eq!(f.subagents[0].work.action(), "Searching files");
        assert_eq!(f.subagents[1].work.needs().unwrap().0, "Asks to open a web page");
        // An answer of a subagent does not end the turn of Copilot itself.
        events.push(sub("assistant.turn_end", "one", json!({})));
        events.push(("permission.completed", json!({"requestId": "r"})));
        events.push(("abort", json!({"reason": "user_initiated"})));
        let f = facts(&events);
        assert_eq!(f.turn, Turn::Stopped);
        assert_eq!((f.subagents.len(), f.subagents[0].title.as_str()), (1, "Check two"));
        assert!(f.subagents[0].work.needs().is_none());
        events.push(sub("subagent.completed", "two", json!({})));
        assert!(facts(&events).subagents.is_empty());
    }

    #[test]
    fn closing_copilot_stops_an_open_turn_but_keeps_a_finished_one() {
        let shutdown = ("session.shutdown", json!({}));
        let f = facts(&[asks(), start(), shutdown.clone()]);
        assert_eq!(f.turn, Turn::Stopped);
        let f = facts(&[asks(), start(), says("Ok", 0), end(), shutdown]);
        assert!(matches!(f.turn, Turn::Done(_)));
        // Copilot crashed, and the session is opened again later.
        let f = facts(&[asks(), start(), ("session.resume", json!({}))]);
        assert_eq!(f.turn, Turn::Stopped);
    }

    #[test]
    fn an_error_stays_until_it_is_solved() {
        let failed = ("session.error", json!({"errorType": "authentication"}));
        let mut events = vec![asks(), failed];
        assert!(matches!(
            facts(&events).turn,
            Turn::Failed("Needs you to sign in again", _)
        ));
        events.push(("session.info", json!({"infoType": "authentication"})));
        assert_eq!(facts(&events).turn, Turn::None);
    }

    #[test]
    fn the_clock_starts_at_the_message_of_the_user() {
        let events = [asks(), start(), says("Ok", 0), end(), asks(), start()];
        let f = facts(&events);
        assert_eq!(f.turn_at, 1_893_492_008_000);
        assert_eq!(f.first_prompt.as_deref(), Some("Fix the cart total"));
    }
}
