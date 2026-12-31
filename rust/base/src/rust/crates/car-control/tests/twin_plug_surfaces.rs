//! Rust twin of tests/test_plug_points.py SurfaceTests `test_a_bridge_command_of_the_plugs_own_is_answered_by_it_and_
//! by_nothing_else` and `test_the_diagnostics_bundle_redacts_what_a_plug_adds` (docs/rust/LEDGER-DIFFS-REVIEW.md E7, E8),
//! which the core proxy cannot carry: their Control holds a plug that answers in Python. Here car-control's own bridge
//! (`serve`, one request a line) and diagnostics bundle run over a scratch installation (twin_common) with a plug of this
//! file's: a command the bridge has none of its own for is put to the plug as `Surface::Bridge` and answered only with
//! the object it gives; DEFER, a non-object, a failure, NULL and a command that is no text are refused as every unknown
//! command always was; a command of the bridge's own never reaches the plug; and what the plug adds to the bundle is
//! redacted under its one key.

mod twin_common;

use std::sync::{Arc, Mutex};

use car_control::diagnostics::Redactor;
use car_machine::json::{Map, Options, Str, Value};
use car_policy::plug::{Answer, Guarded, Hook, HookFailed, Plug, Surface};

#[derive(Clone)]
enum Says {
    Echo,
    Defer,
    Word,
    Fails,
    Added(Value),
}

struct Asked {
    says: Says,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Plug for Asked {
    fn surface(&self, name: Surface, facts: &Value) -> Hook<Value> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("{name:?} {}", text(facts)));
        match (&self.says, name) {
            (Says::Echo, Surface::Bridge) => Ok(Answer::Is(object(&[("echo", facts.clone())]))),
            (Says::Word, _) => Ok(Answer::Is(Value::from("yes"))),
            (Says::Fails, _) => Err(HookFailed),
            (Says::Added(added), Surface::Diagnostics) => Ok(Answer::Is(added.clone())),
            _ => Ok(Answer::Defer),
        }
    }
}

fn text(value: &Value) -> String {
    car_machine::json::to_string(value, &Options::wire()).unwrap_or_default()
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

fn plugged(name: &str, says: Option<Says>) -> (twin_common::Made, Arc<Mutex<Vec<String>>>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let plug = match says {
        None => Guarded::null(),
        Some(says) => Guarded::new(Box::new(Asked {
            says,
            asked: Arc::clone(&asked),
        })),
    };
    (twin_common::made_with(name, plug), asked)
}

/// The bridge's replies to these request lines (each answer line is `{id, reply}`).
fn serve(made: &twin_common::Made, requests: &[&str]) -> Vec<Value> {
    let mut input = requests.join("\n").into_bytes();
    input.push(b'\n');
    let mut output = Vec::new();
    car_control::bridge::serve(&made.control, &mut input.as_slice(), &mut output);
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| {
            let Ok(Value::Object(answer)) = &car_machine::json::from_str(line) else {
                panic!("an answer object: {line}")
            };
            answer.get("reply").cloned().expect("the reply")
        })
        .collect()
}

fn refusal() -> Value {
    object(&[
        ("ok", Value::Bool(false)),
        ("error", Value::from("unknown command")),
        ("error_code", Value::from("request_failed")),
    ])
}

#[test]
fn a_bridge_command_of_the_plugs_own_is_answered_by_it_and_by_nothing_else() {
    let (made, asked) = plugged("surface-bridge", Some(Says::Echo));
    assert_eq!(
        serve(
            &made,
            &[r#"{"id": 1, "command": "measure", "argument": {"id": "m1"}}"#]
        ),
        vec![object(&[
            ("ok", Value::Bool(true)),
            (
                "result",
                object(&[(
                    "echo",
                    object(&[
                        ("command", Value::from("measure")),
                        ("argument", object(&[("id", Value::from("m1"))])),
                    ])
                )])
            ),
        ])]
    );
    // A command of the bridge's own is never put to the plug.
    asked.lock().unwrap().clear();
    let own = serve(&made, &[r#"{"id": 1, "command": "settings"}"#]);
    let Value::Object(reply) = &own[0] else {
        panic!("a reply")
    };
    assert_eq!(reply.get("ok"), Some(&Value::Bool(true)), "{reply:?}");
    assert_eq!(*asked.lock().unwrap(), Vec::<String>::new());
    drop(made);
    // The standard edition refuses it exactly as it refused every unknown command.
    let (standard, _) = plugged("surface-null", None);
    assert_eq!(
        serve(
            &standard,
            &[
                r#"{"id": 1, "command": "measure", "argument": 5}"#,
                r#"{"id": 2, "command": ["measure"]}"#
            ]
        ),
        vec![refusal(), refusal()]
    );
    drop(standard);
    for (name, says) in [
        ("defer", Says::Defer),
        ("word", Says::Word),
        ("fails", Says::Fails),
    ] {
        let (layer, _) = plugged(&format!("surface-{name}"), Some(says));
        assert_eq!(
            serve(&layer, &[r#"{"id": 1, "command": "measure"}"#]),
            vec![refusal()],
            "{name}"
        );
    }
}

#[test]
fn the_diagnostics_bundle_redacts_what_a_plug_adds() {
    // The one key a plug's addition is put under (diagnostics.py EXTRA, `plug.EXTRA`).
    let extra = car_policy::plug::EXTRA;
    let (standard, _) = plugged("surface-bundle-null", None);
    let redact = Redactor::with_key(&standard.control, b"0123456789abcdef");
    let Value::Object(bundle) = &standard.control.collect_bundle(&redact).expect("a bundle") else {
        panic!("an object")
    };
    assert!(!bundle.contains_key(extra), "NULL adds nothing");
    drop(standard);
    let added = object(&[
        ("where", Value::from(r"C:\Users\ExampleUser\secret.txt")),
        ("who", Value::from("someone@example.com")),
        ("n", Value::from(2i64)),
    ]);
    let (made, _) = plugged("surface-bundle", Some(Says::Added(added)));
    let redact = Redactor::with_key(&made.control, b"0123456789abcdef");
    let Value::Object(bundle) = &made.control.collect_bundle(&redact).expect("a bundle") else {
        panic!("an object")
    };
    assert_eq!(
        bundle.get(extra),
        Some(&object(&[
            ("where", Value::from("<path>")),
            ("who", Value::from("<email>")),
            ("n", Value::from(2i64)),
        ]))
    );
}
