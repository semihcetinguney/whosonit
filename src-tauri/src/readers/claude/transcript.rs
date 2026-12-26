//! What we need from a Claude transcript: title, current action, start of the turn and errors.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use super::tools::{describe, Call};
use crate::{
    model::Step,
    readers::{
        jsonl::Follower,
        steps::{State, Steps},
        text::{keep_best_prompt, millis, plain_line, shorten},
    },
};

/// Only the fields we use. Everything else in the file is skipped while reading.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    #[serde(default)]
    is_meta: Option<bool>,
    origin: Option<Origin>,
    message: Option<Message>,
    is_api_error_message: Option<bool>,
    error: Option<Value>,
    ai_title: Option<String>,
    custom_title: Option<String>,
    entrypoint: Option<String>,
    cwd: Option<String>,
    // call-started
    tool_use_id: Option<String>,
    name: Option<String>,
    input: Option<Value>,
}

#[derive(Deserialize)]
struct Origin {
    kind: Option<String>,
    subkind: Option<String>,
}

#[derive(Deserialize)]
struct Message {
    content: Option<Value>,
    stop_reason: Option<String>,
}

#[derive(Debug, Default)]
pub struct Transcript {
    follower: Follower,
    pub facts: Facts,
}

#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    custom_title: Option<String>,
    ai_title: Option<String>,
    /// The name that Claude gave its thread in a project.
    thread_title: Option<String>,
    /// The heading of the checklist that Claude keeps in a project. Says what the thread is about.
    checklist: Option<String>,
    /// The steps in that checklist.
    checklist_steps: Steps,
    /// The to-do list of a session outside a project. Newer models don't keep one there.
    tasks: Steps,
    /// Calls that add a task. Its number is in their result.
    new_tasks: Vec<String>,
    /// Start of the first message, for sessions that Claude did not give a title.
    first_prompt: Option<String>,
    /// When the first line was written.
    pub first_at: Option<i64>,
    /// When the current or last turn started.
    pub turn_at: Option<i64>,
    turn_open: bool,
    /// Tool calls without a result yet, oldest first.
    pub calls: Vec<Call>,
    activity: Option<&'static str>,
    /// The error that ended the last turn, and when.
    pub error: Option<(String, i64)>,
    /// When the last turn was completed. None while working, and after an error or interruption.
    pub done_at: Option<i64>,
    /// First line of the last answer.
    pub reply: Option<String>,
    pub entrypoint: Option<String>,
    pub cwd: Option<String>,
}

/// The steps of a project checklist, which has a heading and then a line such as "✓ Read the code" for each step.
fn checklist_steps(text: &str) -> Steps {
    Steps::whole(text.lines().filter_map(|line| match line.trim_start().chars().next()? {
        '✓' => Some(State::Done),
        '✱' => Some(State::Active),
        '○' => Some(State::Open),
        _ => None,
    }))
}

/// The number in "Task #3 created successfully: Read the code".
fn task_number(result: &Value) -> Option<&str> {
    let text = result.as_str().or_else(|| result[0]["text"].as_str())?;
    text.strip_prefix("Task #")?.split_once(' ').map(|(number, _)| number)
}

/// The first line of a message. In a project, the message of the user is wrapped in tags.
fn first_line(prompt: &str) -> Option<String> {
    let inside = |tag: &str, close: &str| {
        let from = prompt.find(tag)? + tag.len();
        let from = from + prompt[from..].find('>')? + 1;
        Some(&prompt[from..from + prompt[from..].find(close)?])
    };
    let wrapped = inside("<message trigger=\"true\"", "</message>").or_else(|| inside("author=\"user\"", "</cited>"));
    let text = wrapped.unwrap_or(prompt);
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .filter(|l| !l.starts_with('<'))?;
    let line = line
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&");
    Some(shorten(&line, 80))
}

fn error_text(code: &str) -> &'static str {
    match code {
        "rate_limit" => "Usage limit reached",
        "billing_error" => "Billing problem",
        "authentication_failed" | "oauth_org_not_allowed" => "Needs you to sign in again",
        "model_not_found" => "Model is not available",
        "overloaded" | "server_error" => "Claude is not available right now",
        _ => "Stopped by an error",
    }
}

