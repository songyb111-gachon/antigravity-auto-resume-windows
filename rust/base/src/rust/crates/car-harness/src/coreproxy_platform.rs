//! The core proxy's platform, surface and watcher area (seat coreproxy-platform, TESTS-RUST-DESIGN 8 row 3d): a module
//! function the Python reference has (tests/rustdiff/coreproxy/platform.py) answered by its Rust crate, as one case of
//! the batch the diff families already prove - `policy.batch` (car-policy: the power action's decision), `leaves.batch`
//! (car-policy's keep-awake and after-sleep reads, through classify.rs) and `surface.batch` (car-surface).
//!
//! * `coreproxy.platform.call` {method, family, case, args}: `[case, *args]` run as the family's batch runs it; the
//!   answer is that case's entry, `{"ok": value}` or `{"error": class, ...}` (the Python side raises it as the
//!   reference's class). `method` is the Python name ("poweraction.decide"), what reach counts and the fault names.
//!
//! Every case answered here is a pure function of its arguments: none reaches the registry, a process list, a power
//! call, a toast or a pipe of this PC (and car-harness runs under every CAR_NO_REAL_* guard all the same). The one read
//! of this PC is family `words` (coreproxy_words.rs, seat watchproxy): this user's preferred UI languages, which the
//! reference reads in every process that renders a word.
//!
//! The mutation switch (TESTS-RUST-DESIGN 6): `CAR_COREPROXY_FAULT` naming a forwarded method changes its answer
//! (`coreproxy_store::fault`: a value into another of its kind, an error into no error). Read here only: this crate
//! is the dev-only harness, never shipped.

use car_machine::json::{Map, Str, Value};

/// The mutation switch's variable (the store area's own).
pub const FAULT: &str = crate::coreproxy_store::FAULT;

fn text(value: Option<&Value>) -> &str {
    match value {
        Some(Value::Str(found)) => found.as_str().unwrap_or_default(),
        _ => "",
    }
}

fn entry(name: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(Str::from(name), value);
    Value::Object(map)
}

/// One case of `family`'s batch: its entry, or the refusal of a family this area does not serve.
fn call(request: &Map) -> Value {
    let case = text(request.get("case"));
    let mut parts = vec![Value::from(case)];
    if let Some(Value::Array(args)) = request.get("args") {
        parts.extend(args.iter().cloned());
    }
    let cases = Value::Array(vec![Value::Array(parts)]);
    let answers = match text(request.get("family")) {
        "policy" => crate::policy::batch(&cases),
        "leaves" => crate::leaves::batch(&cases),
        "surface" => crate::surface::batch(&cases),
        "words" => crate::coreproxy_words::batch(&cases),
        other => return entry("error", Value::from(format!("NotPorted:{other}").as_str())),
    };
    match answers.into_array() {
        Ok(mut found) if found.len() == 1 => found.pop().unwrap_or(Value::Null),
        _ => entry("error", Value::from("NotPorted:batch")),
    }
}

/// A case's entry changed, as the mutation switch asks: an error becomes `{"ok": null}`, a value another of its kind.
pub fn fault(found: Value) -> Value {
    match &found {
        Value::Object(map) if map.contains_key("ok") => {
            let value = map.get("ok").cloned().unwrap_or(Value::Null);
            entry("ok", crate::coreproxy_store::fault(value))
        }
        Value::Object(map) if map.contains_key("error") => {
            let named = text(map.get("error"));
            if named.starts_with("NotPorted") {
                found
            } else {
                entry("ok", Value::Null)
            }
        }
        _ => found,
    }
}

fn faulted(name: &str) -> bool {
    std::env::var(FAULT).is_ok_and(|named| named == name)
}

/// `coreproxy.platform.<op>`.
pub fn answer(op: &str, request: &Map) -> Value {
    match op {
        "call" => {
            let found = call(request);
            if faulted(text(request.get("method"))) {
                fault(found)
            } else {
                found
            }
        }
        _ => crate::rejected("this call is not ported", crate::NOT_PORTED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(family: &str, case: &str, args: Vec<Value>) -> Map {
        let mut map = Map::new();
        map.insert(Str::from("method"), Value::from("test.case"));
        map.insert(Str::from("family"), Value::from(family));
        map.insert(Str::from("case"), Value::from(case));
        map.insert(Str::from("args"), Value::Array(args));
        map
    }

    #[test]
    fn a_case_is_answered_by_its_family() {
        let found = answer(
            "call",
            &request(
                "policy",
                "power.met",
                vec![
                    Value::from("any_end"),
                    Value::Array(vec![Value::from("other")]),
                ],
            ),
        );
        assert_eq!(found, entry("ok", Value::Bool(true)));
        let found = answer(
            "call",
            &request(
                "leaves",
                "power.wants_awake",
                vec![Value::from("always"), Value::from(1_i64), Value::Null],
            ),
        );
        assert_eq!(found, entry("ok", Value::Bool(true)));
    }

    #[test]
    fn an_unknown_family_or_case_is_not_ported() {
        let found = answer("call", &request("nowhere", "x", Vec::new()));
        assert_eq!(found, entry("error", Value::from("NotPorted:nowhere")));
        let found = answer("call", &request("policy", "power.nothing", Vec::new()));
        assert!(
            text(match &found {
                Value::Object(map) => map.get("error"),
                _ => None,
            })
            .starts_with("NotPorted")
        );
    }

    #[test]
    fn a_fault_changes_a_value_and_lifts_an_error() {
        assert_eq!(
            fault(entry("ok", Value::Bool(true))),
            entry("ok", Value::Bool(false))
        );
        assert_eq!(
            fault(entry("error", Value::from("KeyError"))),
            entry("ok", Value::Null)
        );
        let missing = entry("error", Value::from("NotPorted:x"));
        assert_eq!(fault(missing.clone()), missing);
    }
}
