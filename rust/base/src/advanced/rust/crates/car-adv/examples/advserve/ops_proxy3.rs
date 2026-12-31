//! advserve's own pure ops of seat proxy3 (step 5): module functions of the advanced package a test calls by name,
//! answered by car-adv's (advproxy `pure3.py` forwards them). Each takes the reference's arguments as JSON and gives
//! its answer back as JSON; a raise is the class the reference raises.

use car_machine::json::Value;

use crate::Fault;

fn first(args: &[Value]) -> Value {
    args.first().cloned().unwrap_or(Value::Null)
}

pub fn run(op: &str, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_codex::codex::credits;
    match op {
        "credits.parse" => credits::parse(&first(args)).map_err(Fault::class),
        "credits.details_listed" => Ok(Value::Bool(credits::details_listed(&first(args)))),
        "credits.outcome" => Ok(Value::Str(credits::outcome(&first(args)).as_str().into())),
        // `windows or ()`: no windows is none full
        "credits.full" => match &first(args) {
            Value::Null => Ok(Value::Array(Vec::new())),
            Value::Array(windows) if windows.is_empty() => Ok(Value::Array(Vec::new())),
            Value::Array(windows) => credits::full(windows)
                .map(Value::Array)
                .map_err(Fault::class),
            _ => Err(Fault::class("TypeError")),
        },
        _ => Err(Fault::class("UnknownOp")),
    }
}
