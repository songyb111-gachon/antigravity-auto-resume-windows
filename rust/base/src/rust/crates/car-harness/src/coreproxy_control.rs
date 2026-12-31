//! The core proxy's control area (seat watchproxy, TESTS-RUST-DESIGN 8 row 3d's watcher part): the methods of the
//! Python `Control`'s mixins other than settings - what a person asks for (`ActionsMixin`), the lists (`RecordsMixin`),
//! the seen failure (`SeenMixin`), the power action's file (`PowerActionMixin`), the continuation's preview
//! (`PreviewMixin`) and the log search (`ToolsMixin.search_logs`) - answered by car-control's own `Control`, built per
//! call over the `Paths` the Python object holds and a world of the test's own answers (the settings area's way,
//! coreproxy_settings_control.rs; the bridge diffs' `WorldHost`).
//!
//! * `coreproxy.control.call` {name: "control.<method>", args: [fields, cwd, world, project_root, ...the method's own
//!   arguments]}: one method, named as the Python's, its arguments in the Python signature's order. The reply is the
//!   value, `{"raised": "ControlError", "message", "code"}`, or `{"raised": class}`. A labels' source (`list_pending`,
//!   `history`) is the session of a `LocalSource` the codex area opened in this process (coreproxy_codex.rs
//!   `with_source`), or null.
//!
//! The mutation switch (TESTS-RUST-DESIGN 6): `CAR_COREPROXY_FAULT=control.<method>` changes that method's answer
//! (coreproxy_settings.rs `fault`: a value into another of its kind, a raise into None). This crate is the dev-only
//! harness, never shipped.

use std::sync::Arc;

use car_control::Control;
use car_control::error::{interruption_id, refuse, thread_id};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

use crate::bridge::WorldHost;
use crate::coreproxy_settings::{fault, faulted, raise_class, text};
use crate::coreproxy_settings_config::paths_from;
use crate::coreproxy_settings_control::{of_failure, of_result};

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Float(found) => Some(*found),
        Value::Int(found) => found
            .as_i64()
            .map(|each| each as f64)
            .or_else(|| found.to_string().parse().ok()),
        _ => None,
    }
}

fn texts(items: Vec<Value>) -> Value {
    Value::Array(items)
}

/// `body` with the labels' source a Python call named: `null` for none, else the session of a `LocalSource` this
/// process opened through the codex area (control.py sends a proxied source's `_coreproxy_session` only). A session not
/// open here is the codex area's refusal, never a source of this area's own making.
fn with_labels(
    session: &Value,
    body: impl FnOnce(Option<&dyn car_control::parts::Names>) -> Value,
) -> Value {
    match session {
        Value::Null => body(None),
        Value::Int(found) => {
            crate::coreproxy_codex::with_source(found.as_i64().unwrap_or(-1), |source| match source
            {
                Some(opened) => body(Some(opened)),
                None => {
                    crate::rejected("no LocalSource is open for this session", crate::NOT_PORTED)
                }
            })
        }
        _ => crate::rejected("a source is a session or null", crate::NOT_PORTED),
    }
}

/// A flag the reference checks with `isinstance(value, bool)` before it opens anything: the value, or its refusal.
fn flag(value: &Value, name: &str) -> Result<bool, Value> {
    match value {
        Value::Bool(on) => Ok(*on),
        _ => Err(of_failure(
            &refuse::<()>(format!("{name} must be true or false"), "invalid_enabled").unwrap_err(),
        )),
    }
}

