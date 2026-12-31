//! v0.6.27-beta.8 (Discussion #76, seat logs76): window_anchor's last start in the status - when it started, how its
//! request ended and the tokens Codex reported for that turn - beside the tag's view ([`anchor_view`]), under a key
//! of its own so the view stays the tag's, key for key.

use super::*;

/// v0.6.27-beta.8 (Discussion #76, seat logs76): the status key of window_anchor's last start, read while it stands on.
pub const ANCHOR_LAST: &str = "window_anchor_last";
/// How a start's request ended, in window_anchor's own journal codes (the registry's `codes`): the window started and
/// its reset fixed, the request done but no window shown, the request's exit code not 0, or the request ended at its
/// timeout. The first of them journalled at or after the start is that start's.
pub const ANCHOR_ENDS: [&str; 4] = ["fixed", "unfixed", "failed", "timed_out"];

/// `{"at", "result", "input_tokens", "output_tokens"}` of window_anchor's last start, from its `anchor_started_at` stamp,
/// the ends journalled since (`(code, at)`) and its two token stamps; None before any start. `result` is null until the
/// start's request ended (or where its journal line is gone); the tokens only beside a result, and only where Codex
/// reported them (the stamps hold a count of 1 or more, `_settle`) - so a count is never one of an earlier request's.
pub fn anchor_last_of(
    started: &Value,
    ends: &[(&'static str, f64)],
    input: &Value,
    output: &Value,
) -> Option<Value> {
    let at = match started {
        Value::Int(number) => number.as_i64().filter(|at| *at >= 1)?,
        _ => return None,
    };
    let ended = ends
        .iter()
        .filter(|(_, when)| *when >= at as f64)
        .min_by(|one, other| one.1.partial_cmp(&other.1).unwrap_or(Ordering::Equal));
    let count = |value: &Value| match value {
        Value::Int(number) if number.as_i64().is_some_and(|count| count >= 1) => value.clone(),
        _ => Value::Null,
    };
    let (result, input, output) = match ended {
        Some((code, _)) => (text(code), count(input), count(output)),
        None => (Value::Null, Value::Null, Value::Null),
    };
    Some(object(vec![
        ("at", int(at)),
        ("result", result),
        ("input_tokens", input),
        ("output_tokens", output),
    ]))
}

/// [`anchor_last_of`] over the runtime's stamps and journal. A stamp that cannot be read is no start; a journal that
/// cannot be read is no end.
fn anchor_last(runtime: &dyn Live) -> Option<Value> {
    use crate::vocabulary::OptionKey;
    let capability = text(anchor_view::CAPABILITY);
    let stamped = |key: OptionKey| {
        runtime
            .state()
            .stamped(&capability, &text(key.as_str()))
            .unwrap_or(Value::Null)
    };
    let started = stamped(OptionKey::AnchorStartedAt);
    let since = match &started {
        Value::Int(number) => Value::Float(number.as_i64()? as f64),
        _ => return None,
    };
    let mut ends = Vec::new();
    for code in ANCHOR_ENDS {
        for at in runtime
            .state()
            .journal_times(&capability, &text(code), &since)
            .unwrap_or_default()
        {
            if let Some(at) = pyval::Num::of(&at) {
                ends.push((code, at.as_f64()));
            }
        }
    }
    anchor_last_of(
        &started,
        &ends,
        &stamped(OptionKey::AnchorInputTokens),
        &stamped(OptionKey::AnchorOutputTokens),
    )
}

/// The anchor's part of `status`: the tag's view, then its last start ([`ANCHOR_LAST`]) while it stands on.
pub(super) fn anchor_shown(
    runtime: &dyn Live,
    anchored: bool,
    stamped: &dyn Fn(crate::vocabulary::OptionKey) -> Option<Value>,
    now: f64,
) -> Map {
    let mut shown = Map::new();
    if let Ok(found) = anchor_view::view(anchored, stamped, now).into_object() {
        shown.extend(found);
    }
    if anchored && let Some(last) = anchor_last(runtime) {
        shown.insert(Str::new(ANCHOR_LAST), last);
    }
    shown
}
