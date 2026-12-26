//! Codex's to-do list. It writes the whole list again with `update_plan`, as JSON or from a script.

use crate::readers::{
    steps::{State, Steps},
    tokens::{tokens, Language, Token},
};

/// The new list, if this call changes it. A list that can't be read is empty, so that no wrong step is shown.
pub fn plan(name: &str, input: &str) -> Option<Steps> {
    if name != "update_plan" && !(name == "exec" && input.contains("update_plan")) {
        return None;
    }
    let tokens = tokens(input, Language::JavaScript);
    let start = if name == "exec" {
        let calls = |pair: &[Token]| pair[0].is("update_plan") && pair[1] == Token::Mark('(');
        tokens.windows(2).rposition(calls)? + 1
    } else {
        0
    };
    Some(states(&tokens[start..]).map_or_else(Steps::default, Steps::whole))
}

/// The `status` of every `step` between the first bracket and the one that closes it.
fn states(tokens: &[Token]) -> Option<Vec<State>> {
    let (mut states, mut steps, mut depth) = (Vec::new(), 0, 0);
    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::Mark('(' | '[' | '{') => depth += 1,
            Token::Mark(')' | ']' | '}') => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            Token::Word(key) | Token::Text(key) if tokens.get(i + 1) == Some(&Token::Mark(':')) => match key.as_str() {
                "step" => steps += 1,
                "status" => match tokens.get(i + 2)? {
                    Token::Text(name) => states.push(State::named(name)?),
                    _ => return None,
                },
                _ => {}
            },
            _ => {}
        }
    }
    (states.len() == steps).then_some(states)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(name: &str, input: &str) -> Option<(usize, usize)> {
        let step = plan(name, input)?.current()?;
        Some((step.number, step.total))
    }

    #[test]
    fn reads_a_plan_from_json_or_a_script() {
        let json = r#"{"explanation":"status: x","plan":[{"step":"Read","status":"completed"},{"step":"Fix","status":"in_progress"},{"step":"Test","status":"pending"}]}"#;
        assert_eq!(step("update_plan", json), Some((2, 3)));
        let script = r#"await tools.update_plan({plan: [{step: "Read", status: "in_progress"}]});
            const r = await tools.update_plan({plan: [
                {step: "Set {status: \"pending\"}", status: "completed"}, {status: 'completed', step: `Fix`}, {step: "Test", status: "pending"}]});
            await tools.exec_command({cmd: "x", status: "other"});"#;
        assert_eq!(step("exec", script), Some((3, 3)));
    }

    #[test]
    fn shows_no_step_if_the_plan_is_unclear() {
        for script in [
            "tools.update_plan({plan})",
            "tools.update_plan({plan: names.map((step, i) => ({step, status: i ? 'pending' : 'completed'}))})",
            "tools.update_plan({plan: [{step: 'a', status: 'later'}]})",
        ] {
            assert_eq!(plan("exec", script), Some(Steps::default()), "{script}");
        }
    }

    #[test]
    fn other_calls_leave_the_plan_alone() {
        assert_eq!(plan("exec", r#"tools.exec_command({cmd: "rg update_plan"})"#), None);
        assert_eq!(plan("wait", "{}"), None);
    }
}
