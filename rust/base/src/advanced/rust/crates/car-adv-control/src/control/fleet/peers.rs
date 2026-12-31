//! What the card and the fleet's pass share (`engine/fleet.py`): the words a folder and a peer stand for, an alias a file
//! may have, and one peer as the window shows it.

use car_machine::json::{Map, Value};

use crate::control::kit::text;
use crate::control::meter::number;

pub const EVERY: f64 = 300.0;
pub const ALIAS_MOST: usize = 32;
pub const STALE: f64 = 7.0 * 24.0 * 3600.0;
pub const QUIET: f64 = 3.0 * EVERY;
pub const CLOCK_SLACK: f64 = 600.0;
pub const NEXT_MOST: f64 = 8.0 * 24.0 * 3600.0;
pub const OK: &str = "ok";
pub const UNSET: &str = "unset";
pub const MISSING: &str = "missing";
pub const HELD: &str = "held";
pub const NOT_OURS: &str = "not_ours";
pub const INSIDE: &str = "inside";
pub const LINK: &str = "link";
pub const INVALID: &str = "invalid";
pub const LATE: &str = "late";
pub const WAITING_WORDS: [&str; 7] = [MISSING, HELD, NOT_OURS, INSIDE, LINK, INVALID, LATE];
pub const FRESH: &str = "fresh";
pub const OLD: &str = "old";
pub const CLOCK: &str = "clock";
pub const QUIET_WORD: &str = "quiet";

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    match value {
        Value::Object(map) => map.get(key).unwrap_or(&car_machine::json::NULL),
        _ => &car_machine::json::NULL,
    }
}

/// `str.casefold()`.
pub fn casefold(text: &str) -> String {
    let points: Vec<u32> = text.chars().map(u32::from).collect();
    car_codex::refold::casefold_points(&points)
        .into_iter()
        .filter_map(char::from_u32)
        .collect()
}

/// `str.isalnum()` of one character: Python's `isalpha` (the reference interpreter's table) or a numeric character.
fn is_alnum(c: char) -> bool {
    let mut buffer = [0u8; 4];
    crate::codex::turns::is_alpha(c.encode_utf8(&mut buffer)) || c.is_numeric()
}

fn reserved(upper: &str) -> bool {
    matches!(upper, "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|stem| {
            upper
                .strip_prefix(stem)
                .is_some_and(|rest| rest.len() == 1 && (b'1'..=b'9').contains(&rest.as_bytes()[0]))
        })
}

/// `alias_valid(value)`: 1 to 32 letters, digits, spaces and hyphens, no space at either end, a name a file may have.
pub fn alias_valid(value: &Value) -> bool {
    let Value::Str(text) = value else {
        return false;
    };
    let Some(text) = text.as_str() else {
        return false;
    };
    let count = text.chars().count();
    (1..=ALIAS_MOST).contains(&count)
        && text == car_machine::pytext::strip(text)
        && text.chars().all(|c| is_alnum(c) || c == ' ' || c == '-')
        && !reserved(&text.to_uppercase())
}

fn as_number(value: &Value) -> f64 {
    number(value).unwrap_or(f64::NAN)
}

/// `shown(found, now)`: one peer as the window shows it.
pub fn shown(found: &Value, now: f64) -> Value {
    let written = as_number(field(found, "written_at"));
    let age = now - written;
    let seen = if age < -CLOCK_SLACK {
        CLOCK
    } else if age > STALE {
        OLD
    } else if age > QUIET {
        QUIET_WORD
    } else {
        FRESH
    };
    let due = field(found, "next_check_at");
    let next = if seen == FRESH && !matches!(due, Value::Null) && {
        let due = as_number(due);
        now <= due && due <= now + NEXT_MOST
    } {
        due.clone()
    } else {
        Value::Null
    };
    let mut row = Map::new();
    for key in ["alias", "watcher", "recovery", "pending"] {
        row.insert(key.into(), field(found, key).clone());
    }
    row.insert("seen".into(), text(seen));
    row.insert(
        "written_at".into(),
        if seen == CLOCK {
            Value::Null
        } else {
            field(found, "written_at").clone()
        },
    );
    row.insert("next_check_at".into(), next);
    Value::Object(row)
}

/// `waiting_word(stamp)`: the word a FLEET_WAITING stamp stands for, or None.
pub fn waiting_word(stamp: &Value) -> Option<&'static str> {
    match stamp {
        Value::Int(number) => number
            .as_i64()
            .filter(|n| (1..=WAITING_WORDS.len() as i64).contains(n))
            .map(|n| WAITING_WORDS[n as usize - 1]),
        _ => None,
    }
}
