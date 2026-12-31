//! The core proxy's catalogs family (seat watchproxy, plans/v0627-rust/WATCHPROXY.md group 1): what
//! tests/rustdiff/coreproxy/words.py forwards of `codex_auto_resume.l10n` that is not a pure case of `leaves.batch`.
//!
//! * `l10n.windows_preferred` (no arguments): `l10n._windows_preferred()` - this user's preferred UI languages, most
//!   preferred first, as car-platform asks Windows (`languages::preferred_ui_languages`, GetUserPreferredUILanguages).
//!   It is a read the reference makes in every process that renders a word; nothing is written.
//!
//! The family is one of coreproxy_platform.rs `call` (`family: "words"`), so its answers, its `method` and its mutation
//! switch (CAR_COREPROXY_FAULT=l10n._windows_preferred) are the platform area's.

use car_machine::json::{Map, Str, Value};

fn entry(name: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(Str::from(name), value);
    Value::Object(map)
}

fn one(case: &Value) -> Value {
    let name = match case {
        Value::Array(parts) => match parts.first() {
            Some(Value::Str(found)) => found.as_str().unwrap_or_default(),
            _ => "",
        },
        _ => "",
    };
    match name {
        "l10n.windows_preferred" => entry(
            "ok",
            Value::Array(
                car_platform::languages::preferred_ui_languages()
                    .into_iter()
                    .map(|tag| Value::from(tag.as_str()))
                    .collect(),
            ),
        ),
        other => entry("error", Value::from(format!("NotPorted:{other}").as_str())),
    }
}

/// Each case of `cases` (`[[name, *args], ...]`) answered in order, as the other families' batches answer.
pub fn batch(cases: &Value) -> Value {
    match cases {
        Value::Array(each) => Value::Array(each.iter().map(one).collect()),
        _ => Value::Array(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(name: &str) -> Value {
        Value::Array(vec![Value::Array(vec![Value::from(name)])])
    }

    #[test]
    fn the_languages_are_a_list_of_text() {
        let Value::Array(found) = &batch(&case("l10n.windows_preferred")) else {
            panic!("not a list")
        };
        let Some(Value::Object(answer)) = found.first() else {
            panic!("no answer")
        };
        let Some(Value::Array(tags)) = answer.get("ok") else {
            panic!("not ok: {answer:?}")
        };
        assert!(tags.iter().all(|tag| matches!(tag, Value::Str(_))));
    }

    #[test]
    fn another_case_is_not_ported() {
        let Value::Array(found) = &batch(&case("l10n.nothing")) else {
            panic!("not a list")
        };
        let Some(Value::Object(answer)) = found.first() else {
            panic!("no answer")
        };
        assert!(matches!(answer.get("error"), Some(Value::Str(_))));
    }
}
