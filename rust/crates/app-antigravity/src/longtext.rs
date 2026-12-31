//! Longer reset and queued messages. Count the argument that the relay actually starts on Windows.
use crate::{delivery::is_marker, step_id::is_uuid, text::strip};

pub const SHORT_LIMIT: usize = 2000;
/// The measured 29,956 characters plus a blank line and the short marker.
pub const ADVANCED_TEXT: usize = 30_000;
/// UTF-8 JSON can need three bytes for a single BMP code unit, beside the bounded request fields.
pub const ADVANCED_RECORD: usize = 128 * 1024;
/// Includes the terminating NUL passed to CreateProcessW.
pub const COMMAND_LINE: usize = 32_767;

/// The units of one normal Rust `Command::arg` on Windows, including its quotes and escape characters.
pub fn argument_units(arg: &[u16]) -> Option<usize> {
    if arg.contains(&0) {
        return None;
    }
    let quoted = arg.is_empty() || arg.iter().any(|&c| c == 32 || c == 9);
    let mut size = arg.len().checked_add(if quoted { 2 } else { 0 })?;
    let mut slashes = 0usize;
    for &unit in arg {
        match unit {
            92 => {
                slashes = slashes.checked_add(1)?;
                continue;
            }
            34 => {
                size = size.checked_add(slashes)?.checked_add(1)?;
            }
            _ => {}
        }
        slashes = 0;
    }
    if quoted {
        size = size.checked_add(slashes)?;
    }
    Some(size)
}

pub struct Launch<'a> {
    /// The actual resolved program path, whose argv[0] Rust always quotes.
    pub program: &'a [u16],
    /// Launcher arguments before `send-message`, in their exact UTF-16 representation.
    pub prefix: &'a [&'a [u16]],
    pub conversation: &'a str,
    pub model: Option<&'a str>,
}

/// Include the program, launcher prefix, send arguments, separating spaces and the terminating NUL.
pub fn command_units(launch: &Launch<'_>, marked: &str) -> Option<usize> {
    if launch.program.is_empty()
        || launch.program.iter().any(|&c| matches!(c, 0 | 34))
        || !is_uuid(launch.conversation)
    {
        return None;
    }
    let mut size = launch.program.len().checked_add(3)?;
    for argument in launch.prefix {
        size = size
            .checked_add(1)?
            .checked_add(argument_units(argument)?)?;
    }
    let model = launch.model.map(|model| format!("--model={model}"));
    for arg in [
        Some("send-message"),
        Some("--as-user"),
        model.as_deref(),
        Some(launch.conversation),
        Some(marked),
    ]
    .into_iter()
    .flatten()
    {
        size = size
            .checked_add(1)?
            .checked_add(argument_units(&arg.encode_utf16().collect::<Vec<_>>())?)?;
    }
    Some(size)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Unknown,
    InvalidText,
    TooManyCharacters { actual: usize, maximum: usize },
    TooManyUnits { actual: usize, maximum: usize },
    RequestTooLarge { actual: usize, maximum: usize },
    Accept { marked: String, units: usize },
}

pub struct Facts<'a> {
    pub words: Option<&'a str>,
    pub longer: Option<bool>,
    /// Content checks shared with the person's reset and queue messages (including product-owned text).
    pub valid_content: Option<bool>,
    pub marker: Option<&'a str>,
    pub launch: Option<&'a Launch<'a>>,
    /// Exact encoded request length at the writer, or its checked upper bound at the editor.
    pub request_bytes: Option<usize>,
}

/// No truncation: the accepted text is the exact original words and the caller's marker, after the one space that
/// words beginning with a dash need (`models::carried`).
pub fn check(f: &Facts<'_>) -> Decision {
    use Decision::*;
    let Some(words) = f.words else {
        return Unknown;
    };
    if strip(words).is_empty()
        || words.contains("[antigravity-auto-resume:")
        || words
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
        || f.valid_content == Some(false)
    {
        return InvalidText;
    }
    let (Some(longer), Some(true), Some(marker), Some(launch), Some(request_bytes)) = (
        f.longer,
        f.valid_content,
        f.marker,
        f.launch,
        f.request_bytes,
    ) else {
        return Unknown;
    };
    if !is_marker(marker) {
        return InvalidText;
    }
    let marked_limit = if longer {
        ADVANCED_TEXT
    } else {
        crate::relay::MAX_TEXT
    };
    let space = if words.starts_with('-') { " " } else { "" };
    let maximum = marked_limit.saturating_sub(marker.chars().count() + 2 + space.len());
    let maximum = if longer {
        maximum
    } else {
        maximum.min(SHORT_LIMIT)
    };
    let actual = words.chars().count();
    if actual > maximum {
        return TooManyCharacters { actual, maximum };
    }
    let marked = format!("{space}{words}\n\n{marker}");
    let Some(units) = command_units(launch, &marked) else {
        return Unknown;
    };
    if units > COMMAND_LINE {
        return TooManyUnits {
            actual: units,
            maximum: COMMAND_LINE,
        };
    }
    let maximum = if longer {
        ADVANCED_RECORD
    } else {
        crate::relay::MAX_RECORD
    };
    if request_bytes > maximum {
        return RequestTooLarge {
            actual: request_bytes,
            maximum,
        };
    }
    // An estimate smaller than the JSON string itself cannot be an upper bound for the request.
    if !serde_json::to_vec(&marked).is_ok_and(|raw| raw.len() <= request_bytes) {
        return Unknown;
    }
    Accept { marked, units }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    Keep,
    Cancel,
    Unknown,
}

