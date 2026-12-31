use super::super::value::{Row, truthy};
pub use super::codex::{CODEX_WINDOW, CORROBORATED, CORROBORATION_SECONDS, PRIMARY_HINT};
use super::*;

/// `reset_verified(row, now)` of a stored record (the store's call): a usage limit whose recorded reset is behind `now`.
pub fn reset_verified(row: &Row, now: f64) -> bool {
    let reset = get(row, "reset_at");
    pyval::is(get(row, "category"), USAGE_LIMIT)
        && matches!(reset, Value::Int(_) | Value::Float(_))
        && pyval::less_or_equal(reset, &Value::Float(now)).unwrap_or(false)
}

/// `reset_verified(row, now)` of any value: `reset <= now` as Python compares it (a TypeError for a `now` no number).
pub fn reset_verified_value(row: &Value, now: &Value) -> Py<bool> {
    let Value::Object(map) = row else {
        return Ok(false);
    };
    if !pyval::is(get(map, "category"), USAGE_LIMIT) {
        return Ok(false);
    }
    let reset = get(map, "reset_at");
    if !matches!(reset, Value::Int(_) | Value::Float(_)) {
        return Ok(false);
    }
    pyval::less_or_equal(reset, now)
}

/// `reset_carried(relaxed, channel)`: a verified reset's ("reset") only where the plug's own channel carries it.
pub fn reset_carried(relaxed: &Value, channel: &Value) -> Value {
    if pyval::is(relaxed, "reset") && !truthy(channel) {
        Value::Null
    } else {
        relaxed.clone()
    }
}

// ------------------------------------------------------------------------------------------------------------------
// v0.6.27 beta (seat nu-a; NO-UPKEEP-PLAN NU6, DECISIONS.md "The no-upkeep plan's questions" Q6): an error tag Codex
// gives that this version does not know counts as a usage limit when the usage at the failure's time shows a window
// spent - a second structured source, never a message. Everything else of "unknown is never retried" stands: an
// unknown tag with no such evidence is unknown, as in v0.6.26, and every tag CODES names is classified exactly as
// before. The recovery is the usage limit's: it waits for the reset, and reads usage again before it sends.
// ------------------------------------------------------------------------------------------------------------------

/// `corroborable(entry)`: the unknown error tag of a failure `latest_failures` brought with its `shape` (Codex's tag
/// outside CODES, `unknown_code`), the one kind of failure usage may corroborate - or None.
pub fn corroborable(entry: &Value) -> Option<Str> {
    match unknown_code(entry).ok()?.into_text() {
        Ok(code) => {
            // A new name for a limit or quota may be corroborated. A person's
            // decision or a policy refusal never is, even at 100% usage.
            let lowered = text::lower(&code);
            (!DECISION_FRAGMENTS
                .iter()
                .any(|part| !codex::LIMIT_WORDS.contains(part) && text::contains(&lowered, part)))
            .then_some(code)
        }
        _ => None,
    }
}

/// `snapshot_spent(hint)`: whether the rollout's rate-limit snapshot before the failure (the reset hint
/// `payload::choose_reset` makes of it) shows a window spent: one at 100 % or more whose reset is not before the
/// failure. The 90 % hint and an unknown hint are no window spent. Seat nufix (REVIEW-nu NUR-N4): only a window of the
/// codex bucket (`codex:primary`, `codex:secondary`) - never another model's.
pub fn snapshot_spent(hint: &Map) -> bool {
    let limit = get(hint, "limit_type");
    matches!(get(hint, "reset_at"), Value::Int(_) | Value::Float(_))
        && matches!(limit, Value::Str(word)
            if word.as_str().is_some_and(|word| word.starts_with(CODEX_WINDOW)))
        && !pyval::is(limit, UNKNOWN)
        && !pyval::is(limit, PRIMARY_HINT)
}

/// `snapshot_high(hint)`: whether the snapshot shows the codex window high enough (90 % or more, its reset not before
/// the failure) to ask the live usage whether it is spent.
pub fn snapshot_high(hint: &Map) -> bool {
    pyval::is(get(hint, "limit_type"), PRIMARY_HINT)
}

