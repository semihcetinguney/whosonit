//! Turns Claude's tool calls into short descriptions.

use serde_json::Value;

/// A tool call, reduced to what the widget shows. The input itself is not kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    /// Shown while the tool runs, such as "Editing cart.ts".
    pub working: String,
    /// Shown while Claude waits for permission, such as "Asks to edit cart.ts".
    pub asking: String,
}

fn file_name(input: &Value) -> Option<&str> {
    let path = ["file_path", "notebook_path", "path"]
        .iter()
        .find_map(|k| input.get(k)?.as_str())?;
    path.rsplit(['/', '\\']).find(|part| !part.is_empty())
}

fn text<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key)?.as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub fn describe(id: &str, name: &str, input: &Value) -> Call {
    let file = file_name(input);
    let on_file = |working: &str, asking: &str| match file {
        Some(file) => (format!("{working} {file}"), format!("Asks to {asking} {file}")),
        None => (format!("{working} a file"), format!("Asks to {asking} a file")),
    };
    let fixed = |working: &str, asking: &str| (working.to_string(), asking.to_string());
    let (working, asking) = match name {
        "Bash" | "PowerShell" => match text(input, "description") {
            Some(d) => (d.to_string(), format!("Asks to run: {d}")),
            None => fixed("Running a command", "Asks to run a command"),
        },
        "Read" => on_file("Reading", "read"),
        "Edit" | "MultiEdit" | "NotebookEdit" => on_file("Editing", "edit"),
        "Write" => on_file("Writing", "write"),
        "Glob" | "Grep" => fixed("Searching files", "Asks to search files"),
        "WebSearch" => fixed("Searching the web", "Asks to search the web"),
        "WebFetch" => fixed("Reading a web page", "Asks to open a web page"),
        "Agent" | "Task" => fixed("Waiting for a subagent", "Asks to start a subagent"),
        "AskUserQuestion" => fixed("Has a question for you", "Has a question for you"),
        "ExitPlanMode" => fixed("Plan is ready for you", "Plan is ready for you"),
        "Skill" => match text(input, "skill") {
            Some(skill) => (
                format!("Using the {skill} skill"),
                format!("Asks to use the {skill} skill"),
            ),
            None => fixed("Using a skill", "Asks to use a skill"),
        },
        _ => {
            // mcp__server__do_something
            let plain = name
                .strip_prefix("mcp__")
                .and_then(|n| n.split_once("__"))
                .map_or(name, |(_, tool)| tool);
            let plain = plain.replace('_', " ");
            (format!("Using {plain}"), format!("Asks to use {plain}"))
        }
    };
    Call {
        id: id.to_string(),
        working,
        asking,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn both(name: &str, input: Value) -> (String, String) {
        let c = describe("1", name, &input);
        (c.working, c.asking)
    }

    #[test]
    fn shows_only_the_file_name() {
        let expected = ("Editing cart.ts".to_string(), "Asks to edit cart.ts".to_string());
        assert_eq!(both("Edit", json!({"file_path": "C:\\shop\\src\\cart.ts"})), expected);
        assert_eq!(both("Edit", json!({"file_path": "/shop/src/cart.ts"})), expected);
        assert_eq!(both("Write", json!({})).0, "Writing a file");
    }

    #[test]
    fn prefers_the_description_of_a_command() {
        assert_eq!(
            both("Bash", json!({"command": "npm t", "description": "Run the tests"})).0,
            "Run the tests"
        );
        assert_eq!(
            both("PowerShell", json!({"command": "npm t"})).1,
            "Asks to run a command"
        );
    }

    #[test]
    fn names_connector_and_unknown_tools() {
        assert_eq!(both("mcp__shop__list_orders", json!({})).0, "Using list orders");
        assert_eq!(both("NewTool", json!(null)).1, "Asks to use NewTool");
    }
}
