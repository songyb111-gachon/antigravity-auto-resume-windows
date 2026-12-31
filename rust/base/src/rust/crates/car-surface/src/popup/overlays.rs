//! Older rows may still carry a reason that only another product can display.
use car_brand::names::lacks;
use car_machine::{
    json::Value,
    pyval::{self, Py},
};

pub fn shown_overlay(key: &str) -> bool {
    match key {
        "engine_unavailable" | "app_server_unmatched" => !lacks("engine"),
        "compatibility_blocked" | "compatibility_failed_here" => !lacks("compatibility"),
        _ => true,
    }
}

pub(super) fn overlays_of(row: &Value) -> Py<Value> {
    let found = pyval::get(row, "overlays")?;
    if !pyval::truthy(found) {
        return Ok(Value::Array(Vec::new()));
    }
    let mut overlays = found.clone();
    if let Value::Array(items) = &mut overlays {
        items.retain(|item| pyval::text(item).is_none_or(shown_overlay));
    }
    Ok(overlays)
}