/// The method `name` of `control` with the Python's arguments `args` (after the four the area adds); None where the name
/// is not this area's.
fn method(control: &Control, name: &str, args: &[Value]) -> Option<Value> {
    let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
    let word = |index: usize| text(args.get(index)).to_owned();
    let same = |value: Value| value;
    Some(match name {
        // ActionsMixin: what a person asks for
        "set_enabled" => match flag(&arg(0), "enabled") {
            Ok(on) => of_result(control.set_enabled(on), same),
            Err(refused) => refused,
        },
        "set_thread_enabled" => match thread_id(&arg(0)) {
            Err(failure) => of_failure(&failure),
            Ok(_) => match flag(&arg(1), "enabled") {
                Ok(on) => of_result(control.set_thread_enabled(&arg(0), on, &word(2)), same),
                Err(refused) => refused,
            },
        },
        "cancel_interruption" => of_result(control.cancel_interruption(&arg(0), &word(1)), same),
        "cancel_thread" => of_result(control.cancel_thread(&arg(0), &word(1)), same),
        "reset_recovery_budget" => {
            of_result(control.reset_recovery_budget(&arg(0), &word(1)), same)
        }
        "request_retry_now" => of_result(control.request_retry_now(&arg(0), &word(1)), same),
        "set_interruption_recovery" => {
            match interruption_id(&arg(0)).and_then(|_| thread_id(&arg(1))) {
                Err(failure) => of_failure(&failure),
                Ok(_) => match flag(&arg(2), "enabled") {
                    Ok(on) => of_result(
                        control.set_interruption_recovery(&arg(0), &arg(1), on, &word(3)),
                        same,
                    ),
                    Err(refused) => refused,
                },
            }
        }
        "postpone" => of_result(
            control.postpone(&arg(0), &arg(1), &arg(2), &arg(3), &arg(4), &word(5)),
            same,
        ),
        "unpostpone" => of_result(control.unpostpone(&arg(0), &arg(1), &word(2)), same),
        "release_hold" => of_result(control.release_hold(&arg(0), &arg(1), &word(2)), same),
        "once_words" => of_result(control.once_words(&arg(0)), same),
        "set_once_words" => of_result(control.set_once_words(&arg(0), &arg(1), &arg(2)), same),
        "set_thread_tier" => of_result(
            control.set_thread_tier(&arg(0), &arg(1), &arg(2), &word(3)),
            same,
        ),
        "cancel_all_pending" => of_result(control.cancel_all_pending(&word(0)), same),
        "clear_history" => of_result(control.clear_history(&word(0)), same),
        // RecordsMixin: the lists (a source of the test's own is refused on the Python side)
        // (`include_terminal` is read for its truth on the Python side, as the reference reads it)
        "list_pending" => with_labels(&arg(1), |source| {
            of_result(
                control.list_pending(matches!(arg(0), Value::Bool(true)), source),
                texts,
            )
        }),
        "history" => with_labels(&arg(0), |source| of_result(control.history(source), texts)),
        "timeline" => of_result(control.timeline(&arg(0)), same),
        "statistics" => of_result(control.statistics(Some(&arg(0))), same),
        // SeenMixin: when a person last saw a failure
        "failure_seen_at" => of_result(control.failure_seen_at(), |found| {
            found.map_or(Value::Null, Value::Float)
        }),
        "failure_unseen" | "unconfirmed_unseen" => {
            let marks = arg(0).into_object().ok();
            let found = if name == "failure_unseen" {
                control.failure_unseen(marks.as_ref())
            } else {
                control.unconfirmed_unseen(marks.as_ref())
            };
            of_result(found, Value::Bool)
        }
        "acknowledge_failure" => of_result(
            control.acknowledge_failure(number(&arg(0)), matches!(arg(1), Value::Bool(true))),
            same,
        ),
        // PowerActionMixin: the file the watcher decides from, and its writers
        "read_power_action" => {
            let read = match number(&arg(0)) {
                Some(now) => control.read_power_action_at(now),
                None => control.read_power_action(),
            };
            of_result(read, |(why, document)| {
                Value::Array(vec![Value::from(why), document])
            })
        }
        "power_view" => of_result(control.power_view(), |found| found.unwrap_or(Value::Null)),
        "disarm_power_action" => of_result(control.disarm_power_action(&word(0)), same),
        "stop_power_countdown" => {
            of_result(control.stop_power_countdown(&arg(0), &word(1)), Value::from)
        }
        "power_batch_end" => {
            Value::Bool(control.power_batch_end(&arg(0), &arg(1), number(&arg(2))))
        }
        "power_batch_finish" => control
            .power_batch_finish(&arg(0), number(&arg(1)))
            .map_or(Value::Null, Value::from),
        "power_refused" => Value::Bool(control.power_refused(number(&arg(0)))),
        "power_show" => Value::Bool(control.power_show(&arg(0), &arg(1), number(&arg(2)))),
        // PreviewMixin: the words a continuation would carry (`now` is the world's clock, set by the Python side)
        "preview_continuation" => of_result(
            control.preview_continuation(&arg(0), &arg(1), &arg(2), &arg(3)),
            same,
        ),
        // ToolsMixin: the log's lines
        "search_logs" => of_result(control.search_logs(&arg(0), &arg(1)), same),
        _ => return None,
    })
}

/// `control.<method>`: None where the name is not this area's.
pub(crate) fn call(name: &str, args: &[Value]) -> Option<Value> {
    let method_name = name.strip_prefix("control.")?;
    let fields = match args.first() {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    let world = match args.get(2) {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    };
    let paths = match paths_from(&fields, text(args.get(1))) {
        Ok(paths) => paths,
        Err(class) => return Some(raise_class(class)),
    };
    let root = text(args.get(3)).to_owned();
    let host = Arc::new(WorldHost::from_world(&world, &root));
    let control = Control::new(paths, host, Arc::new(Guarded::null()));
    method(&control, method_name, args.get(4..).unwrap_or_default())
}

/// `coreproxy.control.<op>`.
pub fn answer(op: &str, request: &Map) -> Value {
    match op {
        "call" => {
            let name = text(request.get("name")).to_owned();
            let args = match request.get("args") {
                Some(Value::Array(items)) => items.clone(),
                _ => Vec::new(),
            };
            match call(&name, &args) {
                Some(found) if faulted(&name) => fault(found),
                Some(found) => found,
                None => crate::rejected("this call is not ported", crate::NOT_PORTED),
            }
        }
        _ => crate::rejected("this call is not ported", crate::NOT_PORTED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::json::Str;

    fn request(name: &str, args: Vec<Value>) -> Map {
        let mut map = Map::new();
        map.insert(Str::from("name"), Value::from(name));
        map.insert(Str::from("args"), Value::Array(args));
        map
    }

    #[test]
    fn a_flag_that_is_not_a_bool_is_refused_as_the_reference_refuses_it() {
        let found = flag(&Value::from(1_i64), "enabled").unwrap_err();
        let Value::Object(map) = &found else {
            panic!("a raise");
        };
        assert_eq!(text(map.get("raised")), "ControlError");
        assert_eq!(text(map.get("message")), "enabled must be true or false");
        assert_eq!(text(map.get("code")), "invalid_enabled");
    }

    #[test]
    fn a_name_of_another_area_is_not_ported() {
        assert!(call("settings.read", &[]).is_none());
        let found = answer("call", &request("control.no_such_method", Vec::new()));
        assert!(matches!(found, Value::Object(_)));
        assert!(matches!(answer("other", &Map::new()), Value::Object(_)));
    }
}
