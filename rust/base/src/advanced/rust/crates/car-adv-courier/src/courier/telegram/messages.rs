//! What a message or a reply of Telegram says: a command and its task, the messages of a reply, the first one's place.

use super::*;

/// `str.split()` of a Python text: on runs of Unicode white space.
pub(super) fn py_split(text: &str) -> Vec<&str> {
    text.split(car_machine::pytext::is_space)
        .filter(|part| !part.is_empty())
        .collect()
}

impl Poller {
    /// A reply that cannot be read, asked for from `offset`: the next read asks for one message alone, and one that `alone`
    /// still cannot be read is passed over. The seconds to wait before it - none past [`CUT_WAITS`] replies cut at the
    /// limit, or a run of a stranger's long messages holds the paired chat's commands until they are too old.
    pub(super) fn unread(
        &mut self,
        kept: (&str, &Value),
        offset: i64,
        alone: bool,
        reply: &[u8],
    ) -> Result<f64, crate::state::Error> {
        let mut goes_on = !alone;
        if !alone {
            self.alone = true;
        } else if let Some(first) = first_update_id(reply)
            && first >= offset
        {
            goes_on = self.keep_offset(kept, offset, first.saturating_add(1))?;
        }
        if reply.len() < http::MAX_REPLY {
            return Ok(AFTER_FAILURE);
        }
        self.cut += 1;
        Ok(if goes_on && self.cut > CUT_WAITS {
            0.0
        } else {
            AFTER_FAILURE
        })
    }
}

/// `parse(text)`: (command, `task N` or None) of a message's text, or (None, None) for anything that is not one.
pub fn parse(text: &Value) -> (Option<&'static str>, Option<String>) {
    let Value::Str(raw) = text else {
        return (None, None);
    };
    if raw.code_points().count() > MAX_TEXT {
        return (None, None);
    }
    let text = address::text_of(text).unwrap_or_default();
    let words = py_split(car_machine::pytext::strip(&text));
    let Some(first) = words.first() else {
        return (None, None);
    };
    let command = first.split('@').next().unwrap_or("").to_lowercase();
    let Some((name, _)) = COMMANDS.iter().find(|(name, _)| *name == command) else {
        return (None, None);
    };
    let mut rest: Vec<&str> = words[1..].to_vec();
    if !TAKES_TASK.contains(name) {
        return if rest.is_empty() {
            (Some(name), None)
        } else {
            (None, None)
        };
    }
    if rest.len() == 2 && rest[0].to_lowercase() == "task" {
        rest.remove(0);
    }
    if rest.len() == 1 {
        let number = rest[0];
        if number.is_ascii()
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
            && !number.starts_with('0')
            && number.len() <= 4
        {
            return (Some(name), Some(format!("task {number}")));
        }
    }
    (None, None)
}

/// `readable(reply)`: the updates of a getUpdates reply, or None for a reply that cannot be read as one. `Err` is the
/// RecursionError of a reply nested too deep.
pub fn readable(reply: &[u8]) -> Result<Option<Vec<Map>>, ()> {
    channels::readable(reply)
}

/// `UPDATE_ID.search(reply)`: the first `"update_id": N` after `{` or `,` (N of 1 to 19 digits), as a number.
pub fn first_update_id(reply: &[u8]) -> Option<i64> {
    let key = b"\"update_id\"";
    let mut at = 0;
    while at < reply.len() {
        if reply[at] == b'{' || reply[at] == b',' {
            let mut cursor = at + 1;
            while cursor < reply.len() && is_regex_space(reply[cursor]) {
                cursor += 1;
            }
            if reply[cursor..].starts_with(key) {
                cursor += key.len();
                while cursor < reply.len() && is_regex_space(reply[cursor]) {
                    cursor += 1;
                }
                if reply.get(cursor) == Some(&b':') {
                    cursor += 1;
                    while cursor < reply.len() && is_regex_space(reply[cursor]) {
                        cursor += 1;
                    }
                    let start = cursor;
                    while cursor < reply.len()
                        && reply[cursor].is_ascii_digit()
                        && cursor - start < 19
                    {
                        cursor += 1;
                    }
                    if cursor > start {
                        let digits = std::str::from_utf8(&reply[start..cursor]).ok()?;
                        return digits.parse::<i64>().ok().or(Some(i64::MAX));
                    }
                }
            }
        }
        at += 1;
    }
    None
}

/// `\s` of a bytes pattern: ASCII white space.
fn is_regex_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}
