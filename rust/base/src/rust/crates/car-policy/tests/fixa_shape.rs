//! F2 (AUDIT-v0628, seat fixa): a one-key object whose key is a tag word and whose value is no text (`{"type": 5}`)
//! names no code of Codex's: no code, and not a tagged form, so `unknown_code` would not report `type`.

use car_machine::json::{Value, from_str};
use car_policy::classify::failures::{shape, unknown_code};

fn json(text: &str) -> Value {
    from_str(text).expect("json")
}

fn field(value: &Value, name: &str) -> Value {
    match value {
        Value::Object(map) => map.get(name).cloned().unwrap_or(Value::Null),
        other => panic!("not an object: {other:?}"),
    }
}

#[test]
fn a_tag_word_with_no_text_names_no_code() {
    for info in [
        "{\"type\": 5}",
        "{\"kind\": null}",
        "{\"code\": 503}",
        "{\"tag\": {\"httpStatusCode\": 503}}",
    ] {
        let facts = shape(&json(info), &Value::Null);
        assert_eq!(field(&facts, "code"), Value::Null, "{info}");
        assert_ne!(field(&facts, "form"), Value::from("tagged"), "{info}");
        let mut entry = car_machine::json::Map::new();
        entry.insert("category".into(), Value::from("unknown"));
        entry.insert("shape".into(), facts);
        assert_eq!(
            unknown_code(&Value::Object(entry)).unwrap(),
            Value::Null,
            "{info}"
        );
    }
}

#[test]
fn a_tag_whose_value_is_text_is_still_a_code() {
    for (info, code) in [
        ("{\"type\": \"newThing\"}", "newThing"),
        ("{\"type\": \"type\"}", "type"),
        ("{\"newThing\": 503}", "newThing"),
        ("\"newThing\"", "newThing"),
    ] {
        let facts = shape(&json(info), &Value::Null);
        assert_eq!(field(&facts, "code"), Value::from(code), "{info}");
        assert_eq!(field(&facts, "form"), Value::from("tagged"), "{info}");
    }
}
