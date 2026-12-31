//! advserve's part of seat page (the C# Advanced page's tests on Rust): the two control functions those tests patch,
//! as car-adv's ops (advproxy `page_seams.py` forwards them), and the asker car-adv's `asked` seam calls while a surface
//! call runs - each call of a patched function asked of the test as `{"ask": "world", "seam": "patched"}`.
//!
//! The asker answers "not patched" (None) for anything the test did not replace, and for a test process whose
//! page_seams.py is not loaded (the world has no such seam: the module was never imported, so never patched); car-adv
//! then calls its own, as it does in the product, where no asker is ever installed.

use std::rc::Rc;

use car_machine::json::{Map, Str, Value};

use crate::Fault;
use crate::wire;

fn text(value: &str) -> Value {
    Value::Str(value.into())
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn word(value: &Value) -> Option<&str> {
    match value {
        Value::Str(found) => found.as_str(),
        _ => None,
    }
}

fn field<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(name),
        _ => None,
    }
}

pub fn run(op: &str, args: &[Value]) -> Result<Value, Fault> {
    match op {
        // `engine.steer.latest_status(home, thread)` as control.steer holds it (page_seams.py never hands this PC's
        // own Codex home)
        "page.latest_status" => {
            let home = word(&arg(args, 0)).unwrap_or_default().to_owned();
            Ok(
                car_adv_control::control::steer::latest_status(&home, &arg(args, 1))
                    .map_or(Value::Null, |status| text(&status)),
            )
        }
        // `sendnow.wake(paths)`: the named event of the home's state folder, signalled
        "page.wake" => {
            let mut line = Map::new();
            line.insert(Str::new("home"), arg(args, 0));
            let paths = crate::paths_of(&Value::Object(line))?;
            car_adv_control::control::sendnow::wake(&paths)
                .map(Value::Bool)
                .map_err(|()| Fault::class("OSError"))
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}

/// `body` with car-adv's `asked` seam answered by the test of `session`, the one before it put back after.
pub fn asking<T>(session: i64, body: impl FnOnce() -> T) -> T {
    let asker: car_adv_control::asked::Asker = Rc::new(move |name: &str, args: &[Value]| {
        let found = wire::ask(
            "world",
            vec![
                ("session", Value::from(session)),
                ("capability", text("page")),
                ("seam", text("patched")),
                (
                    "args",
                    Value::Array(vec![text(name), Value::Array(args.to_vec())]),
                ),
            ],
        )
        .ok()?;
        if field(&found, "patched") != Some(&Value::Bool(true)) {
            return None;
        }
        Some(match field(&found, "raised").and_then(word) {
            Some(class) => Err(class.to_owned()),
            None => Ok(field(&found, "value").cloned().unwrap_or(Value::Null)),
        })
    });
    let before = car_adv_control::asked::install(Some(asker));
    let done = body();
    car_adv_control::asked::install(before);
    done
}
