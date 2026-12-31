//! advportfix (seat portfixa): the Rust side of `tests/rustdiff/diffs_portfixa.py` - the port differences REVIEW-adv and
//! the audit left open in car-adv, each a scenario the v0.6.26 tag runs the same way. Dev only, never shipped.
//!
//! One request on stdin: `{"cases": [[op, arg, ...], ...]}`; one answer on stdout: `{"results": [{"ok": v} | {"error":
//! "Class"}]}`, written by car-machine's writer. Every home a case names is a scratch folder of the caller's; nothing here
//! reads a real home, the registry or the network, and no window is shown.

mod gil;
mod runs;
mod state;

use std::io::{Read, Write};

use car_adv_machine::jsonx::object;
use car_machine::json::{Options, Value, from_str, to_string};

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn dispatch(op: &str, args: &[Value]) -> Result<Value, String> {
    match op {
        "gil" => Ok(gil::run(std::path::Path::new(&text(args.first())))),
        "gh" => Ok(runs::gh(args.first().unwrap_or(&Value::Null))),
        "finish" => Ok(runs::finish(args.first().unwrap_or(&Value::Null))),
        "beside" => Ok(runs::beside(args.first().unwrap_or(&Value::Null))),
        "ensure" => Ok(state::ensure(
            std::path::Path::new(&text(args.first())),
            args.get(1).unwrap_or(&Value::Null),
        )),
        "lan" => Ok(state::lan()),
        "idna" => Ok(state::idna(args.first().unwrap_or(&Value::Null))),
        "lan_named" => Ok(state::lan_named(
            args.first().unwrap_or(&Value::Null),
            args.get(1).unwrap_or(&Value::Null),
        )),
        _ => Err("UnknownOp".into()),
    }
}

fn main() {
    let mut raw = String::new();
    std::io::stdin().read_to_string(&mut raw).expect("stdin");
    let Ok(Value::Object(request)) = &from_str(&raw) else {
        eprintln!("the request is not a JSON object");
        std::process::exit(2);
    };
    let Some(Value::Array(cases)) = request.get("cases") else {
        eprintln!("no cases");
        std::process::exit(2);
    };
    let mut results = Vec::with_capacity(cases.len());
    for case in cases {
        let Value::Array(parts) = case else {
            results.push(object([("error", "BadCase".into())]));
            continue;
        };
        let (Some(Value::Str(op)), args) = (parts.first(), &parts[parts.len().min(1)..]) else {
            results.push(object([("error", "BadCase".into())]));
            continue;
        };
        let op = op.as_str().unwrap_or("");
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dispatch(op, args)));
        results.push(match done {
            Ok(Ok(value)) => object([("ok", value)]),
            Ok(Err(class)) => object([("error", Value::from(class.as_str()))]),
            Err(_) => object([("error", "Panic".into())]),
        });
    }
    let answer = object([("results", Value::Array(results))]);
    let text = to_string(&answer, &Options::new()).expect("the answer is JSON");
    let mut out = std::io::stdout().lock();
    out.write_all(text.as_bytes()).expect("stdout");
}
