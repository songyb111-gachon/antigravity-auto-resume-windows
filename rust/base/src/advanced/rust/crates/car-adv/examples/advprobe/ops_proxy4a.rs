//! `proxy4a.*` (seat proxy4a2): the pure functions the advanced proxy forwards for the engine families, one case each -
//! engine/chat's `handed`, `watched` and `paused_by_stop`, engine/resetmessage's `handed`, engine/analytics' `pace`,
//! engine/wrapwords' `check_custom` and engine/usage's `acting` - against the tag's (tests/rustdiff/diffs_proxy4a_pure.py).

use car_adv::engine::{chat, resetmessage, wrapwords};
use car_machine::json::Value;

use crate::util::{Failure, arg};

fn raised(class: &'static str) -> Failure {
    Failure::new(class)
}

fn list_of(value: &Value) -> Result<Vec<Value>, Failure> {
    match value {
        Value::Array(items) => Ok(items.clone()),
        _ => Err(Failure::new("TypeError")),
    }
}

fn float_of(value: &Value) -> Result<f64, Failure> {
    match value {
        Value::Int(whole) => whole
            .as_i64()
            .map(|each| each as f64)
            .ok_or_else(|| Failure::new("OverflowError")),
        Value::Float(each) => Ok(*each),
        _ => Err(Failure::new("TypeError")),
    }
}

pub fn run(op: &str, args: &[Value]) -> Result<Value, Failure> {
    match op {
        "proxy4a.chat.paused_by_stop" => {
            chat::paused_by_stop(arg(args, 0)?, &list_of(arg(args, 1)?)?)
                .map(Value::Bool)
                .map_err(raised)
        }
        "proxy4a.chat.handed" => chat::handed(arg(args, 0)?)
            .map(|found| found.unwrap_or(Value::Null))
            .map_err(raised),
        "proxy4a.chat.watched" => chat::watched(
            arg(args, 0)?,
            float_of(arg(args, 1)?)?,
            &list_of(arg(args, 2)?)?,
        )
        .map(|found| found.unwrap_or(Value::Null))
        .map_err(raised),
        // `rule["record_id"]` of what is no dict: TypeError
        "proxy4a.resetmessage.handed" => match arg(args, 0)? {
            Value::Object(rule) => resetmessage::handed(rule)
                .map(|found| found.unwrap_or(Value::Null))
                .map_err(raised),
            _ => Err(Failure::new("TypeError")),
        },
        "proxy4a.analytics.pace" => car_adv_control::control::analytics::rules::pace(
            &list_of(arg(args, 0)?)?,
            arg(args, 1)?,
            float_of(arg(args, 2)?)?,
        )
        .map_err(raised),
        "proxy4a.wrapwords.check_custom" => match wrapwords::check_custom(arg(args, 0)?) {
            Ok(found) => Ok(Value::Str(found.as_str().into())),
            Err(error) => Ok(car_adv_machine::jsonx::object([(
                "wording_error",
                Value::Str(error.code().into()),
            )])),
        },
        "proxy4a.usage.acting" => match arg(args, 0)? {
            Value::Object(options) => {
                let mut found = car_adv_control::control::meter::acting(options);
                found.sort_unstable();
                Ok(Value::Array(
                    found
                        .into_iter()
                        .map(|minutes| Value::Int(minutes.into()))
                        .collect(),
                ))
            }
            _ => Err(Failure::new("AttributeError")),
        },
        _ => Err(Failure::new("UnknownOp")),
    }
}