/// Large lines that never matter to us. Checked before parsing, because they are most of the file.
fn is_noise(line: &[u8]) -> bool {
    const NOISE: [&[u8]; 6] = [
        b"{\"type\":\"api-request",
        b"{\"type\":\"data-flow",
        b"{\"type\":\"file-history",
        b"{\"type\":\"atis-",
        b"{\"type\":\"session-owner",
        b"{\"type\":\"tools-used",
    ];
    NOISE.iter().any(|n| line.starts_with(n))
}

impl Transcript {
    pub fn update(&mut self, path: &Path) -> std::io::Result<()> {
        self.follower.read_new(
            path,
            &mut self.facts,
            |facts| *facts = Facts::default(),
            |facts, line| {
                if !is_noise(line) {
                    if let Ok(entry) = serde_json::from_slice(line) {
                        facts.add(entry);
                    }
                }
            },
        )
    }
}

impl Facts {
    pub fn title(&self) -> Option<&str> {
        let titles = [
            &self.custom_title,
            &self.thread_title,
            &self.ai_title,
            &self.checklist,
            &self.first_prompt,
        ];
        titles
            .into_iter()
            .filter_map(|t| t.as_deref().map(str::trim))
            .find(|t| !t.is_empty())
    }

    /// What Claude is doing now.
    pub fn action(&self) -> &str {
        match (self.calls.last(), self.activity) {
            (Some(call), _) => &call.working,
            (None, Some(activity)) => activity,
            (None, None) => "Thinking",
        }
    }

    /// True when the last answer is finished. Claude can still be busy with background subagents.
    pub fn turn_ended(&self) -> bool {
        !self.turn_open && self.calls.is_empty()
    }

    /// The step Claude is on in its to-do list.
    pub fn step(&self) -> Option<Step> {
        self.checklist_steps.current().or_else(|| self.tasks.current())
    }

    fn end_turn(&mut self) {
        self.turn_open = false;
        self.done_at = None;
        self.calls.clear();
        self.activity = None;
    }

