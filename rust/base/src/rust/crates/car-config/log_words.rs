//! Validate the product file before emitting just the replacements.
use std::collections::BTreeMap;

use crate::logbook_gen::{MESSAGES, SKIP_WORDS};
use car_machine::json::{Value, from_str};

use crate::recorded::{RECORDED_ONLY, RECORDED_TEXT};

type Words = BTreeMap<String, String>;

fn space(text: &str) -> &str {
    text.trim_start_matches([' ', '\r', '\n', '\t'])
}

// Read one quoted token at a time so duplicate keys still have names. Let the
// JSON reader handle escapes, including different spellings of the same key.
fn string(input: &mut &str) -> Result<String, String> {
    let mut chars = input.chars();
    if chars.next() == Some('"') {
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => {
                    let rest = chars.as_str();
                    let end = input
                        .len()
                        .checked_sub(rest.len())
                        .ok_or("invalid string")?;
                    let token = input.get(..end).ok_or("invalid string")?;
                    *input = space(rest);
                    if let Ok(Value::Str(text)) = &from_str(token)
                        && let Some(word) = text.as_str()
                    {
                        return Ok(word.to_owned());
                    }
                    break;
                }
                _ => {}
            }
        }
    }
    Err("expected a JSON string".into())
}

fn parse(raw: &str) -> Result<Words, String> {
    let mut rest = space(
        space(raw)
            .strip_prefix('{')
            .ok_or("expected a JSON object")?,
    );
    let mut words = Words::new();
    if !rest.starts_with('}') {
        loop {
            let key = string(&mut rest)?;
            rest = space(
                rest.strip_prefix(':')
                    .ok_or_else(|| format!("{key}: missing colon"))?,
            );
            let value = string(&mut rest).map_err(|e| format!("{key}: {e}"))?;
            if words.insert(key.clone(), value).is_some() {
                return Err(format!("{key}: duplicate key"));
            }
            let Some(next) = rest.strip_prefix(',') else {
                break;
            };
            rest = space(next);
        }
    }
    match rest.strip_prefix('}') {
        Some(end) if space(end).is_empty() => Ok(words),
        _ => Err("expected end of JSON object".into()),
    }
}

fn placeholders(mut text: &str) -> Option<Vec<&str>> {
    let mut names = Vec::new();
    while let Some((before, after)) = text.split_once('{') {
        let (name, rest) = after.split_once('}')?;
        if before.contains('}') || name.contains('{') {
            return None;
        }
        names.push(name);
        text = rest;
    }
    names.sort_unstable();
    (!text.contains('}')).then_some(names)
}

fn check(raw: &str, base: &BTreeMap<String, &str>) -> Result<Words, String> {
    let words = parse(raw)?;
    let mut errors = Vec::new();
    for (key, sentence) in &words {
        match base.get(key) {
            None => errors.push(format!("{key}: unknown key")),
            Some(old) if placeholders(old) != placeholders(sentence) => {
                errors.push(format!("{key}: placeholders differ"))
            }
            _ => {}
        }
    }
    for (key, old) in base {
        let text = words
            .get(key)
            .map_or(*old, String::as_str)
            .to_ascii_lowercase();
        if text.contains("codex") || text.contains("chatgpt") {
            errors.push(format!("{key}: still names Codex or ChatGPT"));
        }
    }
    if errors.is_empty() {
        Ok(words)
    } else {
        Err(errors.join("\n"))
    }
}

/// `extra_skips` is the names row of that name: reasons only this product gives, which the log otherwise calls "unspecified".
pub fn replacements(raw: &str, extra_skips: &str) -> Result<Words, String> {
    let mut base = BTreeMap::from([(RECORDED_ONLY.to_owned(), RECORDED_TEXT)]);
    for &(code, reason, sentence) in MESSAGES {
        let key = reason.map_or_else(|| code.to_owned(), |why| format!("{code}/{why}"));
        base.insert(key, sentence);
    }
    for &(reason, sentence) in SKIP_WORDS {
        base.insert(format!("not_taken_up/{reason}"), sentence);
    }
    for reason in extra_skips.split_ascii_whitespace() {
        base.entry(format!("not_taken_up/{reason}"))
            .or_insert("unspecified");
    }
    check(raw, &base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_strings_only() {
        assert!(parse("{}").unwrap().is_empty());
        for raw in ["[]", "null", r#"{"x":"a",}"#, r#"{"x":"a"}x"#] {
            assert!(parse(raw).is_err());
        }
        for raw in [
            r#"{"x":[]}"#,
            r#"{"x":{}}"#,
            r#"{"x":2}"#,
            r#"{"x":"one","\u0078":"two"}"#,
        ] {
            assert!(parse(raw).unwrap_err().contains('x'));
        }
        assert_eq!(parse(r#"{"x":"\"\\\n"}"#).unwrap()["x"], "\"\\\n");
    }

    #[test]
    fn finished_sentences_and_placeholders() {
        let base = BTreeMap::from([
            ("a".into(), "CoDeX {detail} {reason}"),
            ("b".into(), "ordinary"),
        ]);
        let valid = r#"{"a":"{reason} before {detail}"}"#;
        assert_eq!(check(valid, &base).unwrap().len(), 1);
        for raw in [
            "{}",
            r#"{"a":"{reason}"}"#,
            r#"{"a":"{reason} {detail} {detail}"}"#,
            r#"{"a":"{reason} {other}"}"#,
            r#"{"a":"{detail} {reason} CHATgpt"}"#,
        ] {
            assert!(check(raw, &base).unwrap_err().contains("a:"));
        }
        assert!(
            check(r#"{"wrong":"new"}"#, &base)
                .unwrap_err()
                .contains("wrong:")
        );
        let missing = replacements("{}", "").unwrap_err();
        for key in [
            "queue_submission_started:",
            "waiting_for_loaded_thread/notLoaded:",
            "not_taken_up/unknown_conversation:",
        ] {
            assert!(missing.contains(key));
        }
        // A reason of the product's own may be worded, and only where its row names it.
        let own = r#"{"not_taken_up/still_busy":"it is still at work"}"#;
        let unknown = "not_taken_up/still_busy: unknown key";
        assert!(replacements(own, "other").unwrap_err().contains(unknown));
        let known = replacements(own, "other still_busy").unwrap_err();
        assert!(!known.contains("still_busy") && known.contains("still names"));
    }
}
