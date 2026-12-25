//! Turns Copilot's tool calls and permission requests into short descriptions.

use serde_json::Value;

use crate::readers::{
    command::command_text,
    text::{plain_line, shorten},
};

/// A tool call, reduced to what the widget shows. The input itself is not kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    /// Shown while the tool runs, such as "Editing cart.ts".
    pub working: String,
    /// Set if the tool waits for the user, such as a question.
    pub asks: Option<String>,
    pub at: i64,
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn file_name<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    text(input, key)?.rsplit(['/', '\\']).find(|p| !p.is_empty())
}

fn first_line(text: &str) -> String {
    shorten(text.lines().next().unwrap_or_default().trim(), 100)
}

pub fn describe(id: &str, name: &str, input: &Value, at: i64) -> Call {
    let on_file = |verb: &str| match file_name(input, "path") {
        Some(file) => format!("{verb} {file}"),
        None => format!("{verb} a file"),
    };
    let asks = match name {
        "ask_user" => {
            let question = text(input, "message").or(text(input, "question"));
            Some(question.and_then(plain_line).unwrap_or("Has a question for you".into()))
        }
        "exit_plan_mode" => Some("Plan is ready for you".into()),
        _ => None,
    };
    let working = match name {
        "powershell" | "bash" => match (text(input, "description"), text(input, "command")) {
            (Some(description), _) => first_line(description),
            (None, Some(command)) => command_text(command),
            (None, None) => "Running a command".into(),
        },
        "read_powershell" | "read_bash" => "Waiting for a command".into(),
        "stop_powershell" | "stop_bash" => "Stopping a command".into(),
        "view" => on_file("Reading"),
        "edit" => on_file("Editing"),
        "create" => on_file("Writing"),
        "apply_patch" => "Editing files".into(),
        "rg" | "grep" | "glob" => "Searching files".into(),
        "web_fetch" => "Reading a web page".into(),
        "web_search" => "Searching the web".into(),
        "task" => "Starting a subagent".into(),
        "read_agent" => "Waiting for subagents".into(),
        "list_agents" | "write_agent" => "Working with subagents".into(),
        "ask_user" | "exit_plan_mode" => "Waiting for your answer".into(),
        "task_complete" => "Finishing up".into(),
        "skill" => match text(input, "skill") {
            Some(skill) => format!("Using the {} skill", first_line(skill)),
            None => "Using a skill".into(),
        },
        _ => format!("Using {}", name.replace(['_', '-'], " ")),
    };
    Call {
        id: id.to_string(),
        working,
        asks,
        at,
    }
}

/// What Copilot asks permission for.
pub fn permission(request: &Value) -> String {
    let on_file = |verb: &str, key: &str| match file_name(request, key) {
        Some(file) => format!("Asks to {verb} {file}"),
        None => format!("Asks to {verb} a file"),
    };
    match request["kind"].as_str().unwrap_or_default() {
        "shell" => match (text(request, "intention"), text(request, "fullCommandText")) {
            (Some(intention), _) => format!("Asks to run: {}", first_line(intention)),
            (None, Some(command)) => command_text(command).replacen("Running", "Asks to run", 1),
            (None, None) => "Asks to run a command".into(),
        },
        "write" => on_file("edit", "fileName"),
        "read" => on_file("read", "path"),
        "url" => "Asks to open a web page".into(),
        "mcp" | "custom-tool" => match text(request, "toolName") {
            Some(tool) => format!("Asks to use {}", tool.replace(['_', '-'], " ")),
            None => "Asks to use a tool".into(),
        },
        _ => "Asks for permission".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn working(name: &str, input: Value) -> String {
        describe("1", name, &input, 0).working
    }

    #[test]
    fn describes_tools_without_the_full_command() {
        let secret = json!({"command": "npm publish --token=abc"});
        assert_eq!(working("powershell", secret), "Running npm publish");
        let described = json!({"command": "npm t", "description": "Run the tests"});
        assert_eq!(working("bash", described), "Run the tests");
        assert_eq!(working("edit", json!({"path": "C:\\shop\\cart.ts"})), "Editing cart.ts");
        // The input of this tool is plain text.
        assert_eq!(working("apply_patch", json!("*** Begin Patch")), "Editing files");
        assert_eq!(working("get_pull_request", json!(null)), "Using get pull request");
    }

    #[test]
    fn describes_permission_requests() {
        let shell = |extra: Value| {
            let mut request = json!({"kind": "shell", "fullCommandText": "npm i --token=abc"});
            request
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            permission(&request)
        };
        assert_eq!(shell(json!({})), "Asks to run npm i");
        assert_eq!(
            shell(json!({"intention": "Install packages"})),
            "Asks to run: Install packages"
        );
        assert_eq!(
            permission(&json!({"kind": "write", "fileName": "/shop/cart.ts"})),
            "Asks to edit cart.ts"
        );
        assert_eq!(permission(&json!({"kind": "something-new"})), "Asks for permission");
    }

    #[test]
    fn a_question_waits_for_the_user() {
        let asks = |name: &str, input: Value| describe("1", name, &input, 0).asks;
        assert_eq!(
            asks("ask_user", json!({"message": "Which **color**?"})).as_deref(),
            Some("Which color?")
        );
        assert_eq!(asks("ask_user", json!({"question": "Red?"})).as_deref(), Some("Red?"));
        assert!(asks("ask_user", json!({})).is_some());
        assert_eq!(asks("view", json!({})), None);
    }
}
