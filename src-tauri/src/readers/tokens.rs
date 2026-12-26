//! Splits a script or a database command into words, texts and marks, so that text is never taken for code.

#[derive(Clone, Copy, PartialEq)]
pub enum Language {
    JavaScript,
    /// Words are made lowercase, because capitals make no difference there.
    Sql,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Token {
    Word(String),
    /// What is between quotes.
    Text(String),
    Mark(char),
}

impl Token {
    pub fn is(&self, word: &str) -> bool {
        matches!(self, Token::Word(w) if w == word)
    }
}

pub fn tokens(source: &str, language: Language) -> Vec<Token> {
    let sql = language == Language::Sql;
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let line_comment = if sql { "--" } else { "//" };
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with(line_comment) {
            rest = rest.find('\n').map_or("", |end| &rest[end..]);
        } else if rest.starts_with("/*") {
            rest = rest.find("*/").map_or("", |end| &rest[end + 2..]);
        } else if matches!(c, '\'' | '"' | '`') {
            let (text, after) = quoted(&rest[1..], c, sql);
            // In SQL only single quotes make a text. The others are around names.
            found.push(if sql && c != '\'' {
                Token::Word(text.to_lowercase())
            } else {
                Token::Text(text)
            });
            rest = after;
        } else if is_word(c) {
            let (word, after) = rest.split_at(rest.find(|c| !is_word(c)).unwrap_or(rest.len()));
            found.push(Token::Word(if sql { word.to_lowercase() } else { word.into() }));
            rest = after;
        } else {
            if !c.is_whitespace() {
                found.push(Token::Mark(c));
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    found
}

/// The text up to the closing quote, and what comes after it.
fn quoted(source: &str, quote: char, sql: bool) -> (String, &str) {
    let mut text = String::new();
    let mut chars = source.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if c == quote {
            // SQL writes a quote inside a text twice.
            if sql && chars.next_if(|(_, next)| *next == quote).is_some() {
                text.push(quote);
                continue;
            }
            return (text, &source[at + 1..]);
        }
        if c == '\\' && !sql {
            text.extend(chars.next().map(|(_, escaped)| escaped));
        } else {
            text.push(c);
        }
    }
    (text, "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use Token::{Mark, Text, Word};

    #[test]
    fn keeps_text_apart_from_code() {
        assert_eq!(
            tokens(r#"a_1({b: "x \" y"}) // c"#, Language::JavaScript),
            [
                Word("a_1".into()),
                Mark('('),
                Mark('{'),
                Word("b".into()),
                Mark(':'),
                Text("x \" y".into()),
                Mark('}'),
                Mark(')')
            ]
        );
        assert_eq!(
            tokens("SELECT \"Id\" /* x */ = 'it''s é\\' -- c\n;", Language::Sql),
            [
                Word("select".into()),
                Word("id".into()),
                Mark('='),
                Text("it's é\\".into()),
                Mark(';')
            ]
        );
        assert_eq!(tokens("'open", Language::Sql), [Text("open".into())]);
    }
}
