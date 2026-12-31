//! `domain/public.py`'s `self_check`: the self-check a reader may show, from what the watcher's file held. It reads
//! `failures.TAG_SHAPE`, so it is car-policy's (cut C1); car-machine keeps the writer (`self_check_note`).

use car_machine::json::{Map, Value};
use car_machine::pytext;
use car_machine::pyval::{self, Py};
use car_machine::vocab_gen::domain_public::SELF_CHECK_FORMAT;

use super::failures::tag_shape;
use super::value::{get, in_tuple, object, text};

const VERSION_MAX: usize = 32;

/// `_VERSION.fullmatch(text)`: a letter or digit, then letters, digits, dots and hyphens, at most 32 in all.
fn version_shape(candidate: &str) -> bool {
    let mut chars = candidate.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && candidate.chars().count() <= VERSION_MAX
        && chars.all(|each| each.is_ascii_alphanumeric() || each == '.' || each == '-')
}

/// v0.6.27 beta.2 (NU5): `unknown_label` of a note - `{kind, word, count, engine, pointer}` of the newest label of
/// Codex's this version does not know - as a reader may show it, or null: a kind of `thread_source` or `originator`, a
/// plain word (what `domain/skips.py` `kind` prints: one to 32 letters, digits, `_`, `.`, `-`), a count of 1 to 999 999,
/// the Codex version it was seen on (a version word, or null) and whether the edition has a way to take such a
/// conversation up (a boolean, false where it says nothing else). Anything else is null.
pub fn unknown_label_view(note: &Map) -> Value {
    let Some(Value::Object(found)) = note.get("unknown_label") else {
        return Value::Null;
    };
    let kind = match get(found, "kind") {
        Value::Str(text) => text
            .as_str()
            .filter(|kind| matches!(*kind, "thread_source" | "originator")),
        _ => None,
    };
    let word = match get(found, "word") {
        Value::Str(text) => text.as_str().filter(|word| {
            (1..=32).contains(&word.chars().count())
                && word
                    .chars()
                    .all(|each| each.is_ascii_alphanumeric() || matches!(each, '_' | '.' | '-'))
        }),
        _ => None,
    };
    let count = match get(found, "count") {
        Value::Int(count) => count
            .as_i64()
            .filter(|count| 0 < *count && *count < 1_000_000),
        _ => None,
    };
    let (Some(kind), Some(word), Some(count)) = (kind, word, count) else {
        return Value::Null;
    };
    let engine = match get(found, "engine") {
        Value::Str(text) if text.as_str().is_some_and(version_shape) => {
            get(found, "engine").clone()
        }
        _ => Value::Null,
    };
    let pointer = matches!(get(found, "pointer"), Value::Bool(true));
    object([
        ("kind", Value::from(kind)),
        ("word", Value::from(word)),
        ("count", Value::from(count)),
        ("engine", engine),
        ("pointer", Value::Bool(pointer)),
    ])
}

/// `self_check(value, started_at)`: `{blocked, unknown_error, layout_untested, updated_from}` of the watcher that runs
/// now, or None.
pub fn self_check(value: &Value, started_at: &Value) -> Py<Value> {
    let Value::Object(map) = value else {
        return Ok(Value::Null);
    };
    if !pyval::is(get(map, "format"), SELF_CHECK_FORMAT)
        || !matches!(started_at, Value::Int(_) | Value::Float(_))
    {
        return Ok(Value::Null);
    }
    let theirs = get(map, "started_at");
    if !matches!(theirs, Value::Bool(_) | Value::Int(_) | Value::Float(_)) {
        return Ok(Value::Null);
    }
    let mine = Value::Float(pytext::to_float(started_at)?);
    if !pyval::eq(theirs, &mine) {
        return Ok(Value::Null);
    }
    let blocked = get(map, "blocked");
    let word = if in_tuple(blocked, car_machine::domain::profiles::THIS.words) {
        blocked.clone()
    } else {
        Value::Null
    };
    let unknown = match get(map, "unknown_error") {
        Value::Object(found) => match (get(found, "code"), get(found, "count")) {
            (Value::Str(code), Value::Int(count))
                if code.as_str().is_some_and(tag_shape)
                    && count
                        .as_i64()
                        .is_some_and(|count| 0 < count && count < 1_000_000) =>
            {
                object([
                    ("code", Value::Str(code.clone())),
                    ("count", Value::Int(count.clone())),
                ])
            }
            _ => Value::Null,
        },
        _ => Value::Null,
    };
    let version = |found: &Value| match text(found) {
        Some(said) if version_shape(said) => found.clone(),
        _ => Value::Null,
    };
    let layout = version(get(map, "layout_untested"));
    let updated = version(get(map, "updated_from"));
    let label = unknown_label_view(map);
    let wait = crate::classify::selfcheck::all_wait_view(map);
    if [&word, &unknown, &layout, &updated, &label, &wait]
        .iter()
        .all(|each| matches!(each, Value::Null))
    {
        return Ok(Value::Null);
    }
    let mut shown = object([
        ("blocked", word),
        ("unknown_error", unknown),
        ("layout_untested", layout),
        ("updated_from", updated),
    ]);
    // v0.6.27 beta.2 (NU5): a fifth cell only where the note has the label; with none, the reader answers v0.6.26's.
    if let (Value::Object(cells), false) = (&mut shown, matches!(label, Value::Null)) {
        cells.insert("unknown_label".into(), label);
    }
    if let Value::Object(cells) = &mut shown
        && wait != Value::Null
    {
        cells.insert("all_wait".into(), wait);
    }
    Ok(shown)
}

/// Only reasons with a public explanation can reach a surface.
pub fn wait_key(cause: &str) -> Option<String> {
    match cause {
        "conversation_unreadable" => Some("pending.unavailable".into()),
        "engine_missing" | "history_unreadable" | "locks_unread" | "stale_database"
        | "held_elsewhere" | "usage_protocol" => Some(format!("selfcheck.{cause}")),
        "engine_incompatible"
        | "engine_unknown"
        | "projection_table_missing"
        | "home_lock_unavailable"
        | "other_recovery_in_flight"
        | "projection_stale"
        | "app_server_unmatched"
        | "app_server_unmatched:named_engine"
        | "notLoaded"
        | "loaded_state_unknown"
        | "held_by_other_session"
        | "version_newer_than_engine"
        | "usage_unknown"
        | "usage_probe_broken_answer"
        | "usage_probe_broken_request"
        | "usage_probe_broken_start"
        | "user_input_queued"
        | "offline"
        | "usage_unavailable"
        | "daily_submission_cap"
        | "thread_submission_cooldown" => Some(format!("why.{cause}")),
        _ => None,
    }
}

/// Private counters and notice history stay in the watcher's note.
pub fn all_wait_view(note: &Map) -> Value {
    let Value::Object(wait) = get(note, "all_wait") else {
        return Value::Null;
    };
    if get(wait, "ready") != &Value::Bool(true)
        || text(get(wait, "cause")).and_then(wait_key).is_none()
        || !matches!(get(wait,"count"),Value::Int(n) if n.as_i64().is_some_and(|n| (0..1_000_000).contains(&n)))
        || !matches!(get(wait,"since"),Value::Int(n) if n.as_i64().is_some_and(|n| (0..=253_402_300_799).contains(&n)))
    {
        return Value::Null;
    }
    object(["cause", "count", "since"].map(|key| (key, get(wait, key).clone())))
}
