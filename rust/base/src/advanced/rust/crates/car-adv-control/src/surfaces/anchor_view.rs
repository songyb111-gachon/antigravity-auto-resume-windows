//! What the surfaces show of window_anchor.

use car_machine::json::Value;

use crate::control::kit::small as int_value;
use crate::vocabulary::OptionKey;

pub const CAPABILITY: &str = "window_anchor";

/// `view(runtime)`: `{"window_anchor": {"started_at", "fixed_at", "retry_until", "stopped_at"}}` while it stands on.
pub fn view(armed: bool, stamped: &dyn Fn(OptionKey) -> Option<Value>, now: f64) -> Value {
    let mut found = car_machine::json::Map::new();
    if !armed {
        return Value::Object(found);
    }
    // `except Exception: return {}` - a panic too (D15).
    let Ok((Some(started), Some(fixed), Some(retry), Some(stopped))) =
        car_machine::caught::catch(|| {
            (
                stamped(OptionKey::AnchorStartedAt),
                stamped(OptionKey::AnchorFixedAt),
                stamped(OptionKey::AnchorRetryUntil),
                stamped(OptionKey::AnchorStoppedAt),
            )
        })
    else {
        return Value::Object(found);
    };
    let ahead = |value: &Value| match int_value(value) {
        Some(at) if (at as f64) > now => value.clone(),
        _ => Value::Null,
    };
    let whole = |value: &Value| {
        if int_value(value).is_some() {
            value.clone()
        } else {
            Value::Null
        }
    };
    let mut inner = car_machine::json::Map::new();
    inner.insert("started_at".into(), whole(&started));
    inner.insert("fixed_at".into(), ahead(&fixed));
    inner.insert("retry_until".into(), ahead(&retry));
    inner.insert("stopped_at".into(), whole(&stopped));
    found.insert(CAPABILITY.into(), Value::Object(inner));
    Value::Object(found)
}
