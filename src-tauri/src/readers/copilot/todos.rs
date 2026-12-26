//! Copilot's to-do list. It is a table called `todos` in a database that is never opened here. The
//! commands that change it are in the session file too, and they are enough to follow the list.

use serde_json::Value;

use crate::{
    model::Step,
    readers::{
        steps::{State, Steps},
        tokens::{tokens, Language, Token},
    },
};

#[derive(Debug, Default)]
pub struct Todos {
    steps: Steps,
    /// A command was too difficult to follow. Showing no step is better than a wrong one.
    lost: bool,
    /// Commands without a result yet, with the id of their call.
    running: Vec<(String, String)>,
}

/// The rows that a command is about: all of these have to be true.
enum Condition {
    Id(Vec<String>),
    State(State),
}

impl Todos {
    pub fn current(&self) -> Option<Step> {
        self.steps.current().filter(|_| !self.lost)
    }

    /// Subagents use the same list, so this gets the events of all of them.
    pub fn add(&mut self, kind: &str, data: &Value) {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
        match kind {
            "tool.execution_start" if data["toolName"] == "sql" => {
                let query = text(&data["arguments"]["query"]);
                self.running.push((text(&data["toolCallId"]), query));
            }
            "tool.execution_complete" => {
                let id = text(&data["toolCallId"]);
                if let Some(at) = self.running.iter().position(|(call, _)| *call == id) {
                    let (_, query) = self.running.remove(at);
                    if data["success"] == true {
                        self.run(&query);
                    }
                }
            }
            _ => {}
        }
    }

    fn run(&mut self, query: &str) {
        let tokens = tokens(query, Language::Sql);
        for command in tokens.split(|t| *t == Token::Mark(';')) {
            if self.follow(command).is_none() {
                self.lost = true;
            }
        }
    }

    /// None if it may have changed the list in a way that is not understood.
    fn follow(&mut self, command: &[Token]) -> Option<()> {
        let has = |word: &str| command.iter().any(|t| t.is(word));
        let Some(Token::Word(verb)) = command.first() else {
            return Some(());
        };
        if !has("todos") {
            return Some(());
        }
        match verb.as_str() {
            "select" | "create" => Some(()),
            "with" if !["insert", "update", "delete"].into_iter().any(has) => Some(()),
            "insert" | "replace" => self.insert(command),
            "update" => self.update(command),
            "delete" => self.delete(command),
            _ => None,
        }
    }

    fn insert(&mut self, command: &[Token]) -> Option<()> {
        let (start, rest) = split_at_word(command, "into")?;
        let Some(mut rest) = after_table(rest) else {
            return Some(());
        };
        let mut columns = vec!["id", "title", "description", "status"];
        if rest.first() == Some(&Token::Mark('(')) {
            let (names, after) = group(rest)?;
            columns = names.split(is_comma).map(|n| only_word(n)).collect::<Option<_>>()?;
            rest = after;
        }
        let (before, mut rest) = split_at_word(rest, "values")?;
        if !before.is_empty() {
            return None;
        }
        let id_at = columns.iter().position(|c| *c == "id")?;
        let status_at = columns.iter().position(|c| *c == "status");
        let mut steps = Vec::new();
        loop {
            let (row, after) = group(rest)?;
            let values = split_values(row);
            let id = only_text(values.get(id_at)?)?;
            let state = match status_at.and_then(|at| values.get(at)) {
                Some(status) => State::named(only_text(status)?)?,
                None => State::Open,
            };
            steps.push((id.to_string(), state));
            match after {
                [] => break,
                [Token::Mark(','), more @ ..] => rest = more,
                _ => return None,
            }
        }
        if start.iter().any(|t| t.is("ignore")) {
            steps.retain(|(id, _)| !self.steps.has(id));
        }
        if !steps.is_empty() {
            self.steps.add(steps);
        }
        Some(())
    }

    fn update(&mut self, command: &[Token]) -> Option<()> {
        let (start, rest) = split_at_word(command, "set")?;
        if !start.last()?.is("todos") {
            return Some(());
        }
        let (changes, filter) = split_at_word(rest, "where").unwrap_or((rest, &[]));
        let mut state = None;
        for change in split_values(changes) {
            if change.first()?.is("status") {
                let [_, Token::Mark('='), Token::Text(name)] = change else {
                    return None;
                };
                state = Some(State::named(name)?);
            }
        }
        if state.is_some() {
            self.change(filter, state)?;
        }
        Some(())
    }

    fn delete(&mut self, command: &[Token]) -> Option<()> {
        let (_, rest) = split_at_word(command, "from")?;
        match after_table(rest) {
            None => Some(()),
            Some([]) => {
                // Whatever was in the list, it is empty now.
                *self = Self {
                    running: std::mem::take(&mut self.running),
                    ..Self::default()
                };
                Some(())
            }
            Some(rest) => match split_at_word(rest, "where")? {
                ([], filter) => self.change(filter, None),
                _ => None,
            },
        }
    }

    fn change(&mut self, filter: &[Token], to: Option<State>) -> Option<()> {
        let mut conditions = Vec::new();
        if !filter.is_empty() {
            for condition in filter.split(|t| t.is("and")) {
                conditions.push(read_condition(condition)?);
            }
        }
        let matches = |id: &str, state: State| {
            conditions.iter().all(|c| match c {
                Condition::Id(ids) => ids.iter().any(|i| i == id),
                Condition::State(wanted) => *wanted == state,
            })
        };
        self.steps.change(matches, to);
        Some(())
    }
}