/// `reading_spent(reading, completed_at)`: whether a live usage reading (`usage::parse_usage`'s, its `windows`) shows
/// a window spent - 100 % or more - whose reset is unknown or not before the failure; with the reset then: the latest
/// of theirs where every one is known, else None (the conservative poll). The outer None: no window spent. Seat nufix
/// (REVIEW-nu NUR-N4): only a window of the codex bucket (`"bucket": "codex"`) counts - never another model's.
pub fn reading_spent(reading: &Value, completed_at: f64) -> Option<Value> {
    codex::QUOTA.reading_spent(reading, completed_at)
}

pub struct Quota {
    pub bucket: &'static str,
    pub spent: i64,
}

impl Quota {
    pub fn reading_spent(&self, reading: &Value, completed_at: f64) -> Option<Value> {
        let Value::Object(reading) = reading else {
            return None;
        };
        let Value::Array(windows) = get(reading, "windows") else {
            return None;
        };
        let mut latest: Option<Value> = None;
        let mut any = false;
        let mut all_known = true;
        for window in windows {
            let Value::Object(window) = window else {
                continue;
            };
            if !pyval::is(get(window, "bucket"), self.bucket) {
                continue;
            }
            let used = get(window, "used_percent");
            let spent = matches!(used, Value::Int(_) | Value::Float(_))
                && pyval::is_finite(used).unwrap_or(false)
                && !pyval::less(used, &Value::from(self.spent)).unwrap_or(true);
            if !spent {
                continue;
            }
            let reset = get(window, "reset_at");
            match reset {
                Value::Null => {
                    any = true;
                    all_known = false;
                }
                Value::Int(_) | Value::Float(_)
                    if super::super::value::arithmetic(reset)
                        .is_some_and(|at| at >= completed_at) =>
                {
                    any = true;
                    if latest
                        .as_ref()
                        .is_none_or(|old| pyval::less(old, reset).unwrap_or(false))
                    {
                        latest = Some(reset.clone());
                    }
                }
                _ => {}
            }
        }
        if !any {
            return None;
        }
        Some(if all_known {
            latest.unwrap_or(Value::Null)
        } else {
            Value::Null
        })
    }
}

/// The store's bound on a record's `limit_type` (car-store `validate.rs`: 160 code points, none below 32 nor 127).
pub const LIMIT_TYPE_POINTS: usize = 160;

/// `corroborated_hint(reset_at, limit_type)`: the reset hint a corroborated failure is registered with - its reset
/// (None: the conservative poll), `limit_type` marked CORROBORATED, and uncertain always (the live usage is read
/// again before anything is sent). Seat nufix (REVIEW-nu NUR-3): the marked limit type always fits the store's field -
/// a control character becomes "?", and it is cut to LIMIT_TYPE_POINTS whole characters - so a long reading (many
/// windows' minutes joined) never makes a record the store refuses.
pub fn corroborated_hint(reset_at: &Value, limit_type: &str) -> Map {
    let mut hint = Map::new();
    let reset = match reset_at {
        Value::Int(_) | Value::Float(_) => reset_at.clone(),
        _ => Value::Null,
    };
    hint.insert(Str::lit("reset_at"), reset);
    let marked: String = format!("{CORROBORATED}{limit_type}")
        .chars()
        .map(|each| {
            if (each as u32) < 32 || each as u32 == 127 {
                '?'
            } else {
                each
            }
        })
        .take(LIMIT_TYPE_POINTS)
        .collect();
    hint.insert(Str::lit("limit_type"), Value::from(marked.as_str()));
    hint.insert(Str::lit("uncertain"), Value::Bool(true));
    hint
}

/// `is_corroborated(row)`: a usage-limit record registered by corroboration (its `limit_type` CORROBORATED).
pub fn is_corroborated(row: &Map) -> bool {
    pyval::is(get(row, "category"), USAGE_LIMIT)
        && matches!(get(row, "limit_type"), Value::Str(limit)
            if limit.as_str().is_some_and(|word| word.starts_with(CORROBORATED)))
}
