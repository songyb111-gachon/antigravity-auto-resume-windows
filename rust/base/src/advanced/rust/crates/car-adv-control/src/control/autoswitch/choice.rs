//! What the watcher's switch and a person's share (`engine/autoswitch.py`): which saved account is picked, the mark of the
//! one found signed in, and what a person's own switch is journalled as.

use car_machine::json::Value;
use car_machine::pyval;

use crate::codex::authfile::Fault;
use crate::codex::swap;
use crate::profiles::{self, Profiles};

pub const MANUAL_SWITCHED: &str = "manual_switched";
pub const MANUAL_NOT_FINISHED: &str = "manual_not_finished";
pub const MANUAL_NOT_DONE: &str = "manual_not_done";
pub const MANUAL_NOTHING: [&str; 4] = ["not_closed", "held", "locked", "not_usable"];

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(key),
        _ => None,
    }
}

/// `(a0, a1) < (b0, b1)` as Python compares tuples.
fn tuple_less(a: &(Value, Value), b: &(Value, Value)) -> Result<bool, Fault> {
    let raised = |class: &'static str| Fault::new(class, "<");
    if !pyval::eq(&a.0, &b.0) {
        return pyval::less(&a.0, &b.0).map_err(raised);
    }
    pyval::less(&a.1, &b.1).map_err(raised)
}

/// `best(candidates)`: of (profile id, a read's found, when it was last switched to), the one a switch picks - its own
/// account with room, the lowest most-used window, ties to the least recently used - or None.
pub fn best(candidates: &[(Value, Value, Value)]) -> Result<Option<Value>, Fault> {
    let mut picked: Option<((Value, Value), Value)> = None;
    for (profile_id, found, used_at) in candidates {
        if !swap::has_room(found) {
            continue;
        }
        let used = if pyval::truthy(used_at) {
            used_at.clone()
        } else {
            Value::from(0)
        };
        let rank = (
            get(found, "most_used").cloned().unwrap_or(Value::Null),
            used,
        );
        let better = match &picked {
            None => true,
            Some((held, _)) => tuple_less(&rank, held)?,
        };
        if better {
            picked = Some((rank, profile_id.clone()));
        }
    }
    Ok(picked.map(|(_, id)| id))
}

/// `seen(store, profile_id, now)`: the saved account found signed in now marked so. Never fatal.
pub fn seen(store: &Profiles, profile_id: &Value, now: f64) {
    let _ = swap::locked(store, profiles::KEEP_SECONDS, || {
        Ok(store.update(
            profile_id,
            &[("seen_at".to_owned(), Value::from(now.trunc() as i64))],
        )?)
    });
}
