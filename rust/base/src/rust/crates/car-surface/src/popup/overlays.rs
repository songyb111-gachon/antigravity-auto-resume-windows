//! Older rows may still carry a reason that only another product can display.
use car_brand::names;
use car_machine::{
    json::Value,
    pyval::{self, Py},
};

pub fn shown_overlay(key: &str) -> bool {
    match key {
        "engine_unavailable" | "app_server_unmatched" => names::writes_reason(key),
        "compatibility_blocked" | "compatibility_failed_here" => names::has_compatibility_gate(),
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

#[test]
fn card_boundary_saved_reasons_follow_the_product() {
    use crate::all_wait::shown_reason;
    let engine = !names::lacks("engine");
    let writes = |key| {
        engine
            || car_brand::product_text!(reasons, "")
                .split_whitespace()
                .any(|k| k == key)
    };
    for reason in ["engine_unavailable", "app_server_unmatched"] {
        assert_eq!(shown_overlay(reason), writes(reason));
    }
    for cause in ["app_server_unmatched", "app_server_unmatched:named_engine"] {
        assert_eq!(shown_reason(cause), writes("app_server_unmatched"));
    }
    for cause in ["held_elsewhere", "locks_unread", "stale_database"] {
        assert_eq!(shown_reason(cause), engine);
    }
    for reason in ["compatibility_blocked", "compatibility_failed_here"] {
        assert_eq!(
            shown_overlay(reason),
            !names::lacks("compatibility")
                || matches!(car_brand::product_text!(local_card, ""), "yes")
        );
    }
}
