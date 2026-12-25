//! Turns Codex's tool calls into short descriptions.
//!
//! Codex mostly runs small scripts that call tools, such as `await tools.exec_command({cmd: "npm test"})`.
//! Only the kind of work is shown. A full command can contain passwords, so that is left out.

use crate::readers::{command::command_text, text::shorten};

/// A tool call, reduced to what the widget shows. The input itself is not kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    /// Shown while the tool runs, such as "Editing cart.ts".
    pub working: String,
    /// Set if the call asks to run outside the sandbox. Codex does not record whether
    /// the user already answered.
    pub approval: Option<String>,
}

pub fn describe(id: &str, name: &str, input: &str) -> Call {
    let tool = if name == "exec" { last_tool(input) } else { Some(name) };
    let approval = input
        .contains("require_escalated")
        .then(|| match string_value(input, "justification") {
            Some(reason) if !reason.trim().is_empty() => {
                format!(
                    "May need approval: {}",
                    shorten(reason.trim().lines().next().unwrap_or_default(), 100)
                )
            }
            _ => "May need approval".into(),
        });
    Call {
        id: id.to_string(),
        working: working(tool, input),
        approval,
    }
}

fn working(tool: Option<&str>, input: &str) -> String {
    let Some(tool) = tool else {
        return "Running code".into();
    };
    match tool {
        "exec_command" | "shell" | "shell_command" => {
            let command = string_value(input, "cmd").or_else(|| string_value(input, "command"));
            return command.map_or_else(|| "Running a command".into(), |c| command_text(&c));
        }
        "apply_patch" => return patch_text(input),
        "write_stdin" | "wait" => "Waiting for a command",
        "web__run" | "web_search" => "Searching the web",
        "view_image" => "Looking at an image",
        "js" | "mcp__node_repl__js" => "Running code",
        "spawn_agent" => "Starting a subagent",
        "wait_agent" => "Waiting for subagents",
        "send_message" | "list_agents" => "Working with subagents",
        "request_user_input_async" | "request_user_input" => "Has a question for you",
        "sleep" => "Waiting",
        _ => {
            // mcp__server__do_something
            let plain = tool
                .strip_prefix("mcp__")
                .and_then(|n| n.split_once("__"))
                .map_or(tool, |(_, t)| t);
            return format!("Using {}", plain.replace('_', " "));
        }
    }
    .into()
}

/// The last `tools.<name>(` in a script.
fn last_tool(script: &str) -> Option<&str> {
    script.rmatch_indices("tools.").find_map(|(at, found)| {
        let rest = &script[at + found.len()..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_')?;
        (end > 0 && rest[end..].starts_with('(')).then(|| &rest[..end])
    })
}

/// The text behind `key:` or `"key":`, in a script or in JSON.
fn string_value(input: &str, key: &str) -> Option<String> {
    input.match_indices(key).find_map(|(at, _)| {
        if input[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            return None;
        }
        let rest = input[at + key.len()..].trim_start_matches(['"', '\'']).trim_start();
        let rest = rest.strip_prefix(':')?.trim_start();
        let rest = rest.strip_prefix("String.raw").unwrap_or(rest);
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
        let mut text = String::new();
        let mut chars = rest[1..].chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next()? {
                    'n' | 'r' => text.push('\n'),
                    't' => text.push(' '),
                    other => text.push(other),
                },
                c if c == quote => return Some(text),
                c => text.push(c),
            }
        }
        None
    })
}

fn patch_text(patch: &str) -> String {
    let files = |marker: &str| {
        patch
            .split(marker)
            .skip(1)
            // The patch can be inside a script, where a new line is written as \n.
            .filter_map(|rest| rest.split(['\n', '\r', '"', '`']).next())
            .map(|path| path.split("\\n").next().unwrap_or(path).trim().to_string())
            .collect::<Vec<_>>()
    };
    let (edited, added, deleted) = (
        files("*** Update File: "),
        files("*** Add File: "),
        files("*** Delete File: "),
    );
    let total = edited.len() + added.len() + deleted.len();
    let (verb, path) = match (edited.first(), added.first(), deleted.first()) {
        _ if total > 1 => return format!("Editing {total} files"),
        (Some(path), _, _) => ("Editing", path),
        (_, Some(path), _) => ("Writing", path),
        (_, _, Some(path)) => ("Deleting", path),
        _ => return "Editing files".into(),
    };
    match path.rsplit(['/', '\\']).find(|p| !p.is_empty()) {
        Some(file) => format!("{verb} {file}"),
        None => format!("{verb} a file"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(input: &str) -> String {
        describe("1", "exec", input).working
    }

    #[test]
    fn describes_commands_without_their_details() {
        let run = |cmd: &str| {
            script(&format!(
                "const r = await tools.exec_command({{cmd:{cmd:?},workdir:\"C:\\\\shop\"}});"
            ))
        };
        assert_eq!(run("npm run build -- --token=abc"), "Running npm run build");
        assert_eq!(run("git status --short"), "Running git status");
        assert_eq!(run("python deploy.py --password hunter2"), "Running python");
        assert_eq!(run("Get-Content -Raw 'a \"b\".txt'"), "Reading files");
        assert_eq!(run("rg -n cart src"), "Searching files");
        assert_eq!(run("$env:KEY='abc'; npm test"), "Running a command");
        assert_eq!(script("await tools.exec_command(options)"), "Running a command");
    }

    #[test]
    fn names_the_edited_file() {
        let one = r#"const p = "*** Begin Patch\n*** Update File: C:/shop/src/cart.ts\n@@\n-a\n+b\n*** End Patch"; await tools.apply_patch(p);"#;
        assert_eq!(script(one), "Editing cart.ts");
        let two =
            "await tools.apply_patch(`*** Begin Patch\n*** Add File: a.ts\n+a\n*** Update File: b.ts\n*** End Patch`)";
        assert_eq!(script(two), "Editing 2 files");
    }

    #[test]
    fn describes_other_tools() {
        assert_eq!(script("text(ALL_TOOLS.length)"), "Running code");
        assert_eq!(script("await tools.mcp__shop__list_orders({})"), "Using list orders");
        assert_eq!(describe("1", "wait", "{}").working, "Waiting for a command");
        assert_eq!(
            describe("1", "exec_command", r#"{"cmd":"cargo test"}"#).working,
            "Running cargo test"
        );
    }

    #[test]
    fn notices_a_possible_approval() {
        let input = r#"await tools.exec_command({cmd:"npm i", sandbox_permissions:"require_escalated", justification:"Install the packages?"})"#;
        let call = describe("1", "exec", input);
        assert_eq!(
            call.approval.as_deref(),
            Some("May need approval: Install the packages?")
        );
        assert_eq!(describe("1", "exec", "tools.view_image({})").approval, None);
    }
}