/// A waiting long message is cancelled when the capability is turned off. A claim already made stays claimed.
pub fn waiting(words: Option<&str>, longer: Option<bool>, unsent: Option<bool>) -> Waiting {
    match (words, longer, unsent) {
        (_, _, Some(false)) => Waiting::Keep,
        (Some(words), Some(false), Some(true)) if words.chars().count() > SHORT_LIMIT => {
            Waiting::Cancel
        }
        (Some(_), Some(_), Some(true)) => Waiting::Keep,
        _ => Waiting::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MARKER: &str = "[antigravity-auto-resume:0000000000000000]";
    const CONVERSATION: &str = "00000000-0000-4000-8000-000000000001";
    fn launch(program: &[u16]) -> Launch<'_> {
        Launch {
            program,
            prefix: &[],
            conversation: CONVERSATION,
            model: None,
        }
    }
    fn facts<'a>(words: &'a str, launch: &'a Launch<'a>) -> Facts<'a> {
        Facts {
            words: Some(words),
            longer: Some(true),
            valid_content: Some(true),
            marker: Some(MARKER),
            launch: Some(launch),
            request_bytes: Some(
                serde_json::to_vec(&format!("{words}\n\n{MARKER}"))
                    .unwrap()
                    .len()
                    + 1000,
            ),
        }
    }
    fn units(s: &str) -> usize {
        argument_units(&s.encode_utf16().collect::<Vec<_>>()).unwrap()
    }
    #[test]
    fn measured_ascii_and_short_limit() {
        let program: Vec<_> = "C:\\Users\\Example User\\agentapi.exe"
            .encode_utf16()
            .collect();
        let l = launch(&program);
        let words = "x".repeat(29_956);
        let mut f = facts(&words, &l);
        assert!(matches!(check(&f), Decision::Accept { .. }));
        let over = "x".repeat(29_957);
        f.words = Some(&over);
        assert_eq!(
            check(&f),
            Decision::TooManyCharacters {
                actual: 29_957,
                maximum: 29_956
            }
        );
        f.longer = Some(false);
        let words = "x".repeat(2001);
        f.words = Some(&words);
        assert_eq!(
            check(&f),
            Decision::TooManyCharacters {
                actual: 2001,
                maximum: 2000
            }
        );
    }
    #[test]
    fn escapes_quotes_and_slashes() {
        assert_eq!(units(""), 2);
        assert_eq!(units("a b"), 5);
        assert_eq!(units("a\""), 3);
        assert_eq!(units("\\\""), 4);
        assert_eq!(units("a \\"), 6);
        assert_eq!(units("abc\\"), 4);
    }
    #[test]
    fn utf16_and_command_line_border() {
        let program: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let l = launch(&program);
        let base = command_units(&l, &format!("\n\n{MARKER}")).unwrap();
        let count = (COMMAND_LINE - base) / 2;
        let words = format!(
            "{}{}",
            "😀".repeat(count),
            "x".repeat((COMMAND_LINE - base) % 2)
        );
        assert!(matches!(
            check(&facts(&words, &l)),
            Decision::Accept {
                units: COMMAND_LINE,
                ..
            }
        ));
        let too_long = format!("{words}x");
        assert_eq!(
            check(&facts(&too_long, &l)),
            Decision::TooManyUnits {
                actual: COMMAND_LINE + 1,
                maximum: COMMAND_LINE
            }
        );
        assert_eq!(units("😀"), 2);
    }
    #[test]
    fn program_prefix_model_and_marker_count() {
        let p: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let extra: Vec<_> = "a b".encode_utf16().collect();
        let prefix = [&extra[..]];
        let l = Launch {
            program: &p,
            prefix: &prefix,
            conversation: CONVERSATION,
            model: Some("gemini-example"),
        };
        let marked = format!("word\n\n{MARKER}");
        let expected = p.len()
            + 3
            + 1
            + 5
            + 1
            + 12
            + 1
            + 9
            + 1
            + "--model=gemini-example".len()
            + 1
            + 36
            + 1
            + marked.len();
        assert_eq!(command_units(&l, &marked), Some(expected));
        let accepted = check(&facts("word", &l));
        assert_eq!(
            accepted,
            Decision::Accept {
                marked,
                units: expected
            }
        );
    }
    #[test]
    fn record_bound_and_disabled() {
        let p: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let l = launch(&p);
        let mut f = facts("word", &l);
        f.request_bytes = Some(ADVANCED_RECORD);
        assert!(matches!(check(&f), Decision::Accept { .. }));
        f.request_bytes = Some(ADVANCED_RECORD + 1);
        assert_eq!(
            check(&f),
            Decision::RequestTooLarge {
                actual: ADVANCED_RECORD + 1,
                maximum: ADVANCED_RECORD
            }
        );
        let long = "x".repeat(2001);
        assert_eq!(
            waiting(Some(&long), Some(false), Some(true)),
            Waiting::Cancel
        );
        assert_eq!(
            waiting(Some(&long), Some(false), Some(false)),
            Waiting::Keep
        );
        assert_eq!(waiting(Some(&long), None, Some(true)), Waiting::Unknown);
    }
    #[test]
    fn a_leading_dash_goes_after_one_space() {
        let p: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let l = launch(&p);
        let list = "- Example one\n- Example two";
        let Decision::Accept { marked, .. } = check(&facts(list, &l)) else {
            panic!("refused");
        };
        assert_eq!(Some(marked), crate::models::carried(list, MARKER));
        let longest = format!("-{}", "x".repeat(29_954));
        assert!(matches!(
            check(&facts(&longest, &l)),
            Decision::Accept { .. }
        ));
        assert_eq!(
            check(&facts(&format!("{longest}x"), &l)),
            Decision::TooManyCharacters {
                actual: 29_956,
                maximum: 29_955
            }
        );
    }
    #[test]
    fn refusal_and_unknown() {
        let p: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let l = launch(&p);
        for bad in ["", "   ", "x\0y", MARKER] {
            assert_eq!(check(&facts(bad, &l)), Decision::InvalidText);
        }
        let mut f = facts("word", &l);
        f.marker = None;
        assert_eq!(check(&f), Decision::Unknown);
        f.marker = Some(MARKER);
        f.valid_content = None;
        assert_eq!(check(&f), Decision::Unknown);
        f.valid_content = Some(true);
        f.launch = None;
        assert_eq!(check(&f), Decision::Unknown);
        f.launch = Some(&l);
        f.request_bytes = Some(1);
        assert_eq!(check(&f), Decision::Unknown);
    }
    #[test]
    fn reference_argument_units() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/longtext.json")).unwrap();
        for row in rows.as_array().unwrap() {
            if row["units"].is_null() {
                continue;
            }
            let arg = row["arg"]
                .as_str()
                .unwrap()
                .repeat(row["count"].as_u64().unwrap_or(1) as usize);
            assert_eq!(
                units(&arg),
                row["units"].as_u64().unwrap() as usize,
                "{row}"
            );
        }
    }

    #[test]
    fn reference_prompt_bounds() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/longtext.json")).unwrap();
        let p: Vec<_> = "C:\\Example\\agentapi.exe".encode_utf16().collect();
        let l = launch(&p);
        for row in rows.as_array().unwrap() {
            let Some(expected) = row["expected"].as_str() else {
                continue;
            };
            let Some(arg) = row["arg"].as_str() else {
                let mut f = facts("word", &l);
                f.words = None;
                assert_eq!(check(&f), Decision::Unknown);
                continue;
            };
            let n = row["count"].as_u64().unwrap() as usize;
            let words = arg.repeat(n);
            let result = check(&facts(&words, &l));
            if arg == "x" && n > 29_956 {
                assert!(
                    matches!(result, Decision::TooManyCharacters { .. }),
                    "{row}"
                );
            } else if expected == "accept" {
                assert!(matches!(result, Decision::Accept { .. }), "{row}");
            } else {
                assert_eq!(result, Decision::InvalidText, "{row}");
            }
        }
    }
}
