//! The page's wire format. The optional metadata rows are JSON objects or null
//! (omit the field). @URI@ denotes the registered settings page.
use super::tools::{PANEL_DISPLAY_MODES, PANEL_PREFERRED_MODE, SETTINGS_UI, object};
use super::words;
use car_machine::json::Value;

pub(super) const MIME: &str = car_config::product_text!(panel_mime, "text/html+skybridge");

pub(super) fn reasons() -> Value {
    Value::Array(crate::preview::offered_reasons().map(Value::from).collect())
}

fn meta(row: &str, native: impl FnOnce() -> Value) -> Option<Value> {
    if row.is_empty() {
        return Some(native());
    }
    match car_machine::compat::loads(&row.replace("@URI@", SETTINGS_UI)) {
        Ok(value @ Value::Object(_)) => Some(value),
        _ => None,
    }
}

pub(super) fn tool_meta() -> Option<Value> {
    let text = |s: &str| Value::from(s);
    meta(car_config::product_text!(panel_tool_meta, ""), || {
        object([
            ("openai/outputTemplate", text(SETTINGS_UI)),
            ("openai/toolInvocation/invoking", text(&words::opening())),
            ("openai/toolInvocation/invoked", text(&words::settings())),
            (
                "openai/ui",
                object([(
                    "entrypoints",
                    Value::Array(vec![object([("type", text("thread"))])]),
                )]),
            ),
        ])
    })
}

pub(super) fn result_meta() -> Option<Value> {
    meta(car_config::product_text!(panel_result_meta, ""), || {
        object([("openai/outputTemplate", Value::from(SETTINGS_UI))])
    })
}

pub(super) fn content(page: String) -> Value {
    let mut value = object([
        ("uri", Value::from(SETTINGS_UI)),
        ("mimeType", Value::from(MIME)),
        ("text", Value::from(page)),
    ]);
    let extra = meta(car_config::product_text!(panel_resource_meta, ""), || {
        object([(
            "openai/ui",
            object([
                (
                    "availableDisplayModes",
                    Value::Array(
                        PANEL_DISPLAY_MODES
                            .iter()
                            .map(|m| Value::from(*m))
                            .collect(),
                    ),
                ),
                ("preferredDisplayMode", Value::from(PANEL_PREFERRED_MODE)),
            ]),
        )])
    });
    if let (Value::Object(map), Some(data)) = (&mut value, extra) {
        map.insert("_meta".into(), data);
    }
    value
}
