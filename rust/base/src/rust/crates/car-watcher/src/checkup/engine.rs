//! What the check says of the app's engine, from the compatibility data's view.

use car_machine::json::{Map, NULL, Value};
use car_machine::pyval;

use super::obj;
pub(super) use car_control::parts::NOT_OFFERED;

/// `{"version", "tier", "engine_found"}` of the registry's view (`_compatibility(control)`); the defaults for a view
/// that is not a dict, or whose engine is neither a dict nor empty (the reference's `AttributeError`, caught).
pub(super) fn codex_of(compat: &Value) -> Value {
    let fallback = || {
        Value::Object(obj(vec![
            ("version", Value::Null),
            ("tier", Value::Null),
            ("engine_found", Value::Bool(false)),
        ]))
    };
    let Value::Object(compat) = compat else {
        return fallback();
    };
    if pyval::is(compat.get("status").unwrap_or(&NULL), NOT_OFFERED) {
        return Value::Object(obj(vec![
            ("version", Value::Null),
            ("tier", Value::from(NOT_OFFERED)),
            ("engine_found", Value::Null),
        ]));
    }
    let engine = compat.get("engine").cloned().unwrap_or(Value::Null);
    let engine = if pyval::truthy(&engine) {
        let Ok(engine) = engine.into_object() else {
            return fallback();
        };
        engine
    } else {
        Map::new()
    };
    let found = pyval::truthy(engine.get("found").unwrap_or(&NULL));
    Value::Object(obj(vec![
        (
            "version",
            engine.get("version").cloned().unwrap_or(Value::Null),
        ),
        (
            "tier",
            compat.get("overall").cloned().unwrap_or(Value::Null),
        ),
        ("engine_found", Value::Bool(found)),
    ]))
}

#[test]
fn a_product_without_this_data_is_not_said_to_be_missing() {
    let view =
        car_machine::json::from_str(r#"{"status":"not_offered","overall":"unknown"}"#).unwrap();
    let mut result = obj(vec![("codex", codex_of(&view))]);
    let lines = |result: &Map| super::lines(&Value::Object(result.clone()), 0.0, "en");
    let without = lines(&result);
    result.insert("codex".into(), codex_of(&Value::Null));
    let missing = lines(&result);
    assert_eq!(
        missing.len(),
        without.len() + 1,
        "only the engine's line is left out"
    );
    assert!(missing.iter().any(|line| line.contains("not found")));
    assert!(!without.iter().any(|line| line.contains("not found")));
}

pub(super) fn line(result: &Value, locale: &str) -> Option<String> {
    use super::{get, t, truthy};
    let codex = get(result, "codex");
    if car_config::names::lacks("engine")
        || car_config::names::lacks("compatibility")
        || pyval::is(get(codex, "tier"), NOT_OFFERED)
    {
        return None;
    }
    let or_unknown = |value: &Value| {
        if truthy(value) {
            car_machine::pytext::py_str(value)
        } else {
            t("check.unknown", locale, &[])
        }
    };
    Some(t(
        "check.codex",
        locale,
        &[
            ("version", or_unknown(get(codex, "version"))),
            ("tier", or_unknown(get(codex, "tier"))),
            (
                "found",
                if truthy(get(codex, "engine_found")) {
                    t("check.found", locale, &[])
                } else {
                    t("check.not_found", locale, &[])
                },
            ),
        ],
    ))
}
