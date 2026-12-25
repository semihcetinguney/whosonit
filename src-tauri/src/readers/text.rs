//! Small helpers for the text and times in session files.

use time::{format_description::well_known::Rfc3339, OffsetDateTime};

pub fn millis(timestamp: &str) -> Option<i64> {
    let time = OffsetDateTime::parse(timestamp, &Rfc3339).ok()?;
    i64::try_from(time.unix_timestamp_nanos() / 1_000_000).ok()
}

pub fn shorten(line: &str, max: usize) -> String {
    if line.chars().count() <= max {
        return line.to_string();
    }
    line.chars().take(max - 1).chain(['…']).collect()
}

/// Keeps the message that names a chat: the first one, unless that is too short to say what the
/// chat is about, such as "hi" or "wait". Then a later, longer message takes over.
pub fn keep_best_prompt(best: &mut Option<String>, new: Option<String>) {
    let says_enough = |text: &str| text.split_whitespace().count() >= 3;
    let Some(new) = new else { return };
    if best.as_deref().is_none_or(|b| !says_enough(b) && says_enough(&new)) {
        *best = Some(new);
    }
}

/// The first line of an answer, without Markdown.
pub fn plain_line(answer: &str) -> Option<String> {
    let line = answer
        .lines()
        .map(|l| l.trim().trim_start_matches(['#', '>', '-', '*', ' ']))
        .find(|l| l.chars().any(char::is_alphanumeric) && !l.starts_with(['<', '|']))?;
    let mut plain = String::new();
    let mut rest = line;
    // [text](address) becomes text.
    while let Some((before, link)) = rest.split_once('[') {
        plain.push_str(before);
        rest = link;
        if let Some((text, after)) = link.split_once("](") {
            if let Some((_, after)) = after.split_once(')') {
                plain.push_str(text);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    Some(shorten(plain.replace("**", "").replace('`', "").trim(), 120))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_short_first_message_gives_way_to_a_longer_one() {
        let best = |messages: &[&str]| {
            let mut best = None;
            for m in messages {
                keep_best_prompt(&mut best, Some(m.to_string()));
            }
            best.unwrap()
        };
        assert_eq!(
            best(&["wait", "ok", "Fix the cart total", "Add a new page"]),
            "Fix the cart total"
        );
        assert_eq!(best(&["wait", "ok"]), "wait");
    }
}
