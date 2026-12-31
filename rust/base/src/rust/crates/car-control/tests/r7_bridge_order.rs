//! Ordering and presence at the public line boundary.
mod twin_common;

use car_control::bridge::{MAX_LINE, serve};
use car_machine::json::{self, Map, Value};
use car_policy::plug::{Answer, Guarded, Hook, Plug, Surface};
use std::sync::{Arc, Mutex};

fn object(value: &Value) -> &Map {
    let Value::Object(map) = value else {
        panic!("{value:?}")
    };
    map
}

fn line(made: &twin_common::Made, request: &str) -> Value {
    let mut output = Vec::new();
    assert_eq!(
        serve(&made.control, &mut request.as_bytes(), &mut output),
        0
    );
    json::from_slice(&output).unwrap()
}

#[test]
fn the_first_bad_field_decides_the_refusal() {
    let made = twin_common::made("r7-order");
    let too_long = "한".repeat(MAX_LINE + 1);
    let fits = "한".repeat(MAX_LINE);
    for (request, id, error) in [
        (too_long.as_str(), Value::Null, "request too large"),
        (fits.as_str(), Value::Null, "request must be JSON"),
        ("[", Value::Null, "request must be JSON"),
        ("[false]", Value::Null, "request must be a JSON object"),
        (
            r#"{"id":true,"command":"other","argument":1}"#,
            Value::Bool(true),
            "id must be an integer",
        ),
        (
            r#"{"id":17,"command":"other","argument":1}"#,
            Value::from(17),
            "unknown command",
        ),
        (
            r#"{"id":17,"command":"enabled","argument":"["}"#,
            Value::from(17),
            "argument must be JSON",
        ),
        (
            r#"{"id":17,"command":"enabled","argument":1}"#,
            Value::from(17),
            "argument must be a JSON object",
        ),
        (
            r#"{"id":17,"command":"enabled"}"#,
            Value::from(17),
            "enabled must be true or false",
        ),
    ] {
        let result = line(&made, request);
        let answer = object(&result);
        assert_eq!(answer.get("id"), Some(&id));
        assert_eq!(
            object(answer.get("reply").unwrap()).get("error"),
            Some(&Value::from(error))
        );
    }
}

struct Questions(Arc<Mutex<Vec<Value>>>);
impl Plug for Questions {
    fn surface(&self, name: Surface, facts: &Value) -> Hook<Value> {
        assert_eq!(name, Surface::Bridge);
        self.0.lock().unwrap().push(facts.clone());
        Ok(Answer::Defer)
    }
}

#[test]
fn only_unknown_text_with_an_object_argument_reaches_the_plug() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let made = twin_common::made_with(
        "r7-unknown",
        Guarded::new(Box::new(Questions(asked.clone()))),
    );
    for request in [
        r#"{"command":42}"#,
        r#"{"command":["x"]}"#,
        r#"{"command":"x","argument":2}"#,
        r#"{"command":"x","argument":[]}"#,
        r#"{"command":"\ud800","argument":{"a":null}}"#,
        r#"{"command":"y","argument":"{\"n\":3}"}"#,
    ] {
        let result = line(&made, request);
        assert_eq!(
            object(object(&result).get("reply").unwrap()).get("error"),
            Some(&Value::from("unknown command"))
        );
    }
    assert_eq!(
        *asked.lock().unwrap(),
        vec![
            car_machine::compat::loads(r#"{"command":"\ud800","argument":{"a":null}}"#).unwrap(),
            car_machine::compat::loads(r#"{"command":"y","argument":{"n":3}}"#).unwrap(),
        ]
    );
}

#[test]
fn an_argument_can_be_missing_empty_or_encoded() {
    let made = twin_common::made("r7-args");
    for (suffix, error) in [
        ("", None),
        (r#","argument":null"#, None),
        (r#","argument":"""#, None),
        (r#","argument":{}"#, None),
        (r#","argument":"{}""#, None),
        (
            r#","argument":{"x":null}"#,
            Some("power-disarm takes no argument"),
        ),
        (
            r#","argument":"{\"x\":null}""#,
            Some("power-disarm takes no argument"),
        ),
        (r#","argument":"!" "#, Some("argument must be JSON")),
        (
            r#","argument":"null""#,
            Some("argument must be a JSON object"),
        ),
        (r#","argument":[]"#, Some("argument must be a JSON object")),
    ] {
        let result = line(&made, &format!(r#"{{"command":"power-disarm"{suffix}}}"#));
        let reply = object(object(&result).get("reply").unwrap());
        assert_eq!(
            reply.get("error"),
            error.map(Value::from).as_ref(),
            "{result:?}"
        );
        assert_eq!(reply.get("ok"), Some(&Value::Bool(error.is_none())));
    }
}

#[test]
fn absent_and_explicit_null_go_to_their_own_operations() {
    let made = twin_common::made("r7-presence");
    let log = std::path::Path::new(&made.control.paths.log_file);
    std::fs::create_dir_all(log.parent().unwrap()).unwrap();
    std::fs::write(log, "[2026-09-27 12:34:56] example\n".repeat(501)).unwrap();
    let thread = r#""thread_id":"11111111-1111-7111-8111-111111111111""#;
    let id =
        r#""interruption_id":"7777777777777777777777777777777777777777777777777777777777777777""#;
    for (command, base, key, absent, null) in [
        (
            "conversation-message",
            thread,
            "text",
            Some("request_failed"),
            None,
        ),
        ("thread-tier", thread, "tier", Some("invalid_tier"), None),
        ("once-words", id, "text", None, Some("invalid_thread_id")),
        (
            "project-rule",
            "",
            "always",
            Some("invalid_enabled"),
            Some("invalid_enabled"),
        ),
        ("power-disarm", "", "x", None, Some("request_failed")),
        ("logs", "", "limit", None, None),
    ] {
        for (present, expected) in [(false, absent), (true, null)] {
            let mut fields = base.to_owned();
            if present {
                if !fields.is_empty() {
                    fields.push(',');
                }
                fields.push_str(&format!(r#""{key}":null"#));
            }
            let result = line(
                &made,
                &format!(r#"{{"command":"{command}","argument":{{{fields}}}}}"#),
            );
            let reply = object(object(&result).get("reply").unwrap());
            assert_eq!(
                reply.get("error_code"),
                expected.map(Value::from).as_ref(),
                "{command} {fields} {result:?}"
            );
            if command == "logs" {
                let result = object(reply.get("result").unwrap());
                assert_eq!(result.get("total"), Some(&Value::from(501)));
                assert!(
                    matches!(result.get("lines"),Some(Value::Array(lines)) if lines.len()==500)
                );
            }
            assert_eq!(reply.get("ok"), Some(&Value::Bool(expected.is_none())));
        }
    }
}