fn read_condition(condition: &[Token]) -> Option<Condition> {
    match condition {
        [column, Token::Mark('='), Token::Text(value)] if column.is("id") => Some(Condition::Id(vec![value.clone()])),
        [column, Token::Mark('='), Token::Text(value)] if column.is("status") => {
            // Blocked and pending are the same here, so a command for only one of them can't be followed.
            let state = State::named(value).filter(|s| *s != State::Open)?;
            Some(Condition::State(state))
        }
        [column, word, list @ ..] if column.is("id") && word.is("in") => {
            let (ids, after) = group(list)?;
            let ids = ids.split(is_comma).map(|id| only_text(id).map(Into::into));
            after.is_empty().then(|| ids.collect::<Option<_>>())?.map(Condition::Id)
        }
        _ => None,
    }
}

fn is_comma(token: &Token) -> bool {
    *token == Token::Mark(',')
}

fn split_at_word<'a>(tokens: &'a [Token], word: &str) -> Option<(&'a [Token], &'a [Token])> {
    let at = tokens.iter().position(|t| t.is(word))?;
    Some((&tokens[..at], &tokens[at + 1..]))
}

/// What comes after the name of the table. None if it is another table.
fn after_table(tokens: &[Token]) -> Option<&[Token]> {
    tokens
        .split_first()
        .filter(|(name, _)| name.is("todos"))
        .map(|(_, rest)| rest)
}

fn only_word(tokens: &[Token]) -> Option<&str> {
    match tokens {
        [Token::Word(word)] => Some(word),
        _ => None,
    }
}

fn only_text(tokens: &[Token]) -> Option<&str> {
    match tokens {
        [Token::Text(text)] => Some(text),
        _ => None,
    }
}

/// What is between the bracket at the start and the one that closes it, and what comes after.
fn group(tokens: &[Token]) -> Option<(&[Token], &[Token])> {
    let mut depth = 0;
    for (at, token) in tokens.iter().enumerate() {
        match token {
            Token::Mark('(') => depth += 1,
            Token::Mark(')') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return (at > 0).then(|| (&tokens[1..at], &tokens[at + 1..]));
        }
    }
    None
}

/// Splits at the commas that are not inside brackets, such as those of a function.
fn split_values(tokens: &[Token]) -> Vec<&[Token]> {
    let mut depth = 0;
    tokens
        .split(|token| {
            match token {
                Token::Mark('(') => depth += 1,
                Token::Mark(')') => depth -= 1,
                _ => {}
            }
            depth == 0 && is_comma(token)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn after(queries: &[&str]) -> Option<(usize, usize)> {
        let mut todos = Todos::default();
        for query in queries {
            todos.run(query);
        }
        todos.current().map(|s| (s.number, s.total))
    }

    const LIST: &str = "INSERT INTO todos (id, title, description) VALUES
        ('read', 'Read it', 'Look at cart.ts; it''s small'), ('fix', 'Fix (all) of it', NULL), ('test', 'Test it', 'npm test');";

    #[test]
    fn follows_the_list() {
        assert_eq!(after(&[LIST]), Some((1, 3)));
        assert_eq!(
            after(&[
                LIST,
                "UPDATE todos SET status = 'done', updated_at = datetime('now', 'utc') WHERE id = 'read'; update todos set status='in_progress' where id='fix'"
            ]),
            Some((2, 3))
        );
        assert_eq!(
            after(&[LIST, "UPDATE todos SET status='done' WHERE id IN ('read', 'fix')"]),
            Some((3, 3))
        );
        assert_eq!(after(&[LIST, "DELETE FROM todos WHERE id = 'read'"]), Some((1, 2)));
        assert_eq!(after(&[LIST, "UPDATE todos SET status = 'done'"]), None);
        assert_eq!(
            after(&["INSERT OR REPLACE INTO todos VALUES ('a', 'A', '', 'done'), ('b', 'B', '', 'in_progress')"]),
            Some((2, 2))
        );
        assert_eq!(
            after(&[LIST, "INSERT OR IGNORE INTO todos (id, title) VALUES ('read', 'Again')"]),
            Some((1, 3))
        );
    }

    #[test]
    fn ignores_commands_that_do_not_change_it() {
        for other in [
            "SELECT * FROM todos WHERE status = 'pending' AND id NOT IN (SELECT todo_id FROM todo_deps)",
            "INSERT INTO todo_deps (todo_id, depends_on) SELECT 'fix', id FROM todos",
            "UPDATE todos SET description = 'status = done' WHERE id = 'read'",
            "DELETE FROM notes",
        ] {
            assert_eq!(after(&[LIST, other]), Some((1, 3)), "{other}");
        }
    }

    #[test]
    fn shows_no_step_once_it_can_not_follow_until_the_list_starts_over() {
        for difficult in [
            "UPDATE todos SET status = 'done' WHERE id LIKE 'r%'",
            "UPDATE todos SET status = 'done' WHERE id = 'read' OR id = 'fix'",
            "UPDATE todos SET status = 'done' WHERE status = 'pending'",
            "INSERT INTO todos (id, title) SELECT id, name FROM notes",
            "DROP TABLE todos",
        ] {
            assert_eq!(after(&[LIST, difficult]), None, "{difficult}");
            assert_eq!(after(&[LIST, difficult, "DELETE FROM todos", LIST]), Some((1, 3)));
        }
    }

    #[test]
    fn a_command_counts_only_when_it_worked() {
        let mut todos = Todos::default();
        let start = |id: &str| json!({"toolCallId": id, "toolName": "sql", "arguments": {"query": LIST}});
        todos.add("tool.execution_start", &start("a"));
        todos.add("tool.execution_complete", &json!({"toolCallId": "a", "success": false}));
        assert_eq!(todos.current(), None);
        todos.add("tool.execution_start", &start("b"));
        todos.add("tool.execution_complete", &json!({"toolCallId": "b", "success": true}));
        assert!(todos.current().is_some());
    }
}
