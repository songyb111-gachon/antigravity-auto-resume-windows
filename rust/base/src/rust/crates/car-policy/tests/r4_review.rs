//! The review of v0.6.29 step R4: the typed forms on inputs its own tests do not try.

use std::path::Path;

use car_machine::json::{Map, Str, Value};
use car_machine::lax::Lax;
use car_policy::classify::failures::{
    CODES, CodexFailure, FailureCategory, classify, classify_typed,
};
use car_policy::settings::{Coerce, FieldDefault, Settings, os::Os, products::THIS};

struct Plain;
impl Os for Plain {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

fn read(text: &str) -> Value {
    car_machine::compat::loads(text).unwrap_or_else(|_| panic!("{text}"))
}

#[test]
fn the_two_classifiers_agree_on_odd_shapes() {
    let mut infos = vec![Value::Str(
        Str::from_surrogatepass(vec![0xED, 0xA0, 0x80]).unwrap(),
    )];
    let statuses = [
        "429",
        "-429",
        "429.0",
        "\"429\"",
        "true",
        "null",
        "[429]",
        "{\"status\":429}",
        "99999999999999999999999999999999999999999999999",
        "408",
        "499",
        "600",
    ];
    for (code, _) in CODES
        .iter()
        .chain(&[("novel", ""), ("", ""), ("status", ""), ("type", "")])
    {
        infos.push(Value::from(*code));
        for status in statuses {
            for text in [
                format!(r#"{{"type":"{code}","httpStatusCode":{status}}}"#),
                format!(r#"{{"{code}":{{"status_code":{status}}}}}"#),
                format!(r#"{{"cause":{{"type":"{code}","status":{status}}}}}"#),
                format!(r#"{{"type":{status},"kind":"{code}","status":{status}}}"#),
                format!(r#"{{"{code}":{status},"other":{{"httpStatusCode":{status}}}}}"#),
                format!(r#"[{{"type":"{code}"}},{status}]"#),
            ] {
                infos.push(read(&text));
            }
        }
    }
    infos.extend(["null", "false", "0", "1.5", "[]", "{}", "\"\""].map(read));
    let mut messages: Vec<Value> = [
        "",
        "timed out",
        "TİMED OUT",
        "타임아웃 timeout",
        "timeout_",
        "dns\u{a0}error",
    ]
    .map(Value::from)
    .to_vec();
    messages.push(Value::from(format!("{} timeout", "한".repeat(4088))));
    messages.push(Value::from(format!("{} timeout", "한".repeat(4089))));
    messages.extend([Value::Null, Value::from(429), read("[\"timeout\"]")]);
    for info in &infos {
        for message in &messages {
            let typed = classify_typed(&CodexFailure::decode(info, message));
            assert_eq!(
                typed.as_str(),
                classify(info, message),
                "{info:?} {message:?}"
            );
        }
    }
    let at = |count: usize| {
        let text = Value::from(format!("{} timeout", "한".repeat(count)));
        classify_typed(&CodexFailure::decode(&Value::Null, &text))
    };
    assert_eq!(at(4088), FailureCategory::Timeout);
    assert_eq!(at(4089), FailureCategory::Unknown);
    for (code, category) in CODES {
        let info = Value::from(*code);
        assert_eq!(classify(&info, &Value::Null), *category);
    }
}

#[test]
fn every_field_a_file_can_hold_reads_typed_as_its_own_kind() {
    let raws = [
        "null",
        "true",
        "0",
        "1",
        "24",
        "-7",
        "168",
        "169",
        "6.5",
        "1e400",
        "\"x\"",
        "[]",
        "{}",
        "123456789012345678901234567890",
    ]
    .map(read);
    for field in THIS.fields() {
        let name = THIS.name(field);
        for raw in &raws {
            let mut given = Map::new();
            given.insert(Str::from(name), raw.clone());
            let settings = Settings::read(&Plain, &Value::Object(given));
            let held = settings.to_map().get(name).unwrap().clone();
            let typed = match (field.coerce, field.default) {
                (Coerce::Boolean, _) => !settings.get::<bool>(name).is_odd(),
                (Coerce::Int(..), _) => !settings.get::<i64>(name).is_odd(),
                (Coerce::Number(..), _) => !settings.get::<f64>(name).is_odd(),
                (_, FieldDefault::Str(_)) => !settings.get::<Str>(name).is_odd(),
                (_, FieldDefault::EmptyList) => matches!(held, Value::Array(_)),
                (_, _) => match settings.get::<Str>(name) {
                    Lax::Typed(_) | Lax::Odd(Value::Null) => true,
                    Lax::Odd(other) => matches!(other, Value::Object(_)),
                },
            };
            assert!(typed, "{} from {raw:?} is held as {held:?}", name);
        }
    }
}

#[test]
fn only_an_absent_settings_file_can_supply_defaults() {
    use car_policy::settings::{self, SettingsError};
    let invalid = Path::new("settings\0.json");
    assert!(std::fs::metadata(invalid).unwrap_err().kind() != std::io::ErrorKind::NotFound);
    for path in [invalid, Path::new(env!("CARGO_MANIFEST_DIR"))] {
        assert!(
            matches!(
                settings::read(&Plain, path),
                Err(SettingsError::Unreadable {
                    transient: true,
                    ..
                })
            ),
            "{path:?}"
        );
    }
}

#[test]
fn a_duration_is_not_an_http_status() {
    for key in [
        "retryAfterSeconds",
        "retry_after_seconds",
        "retryAfter",
        "retry_after",
    ] {
        for status in [429, 503, 401, 408] {
            let info = read(&format!(r#"{{"{key}":{status}}}"#));
            assert_eq!(classify(&info, &Value::Null), "unknown", "{info:?}");
            assert_eq!(
                classify_typed(&CodexFailure::decode(&info, &Value::Null)),
                FailureCategory::Unknown
            );
        }
    }
    for (text, expected) in [
        (r#"{"status":503}"#, "server_5xx"),
        (
            r#"{"retryAfterSeconds":503,"status":429}"#,
            "rate_limit_transient",
        ),
        (
            r#"{"type":"unauthorized","retryAfterSeconds":503}"#,
            "terminal_auth",
        ),
    ] {
        let info = read(text);
        assert_eq!(classify(&info, &Value::Null), expected);
        assert_eq!(
            classify_typed(&CodexFailure::decode(&info, &Value::Null)).as_str(),
            expected
        );
    }
}
