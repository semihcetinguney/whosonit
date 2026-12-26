//! What we need from a Codex session file: who started it, the current turn, tool calls and questions.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::{
    plan::plan,
    tools::{describe, Call},
};
use crate::readers::{
    jsonl::Follower,
    steps::Steps,
    text::{keep_best_prompt, millis, plain_line, shorten},
};

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    payload: Value,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Meta {
    pub id: String,
    pub parent_thread_id: Option<String>,
    #[serde(default)]
    pub originator: String,
    pub thread_source: Option<String>,
    pub agent_path: Option<String>,
    pub agent_nickname: Option<String>,
    #[serde(default)]
    pub cwd: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Turn {
    #[default]
    None,
    Open,
    Done(i64),
    Failed(&'static str, i64),
    /// The user interrupted it.
    Stopped,
}

#[derive(Debug, Default)]
pub struct Rollout {
    follower: Follower,
    pub facts: Facts,
}

#[derive(Debug, Default)]
pub struct Facts {
    pub meta: Option<Meta>,
    pub created_at: i64,
    pub turn: Turn,
    pub turn_at: i64,
    /// When Codex last did something.
    pub last_at: i64,
    /// Tool calls without a result yet, oldest first.
    calls: Vec<Call>,
    activity: Option<&'static str>,
    /// The user decides on approvals, and not Codex itself.
    user_approves: bool,
    /// When Codex asked something that the user has not answered yet, and what.
    pub question: Option<(String, i64)>,
    first_prompt: Option<String>,
    /// The to-do list of this turn.
    pub plan: Steps,
    /// First line of the last answer.
    pub reply: Option<String>,
}

impl Rollout {
    pub fn update(&mut self, path: &Path) -> std::io::Result<()> {
        self.follower.read_new(
            path,
            &mut self.facts,
            |facts| *facts = Facts::default(),
            |facts, line| {
                if is_useful(line) {
                    if let Ok(line) = serde_json::from_slice(line) {
                        facts.add(line);
                    }
                }
            },
        )
    }
}

/// Most of the file never matters to us, and some lines are very large. Checked before parsing.
fn is_useful(line: &[u8]) -> bool {
    const SKIP: [&str; 6] = [
        "\"type\":\"world_state\"",
        "\"type\":\"token_usage_record\"",
        "\"type\":\"token_count\"",
        "\"type\":\"thread_settings_applied\"",
        "\"type\":\"additional_tools\"",
        "\"type\":\"compacted\"",
    ];
    let start = String::from_utf8_lossy(&line[..line.len().min(160)]);
    !SKIP.iter().any(|s| start.contains(s))
}

fn error_text(code: &str) -> &'static str {
    match code {
        "usage_limit_exceeded" => "Usage limit reached",
        "model_not_found" => "Model is not available",
        "context_window_exceeded" => "The chat is too long",
        "unauthorized" => "Needs you to sign in again",
        "server_overloaded" | "internal_server_error" => "Codex is not available right now",
        _ => "Stopped by an error",
    }
}

/// The first line that the user typed. The app can put files and other context before it.
fn first_line(prompt: &str) -> Option<String> {
    let typed = prompt
        .split_once("My request for Codex:")
        .map_or(prompt, |(_, typed)| typed);
    let line = typed.lines().map(str::trim).find(|l| !l.is_empty())?;
    (!line.starts_with(['<', '#'])).then(|| shorten(line, 80))
}

/// Whether the settings of this turn let Codex ask the user to approve a command.
fn user_approves(turn: &Value) -> bool {
    let asks = match &turn["approval_policy"] {
        Value::String(policy) => policy != "never",
        policy => policy["granular"]["sandbox_approval"] == true,
    };
    asks && turn["approvals_reviewer"].as_str().is_none_or(|r| r == "user")
}

impl Facts {
    pub fn first_prompt(&self) -> Option<&str> {
        self.first_prompt.as_deref()
    }

    /// What Codex is doing now.
    pub fn action(&self) -> &str {
        match (self.calls.last(), self.activity) {
            (Some(call), _) => &call.working,
            (None, Some(activity)) => activity,
            (None, None) => "Thinking",
        }
    }

    /// The approval that Codex may be waiting for.
    pub fn approval(&self) -> Option<&str> {
        self.calls
            .iter()
            .filter(|_| self.user_approves)
            .find_map(|c| c.approval.as_deref())
    }

    fn add(&mut self, line: Line) {
        let at = line.timestamp.as_deref().and_then(millis).unwrap_or(self.last_at);
        let payload = &line.payload;
        let kind = payload["type"].as_str().unwrap_or_default();
        match line.kind.as_str() {
            // The file of a subagent continues with a copy of its parent, so only the first one counts.
            "session_meta" if self.meta.is_none() => {
                self.meta = serde_json::from_value(line.payload).ok();
                self.created_at = at;
            }
            "turn_context" => self.user_approves = user_approves(payload),
            "event_msg" => self.add_event(kind, payload, at),
            "response_item" => self.add_item(kind, payload, at),
            _ => return,
        }
        self.last_at = at;
    }

    fn end_turn(&mut self, turn: Turn) {
        self.turn = turn;
        self.calls.clear();
        self.activity = None;
    }

    fn add_event(&mut self, kind: &str, payload: &Value, at: i64) {
        match kind {
            "task_started" => {
                self.end_turn(Turn::Open);
                self.turn_at = at;
                self.plan = Steps::default();
                self.reply = None;
            }
            "task_complete" => {
                if let Some(line) = payload["last_agent_message"].as_str().and_then(plain_line) {
                    self.reply = Some(line);
                }
                let error = &payload["error"];
                self.end_turn(if error.is_null() {
                    Turn::Done(at)
                } else {
                    let code = &error["codex_error_info"];
                    Turn::Failed(error_text(code.as_str().unwrap_or_default()), at)
                });
            }
            "turn_aborted" => {
                self.end_turn(Turn::Stopped);
                self.question = None;
            }
            "item_completed" => self.add_message(&payload["item"]),
            _ => {}
        }
    }

    fn add_message(&mut self, item: &Value) {
        if item["type"] != "UserMessage" {
            return;
        }
        self.question = None;
        let content = item["content"].as_array().into_iter().flatten();
        let line = content.filter_map(|c| c["text"].as_str()).find_map(first_line);
        keep_best_prompt(&mut self.first_prompt, line);
    }

    fn add_item(&mut self, kind: &str, payload: &Value, at: i64) {
        let text = |key: &str| payload[key].as_str().unwrap_or_default();
        match kind {
            "custom_tool_call" | "function_call" => {
                let input = payload["input"].as_str().unwrap_or(text("arguments"));
                if text("name") == "request_user_input_async" {
                    self.question = Some((question_text(input), at));
                }
                if let Some(plan) = plan(text("name"), input) {
                    self.plan = plan;
                }
                self.calls.push(describe(text("call_id"), text("name"), input));
            }
            "custom_tool_call_output" | "function_call_output" => {
                self.calls.retain(|c| c.id != text("call_id"));
                self.activity = None;
            }
            "reasoning" => self.activity = Some("Thinking"),
            "message" if text("role") == "assistant" => self.activity = Some("Writing a reply"),
            _ => {}
        }
    }
}

fn question_text(arguments: &str) -> String {
    let arguments: Value = serde_json::from_str(arguments).unwrap_or_default();
    let question = &arguments["questions"][0];
    let title = question["title"].as_str().or(question["question"].as_str());
    title
        .and_then(plain_line)
        .unwrap_or_else(|| "Has a question for you".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts(lines: &[(&str, Value)]) -> Facts {
        let mut facts = Facts::default();
        for (i, (kind, payload)) in lines.iter().enumerate() {
            let line = json!({"timestamp": format!("2030-01-01T10:00:{i:02}Z"), "type": kind, "payload": payload});
            facts.add(serde_json::from_value(line).unwrap());
        }
        facts
    }

    fn event(kind: &str) -> (&'static str, Value) {
        ("event_msg", json!({"type": kind}))
    }

    fn call(id: &str, input: &str) -> (&'static str, Value) {
        (
            "response_item",
            json!({"type": "custom_tool_call", "name": "exec", "call_id": id, "input": input}),
        )
    }

    const ESCALATED: &str = r#"tools.exec_command({cmd:"npm i",sandbox_permissions:"require_escalated"})"#;

    #[test]
    fn follows_a_turn() {
        let output = (
            "response_item",
            json!({"type": "custom_tool_call_output", "call_id": "a"}),
        );
        let mut lines = vec![event("task_started"), call("a", "tools.view_image({})")];
        assert_eq!(facts(&lines).action(), "Looking at an image");
        lines.push(output);
        assert_eq!(facts(&lines).action(), "Thinking");
        lines.push((
            "event_msg",
            json!({"type": "task_complete", "last_agent_message": "**Done.**\nMore"}),
        ));
        let f = facts(&lines);
        assert!(matches!(f.turn, Turn::Done(_)));
        assert_eq!(f.reply.as_deref(), Some("Done."));
    }

    #[test]
    fn a_plan_belongs_to_one_turn() {
        let script = r#"tools.update_plan({plan:[{step:"a",status:"completed"},{step:"b",status:"in_progress"}]})"#;
        let mut lines = vec![
            event("task_started"),
            call("a", script),
            call("b", "tools.view_image({})"),
        ];
        let step = facts(&lines).plan.current().unwrap();
        assert_eq!((step.number, step.total), (2, 2));
        lines.push(event("task_started"));
        assert_eq!(facts(&lines).plan.current(), None);
    }

    #[test]
    fn recognizes_errors_and_interruptions() {
        let failed =
            json!({"type": "task_complete", "error": {"message": "x", "codex_error_info": "usage_limit_exceeded"}});
        assert!(matches!(
            facts(&[event("task_started"), ("event_msg", failed)]).turn,
            Turn::Failed("Usage limit reached", _)
        ));
        let f = facts(&[event("task_started"), call("a", ESCALATED), event("turn_aborted")]);
        assert_eq!((f.turn.clone(), f.approval()), (Turn::Stopped, None));
    }

    #[test]
    fn asks_for_approval_only_if_the_user_decides() {
        let with = |policy: Value, reviewer: &str| {
            let context = json!({"approval_policy": policy, "approvals_reviewer": reviewer});
            facts(&[event("task_started"), ("turn_context", context), call("a", ESCALATED)])
                .approval()
                .is_some()
        };
        assert!(with(json!("on-request"), "user"));
        assert!(!with(json!("on-request"), "auto_review"));
        assert!(!with(json!("never"), "user"));
        assert!(!with(json!({"granular": {"sandbox_approval": false}}), "user"));
    }

    #[test]
    fn a_question_stays_open_until_the_next_message() {
        let ask = json!({"type": "function_call", "name": "request_user_input_async", "call_id": "q",
            "arguments": r#"{"questions":[{"title":"Which color?"}]}"#});
        let mut lines = vec![
            event("task_started"),
            ("response_item", ask),
            ("response_item", json!({"type": "function_call_output", "call_id": "q"})),
            event("task_complete"),
        ];
        assert_eq!(facts(&lines).question.unwrap().0, "Which color?");
        lines.push((
            "event_msg",
            json!({"type": "item_completed", "item": {"type": "UserMessage", "content": []}}),
        ));
        assert!(facts(&lines).question.is_none());
    }

    #[test]
    fn keeps_its_own_details_when_the_parent_is_copied() {
        let f = facts(&[
            ("session_meta", json!({"id": "child", "parent_thread_id": "parent"})),
            ("session_meta", json!({"id": "parent"})),
        ]);
        assert_eq!(f.meta.unwrap().id, "child");
    }

    #[test]
    fn finds_what_the_user_typed() {
        let typed = first_line("# Files mentioned by the user:\na.png\n\n## My request for Codex:\nFix the cart");
        assert_eq!(typed.as_deref(), Some("Fix the cart"));
        assert_eq!(first_line("<context>\nx"), None);
    }
}