    fn call(&mut self, id: &str, name: &str, input: &Value) {
        self.turn_open = true;
        self.done_at = None;
        // Threads in a project often get no title of their own, but these calls say what they are about.
        let first_line = |key: &str| {
            let text = input.get(key)?.as_str()?;
            text.lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| shorten(l, 80))
        };
        match name {
            "mcp__hearthbot__rename_thread" => self.thread_title = first_line("title").or(self.thread_title.take()),
            "mcp__hearthbot__update_progress_checklist" => {
                self.checklist = first_line("text").or(self.checklist.take());
                self.checklist_steps = checklist_steps(input["text"].as_str().unwrap_or_default());
            }
            // Older versions write the whole list each time.
            "TodoWrite" => {
                let todos = input["todos"].as_array().into_iter().flatten();
                let states = todos.map(|t| State::named(t["status"].as_str()?));
                self.tasks = states
                    .collect::<Option<Vec<_>>>()
                    .map_or_else(Steps::default, Steps::whole);
            }
            "TaskCreate" if !self.new_tasks.iter().any(|c| c == id) => self.new_tasks.push(id.into()),
            "TaskUpdate" => {
                // Claude does not always use the right name.
                let number = ["taskId", "id", "task_id"].iter().find_map(|k| input[*k].as_str());
                let status = input["status"].as_str().unwrap_or_default();
                let state = State::named(status);
                if state.is_some() || status == "deleted" {
                    self.tasks.change(|id, _| Some(id) == number, state);
                }
            }
            _ => {}
        }
        if !self.calls.iter().any(|c| c.id == id) {
            self.calls.push(describe(id, name, input));
        }
    }

    fn add(&mut self, entry: Entry) {
        let at = entry.timestamp.as_deref().and_then(millis);
        if self.first_at.is_none() {
            self.first_at = at;
        }
        if entry.entrypoint.is_some() {
            self.entrypoint.clone_from(&entry.entrypoint);
        }
        if entry.cwd.is_some() {
            self.cwd.clone_from(&entry.cwd);
        }
        match entry.kind.as_str() {
            "ai-title" => self.ai_title = entry.ai_title,
            "custom-title" => self.custom_title = entry.custom_title,
            "call-started" => {
                if let (Some(id), Some(name)) = (entry.tool_use_id, entry.name) {
                    self.call(&id, &name, &entry.input.unwrap_or_default());
                }
            }
            "assistant" => self.add_answer(entry, at),
            "user" => self.add_user(entry, at),
            _ => {}
        }
    }

    fn add_answer(&mut self, entry: Entry, at: Option<i64>) {
        if entry.is_api_error_message == Some(true) {
            let code = entry.error.as_ref().and_then(Value::as_str).unwrap_or_default();
            self.end_turn();
            self.error = Some((error_text(code).to_string(), at.unwrap_or_default()));
            return;
        }
        self.error = None;
        let Some(message) = entry.message else { return };
        self.turn_open = true;
        for block in message.content.as_ref().and_then(Value::as_array).into_iter().flatten() {
            let field = |key: &str| block.get(key).and_then(Value::as_str);
            match field("type") {
                Some("tool_use") => {
                    if let (Some(id), Some(name)) = (field("id"), field("name")) {
                        self.call(id, name, block.get("input").unwrap_or(&Value::Null));
                    }
                }
                Some("text") => {
                    self.activity = Some("Writing a reply");
                    if let Some(line) = field("text").and_then(plain_line) {
                        self.reply = Some(line);
                    }
                }
                Some("thinking") => self.activity = Some("Thinking"),
                _ => {}
            }
        }
        if matches!(
            message.stop_reason.as_deref(),
            Some("end_turn" | "stop_sequence" | "max_tokens" | "refusal")
        ) {
            self.end_turn();
            self.done_at = at;
        }
    }

    fn add_user(&mut self, entry: Entry, at: Option<i64>) {
        if entry.is_meta == Some(true) {
            return;
        }
        let content = entry.message.and_then(|m| m.content).unwrap_or_default();
        let mut text = content.as_str().unwrap_or_default();
        let mut has_result = false;
        for block in content.as_array().into_iter().flatten() {
            match block.get("type").and_then(Value::as_str) {
                Some("tool_result") => {
                    has_result = true;
                    let id = block.get("tool_use_id").and_then(Value::as_str);
                    self.calls.retain(|c| Some(c.id.as_str()) != id);
                    if let Some(at) = self.new_tasks.iter().position(|c| Some(c.as_str()) == id) {
                        self.new_tasks.remove(at);
                        if let Some(number) = task_number(&block["content"]) {
                            self.tasks.add(vec![(number.into(), State::Open)]);
                        }
                    }
                }
                Some("text") if text.is_empty() => {
                    text = block.get("text").and_then(Value::as_str).unwrap_or_default();
                }
                _ => {}
            }
        }
        self.activity = None;
        if text.starts_with("[Request interrupted") {
            self.end_turn();
            return;
        }
        let from_person = match &entry.origin {
            Some(o) => o.kind.as_deref() == Some("human") || o.subkind.as_deref() == Some("projects-relay"),
            None => !text.trim_start().starts_with('<'),
        };
        if has_result || !from_person {
            return;
        }
        self.error = None;
        keep_best_prompt(&mut self.first_prompt, first_line(text));
        // A message sent while Claude is working joins the turn that is already running.
        if !self.turn_open {
            self.turn_open = true;
            self.done_at = None;
            self.reply = None;
            self.turn_at = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts(entries: &[Value]) -> Facts {
        let mut facts = Facts::default();
        for e in entries {
            facts.add(serde_json::from_value(e.clone()).unwrap());
        }
        facts
    }

    fn at(second: u32) -> String {
        format!("2030-01-01T10:00:{second:02}.500Z")
    }

    fn prompt(second: u32) -> Value {
        json!({"type": "user", "timestamp": at(second), "origin": {"kind": "human"}, "message": {"content": "Fix it"}})
    }

    fn uses(id: &str, name: &str, input: Value) -> Value {
        json!({"type": "assistant", "timestamp": at(5), "message": {"stop_reason": "tool_use",
            "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
    }

    fn result(id: &str) -> Value {
        json!({"type": "user", "timestamp": at(6), "message": {"content": [{"type": "tool_result", "tool_use_id": id}]}})
    }

    fn says(stop: &str) -> Value {
        json!({"type": "assistant", "timestamp": at(7), "message": {"stop_reason": stop, "content": [{"type": "text", "text": "Ok"}]}})
    }

    #[test]
    fn follows_tool_calls_until_their_result() {
        let start = [
            prompt(1),
            uses("a", "Read", json!({"file_path": "a.ts"})),
            uses("b", "Read", json!({"file_path": "b.ts"})),
        ];
        let mut f = facts(&start);
        assert_eq!(f.action(), "Reading b.ts");
        f.add(serde_json::from_value(result("b")).unwrap());
        assert_eq!(f.action(), "Reading a.ts");
        f.add(serde_json::from_value(result("a")).unwrap());
        assert_eq!(f.action(), "Thinking");
        assert!(!f.turn_ended());
        f.add(serde_json::from_value(says("end_turn")).unwrap());
        assert!(f.turn_ended());
    }

    #[test]
    fn counts_a_call_once_when_it_is_recorded_twice() {
        let started = json!({"type": "call-started", "toolUseId": "a", "name": "Read", "input": {"file_path": "a.ts"}});
        assert_eq!(
            facts(&[started, uses("a", "Read", json!({"file_path": "a.ts"}))])
                .calls
                .len(),
            1
        );
    }

    #[test]
    fn the_turn_starts_at_the_first_prompt() {
        let first = facts(&[prompt(1)]).turn_at;
        assert_eq!(first, Some(1_893_492_001_500));
        // Sent while working.
        assert_eq!(facts(&[prompt(1), prompt(9)]).turn_at, first);
        // Sent after the answer.
        assert_eq!(
            facts(&[prompt(1), says("end_turn"), prompt(9)]).turn_at,
            Some(1_893_492_009_500)
        );
        // A finished subagent reports back.
        let report = json!({"type": "user", "timestamp": at(9), "origin": {"kind": "task-notification"}, "message": {"content": "<x>"}});
        assert_eq!(facts(&[prompt(1), says("end_turn"), report]).turn_at, first);
    }

    #[test]
    fn an_error_stays_until_the_next_prompt() {
        let failed = json!({"type": "assistant", "timestamp": at(8), "isApiErrorMessage": true, "error": "rate_limit",
            "message": {"stop_reason": "stop_sequence", "content": [{"type": "text", "text": "Limit"}]}});
        let f = facts(&[prompt(1), failed.clone()]);
        assert_eq!(f.error, Some(("Usage limit reached".into(), 1_893_492_008_500)));
        assert!(facts(&[prompt(1), failed, prompt(9)]).error.is_none());
    }

    #[test]
    fn knows_when_and_how_a_turn_was_completed() {
        let f = facts(&[prompt(1), says("end_turn")]);
        assert_eq!((f.done_at, f.reply.as_deref()), (Some(1_893_492_007_500), Some("Ok")));
        assert_eq!(facts(&[prompt(1), says("tool_use")]).done_at, None);
        assert_eq!(facts(&[prompt(1), says("end_turn"), prompt(9)]).done_at, None);
        assert_eq!(
            facts(&[prompt(1), says("end_turn"), uses("a", "Read", json!({}))]).done_at,
            None
        );
    }

    #[test]
    fn shows_an_answer_without_markdown() {
        let plain = |s| plain_line(s).unwrap_or_default();
        assert_eq!(
            plain("\n## **Done:** see [cart.ts](src/cart.ts:4) and `npm test`\nMore"),
            "Done: see cart.ts and npm test"
        );
        assert_eq!(plain("---\n- [x] list [1"), "x] list 1");
        assert_eq!(plain("```\n```"), "");
    }

    #[test]
    fn an_interrupted_turn_has_ended() {
        let stop = json!({"type": "user", "timestamp": at(8), "message": {"content": [{"type": "text", "text": "[Request interrupted by user]"}]}});
        assert!(facts(&[prompt(1), uses("a", "Read", json!({})), stop]).turn_ended());
    }

    #[test]
    fn uses_the_first_message_without_a_title() {
        assert_eq!(facts(&[prompt(1)]).title(), Some("Fix it"));
        let wrapped = "<wake reason=\"x\">\n<message trigger=\"true\" from=\"human\">\nAdd a cart &amp; checkout\nplease</message></wake>";
        assert_eq!(first_line(wrapped).as_deref(), Some("Add a cart & checkout"));
        assert_eq!(
            first_line("<relay><cited id=\"1\" author=\"user\" at=\"2\">Do it</cited></relay>").as_deref(),
            Some("Do it")
        );
        assert_eq!(first_line("<something>else</something>"), None);
        assert_eq!(first_line(&"é".repeat(200)).unwrap().chars().count(), 80);
    }

    #[test]
    fn a_project_thread_is_named_after_its_checklist_or_title() {
        let list = uses(
            "a",
            "mcp__hearthbot__update_progress_checklist",
            json!({"text": "Build the cart\n\n✱ Step one"}),
        );
        let rename = uses("b", "mcp__hearthbot__rename_thread", json!({"title": "Add a cart"}));
        assert_eq!(facts(&[prompt(1), list.clone()]).title(), Some("Build the cart"));
        assert_eq!(facts(&[prompt(1), rename, list]).title(), Some("Add a cart"));
    }

    #[test]
    fn knows_the_step_in_a_project_checklist() {
        let list = |text: &str| uses("a", "mcp__hearthbot__update_progress_checklist", json!({"text": text}));
        let step = |entries: &[Value]| facts(entries).step().map(|s| (s.number, s.total));
        let half = list("Build the cart\n\n✓ Read the code\n✓ Plan\n✱ Build\n○ Test");
        assert_eq!(step(&[prompt(1), half.clone()]), Some((3, 4)));
        assert_eq!(
            step(&[prompt(1), half, list("Build the cart\n\n✓ Read the code\n✓ Build")]),
            None
        );
        assert_eq!(step(&[prompt(1)]), None);
    }

    #[test]
    fn knows_the_step_in_a_task_list() {
        let created = |id: &str, content: Value| json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": content}]}});
        let mut entries = vec![
            prompt(1),
            uses("a", "TaskCreate", json!({"subject": "Read"})),
            uses("b", "TaskCreate", json!({"subject": "Build"})),
            created("a", json!("Task #1 created successfully: Read")),
            created(
                "b",
                json!([{"type": "text", "text": "Task #2 created successfully: Build"}]),
            ),
        ];
        let step = |entries: &[Value]| facts(entries).step().map(|s| (s.number, s.total));
        assert_eq!(step(&entries), Some((1, 2)));
        entries.push(uses("c", "TaskUpdate", json!({"taskId": "1", "status": "completed"})));
        entries.push(uses(
            "d",
            "TaskUpdate",
            json!({"task_id": "2", "status": "in_progress"}),
        ));
        assert_eq!(step(&entries), Some((2, 2)));
        entries.push(uses("e", "TaskUpdate", json!({"taskId": "1", "status": "deleted"})));
        assert_eq!(step(&entries), Some((1, 1)));
        let todos = json!({"todos": [{"content": "A", "status": "completed"}, {"content": "B", "status": "in_progress"}, {"content": "C", "status": "pending"}]});
        assert_eq!(step(&[prompt(1), uses("a", "TodoWrite", todos)]), Some((2, 3)));
    }

    #[test]
    fn a_title_chosen_by_the_user_wins() {
        let ai = json!({"type": "ai-title", "aiTitle": "Fix tests"});
        let own = json!({"type": "custom-title", "customTitle": "My task"});
        assert_eq!(facts(std::slice::from_ref(&ai)).title(), Some("Fix tests"));
        assert_eq!(facts(&[own, ai]).title(), Some("My task"));
    }
}
