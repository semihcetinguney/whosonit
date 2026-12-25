//! Describes a shell command without its details, because a full command can contain passwords.

pub fn command_text(command: &str) -> String {
    const READ: [&str; 6] = ["get-content", "cat", "type", "sed", "head", "tail"];
    const SEARCH: [&str; 8] = [
        "rg",
        "grep",
        "findstr",
        "select-string",
        "get-childitem",
        "ls",
        "dir",
        "find",
    ];
    /// Programs whose first word says what they do.
    const WITH_TASK: [&str; 8] = ["npm", "pnpm", "yarn", "bun", "git", "cargo", "dotnet", "go"];

    let mut words = command.split_whitespace();
    let is_plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let program = words
        .next()
        .and_then(|w| w.rsplit(['/', '\\']).next())
        .map(|w| w.strip_suffix(".exe").or_else(|| w.strip_suffix(".cmd")).unwrap_or(w))
        .filter(|w| is_plain(w) && w.len() <= 30);
    let Some(program) = program else {
        return "Running a command".into();
    };
    let lower = program.to_lowercase();
    if READ.contains(&lower.as_str()) {
        return "Reading files".into();
    }
    if SEARCH.contains(&lower.as_str()) {
        return "Searching files".into();
    }
    let is_task =
        |w: &&str| w.len() <= 20 && w.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !w.starts_with('-');
    let mut text = format!("Running {program}");
    if WITH_TASK.contains(&lower.as_str()) {
        if let Some(task) = words.next().filter(is_task) {
            text = format!("{text} {task}");
            if let Some(script) = words.next().filter(|_| task == "run").filter(is_task) {
                text = format!("{text} {script}");
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_everything_that_can_be_secret() {
        assert_eq!(command_text("npm run build -- --token=abc"), "Running npm run build");
        assert_eq!(command_text("curl -H 'Authorization: abc' example.com"), "Running curl");
        assert_eq!(command_text("$env:KEY='abc'; npm test"), "Running a command");
    }
}
