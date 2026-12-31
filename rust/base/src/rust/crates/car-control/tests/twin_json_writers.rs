//! Rust twin of tests/test_json_writers.py BridgeTests `test_the_one_shot_form_refuses_what_it_cannot_write` (seat amend,
//! tests/tag_amendments.json class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01). The tag test hands the one-shot
//! form a reply holding a Python object JSON has no word for; on the Rust core a reply is a car-machine value, and the
//! values JSON has no word for are the non-finite numbers. The behaviour held: the one-shot form (`_emit`) writes one
//! line, the generic refusal with its code, never the reply it could not write, and exits 1.

use car_control::bridge::emit;
use car_machine::json::{Map, Str, Value};

fn reply_with(value: Value) -> Value {
    let mut status = Map::new();
    status.insert(Str::from("rate"), value);
    let mut reply = Map::new();
    reply.insert(Str::from("ok"), Value::Bool(true));
    reply.insert(Str::from("status"), Value::Object(status));
    Value::Object(reply)
}

#[test]
fn the_one_shot_form_refuses_what_it_cannot_write() {
    for value in [
        Value::Float(f64::NAN),
        Value::Float(f64::INFINITY),
        Value::Float(f64::NEG_INFINITY),
    ] {
        let mut out = Vec::new();
        let code = emit(reply_with(value), &mut out);
        assert_eq!(code, 1);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "{\"ok\": false, \"error\": \"the request could not be completed\", \"error_code\": \"request_failed\"}\n"
        );
    }
}

#[test]
fn a_reply_it_can_write_goes_out_as_it_is() {
    let mut out = Vec::new();
    assert_eq!(emit(reply_with(Value::Float(0.5)), &mut out), 0);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "{\"ok\": true, \"status\": {\"rate\": 0.5}}\n"
    );
}
