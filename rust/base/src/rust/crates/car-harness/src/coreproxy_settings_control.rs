//! The control layer of the core proxy's settings area (seat coreproxy-settings): the methods of `control.policy`'s
//! `SettingsMixin` a test calls on a `Control` are car-control's own, over the same `Paths` the Python object holds and a
//! world the Python side builds at the call from the answers its own functions give now (the clock, the version, the
//! policy keys, the language, whether a newer install has replaced the files): the bridge diffs' way (`bridge.rs`
//! `WorldHost`), so a test that stands in for one of them stands in for it here too.
//!
//! * `control.<method>` {args: [fields, cwd, world, project_root, ...the method's own arguments]}: one method, named as
//!   the Python's. The reply is the value, or `{"raised": "ControlError", "message", "code"}`, or `{"raised": class}`.

use std::sync::Arc;

use car_control::{Control, ControlError, Failure};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

use crate::bridge::WorldHost;
use crate::coreproxy_settings::{raise, raise_class, text};
use crate::coreproxy_settings_config::paths_from;

pub(crate) fn of_failure(failure: &Failure) -> Value {
    match failure {
        Failure::Control(ControlError { message, code }) => raise(
            "ControlError",
            message.as_str().unwrap_or_default(),
            vec![("code", Value::from(code.as_str()))],
        ),
        Failure::Other(class) => raise_class(class),
    }
}

pub(crate) fn of_result<T>(found: Result<T, Failure>, value: impl Fn(T) -> Value) -> Value {
    match found {
        Ok(each) => value(each),
        Err(failure) => of_failure(&failure),
    }
}

/// `control.*`: None where the name is not this module's.
pub(crate) fn call(name: &str, args: &[Value], _request: &Map) -> Option<Value> {
    let method = name.strip_prefix("control.")?;
    let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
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
    Some(match method {
        "get_settings" => of_result(control.get_settings(), Value::Object),
        "stored_settings" => of_result(control.stored_settings(), Value::Object),
        "update_settings" => of_result(control.update_settings(&arg(4)), Value::Object),
        "restore_defaults" => of_result(control.restore_defaults(), Value::Object),
        "check_setting" => of_result(control.check_setting(&arg(4), &arg(5)), |value| value),
        "set_conversation_message" => of_result(
            control.set_conversation_message(&arg(4), &arg(5)),
            |value| value,
        ),
        "describe_settings" => Value::Array(control.describe_settings()),
        "home_suggestion" => of_result(control.home_suggestion(), |value| value),
        "dismiss_home_suggestion" => {
            of_result(control.dismiss_home_suggestion(&arg(4)), |value| value)
        }
        _ => return None,
    })
}
