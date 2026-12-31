//! `p5d` `autocheck.*`: car-adv's `autocheck` grade and record for a test's own tables and folders (advproxy
//! `proxy5d_autocheck.py`). Nothing here starts a child: `probe_engine`, `run_once` and `tend` are not served.

use std::path::{Path, PathBuf};

use car_adv_codex::autocheck;
use car_adv_codex::autocheck::{Results, WriteError};
use car_adv_machine::vocabulary::{AutoResult, Measurement, Verdict, parse};
use car_adv_policy::measured::Table;
use car_machine::json::Value;

use super::{arg, number, object, ok, whole};
use crate::Fault;
use crate::wire::{text, word};

fn rows(value: &Value) -> Vec<Vec<Value>> {
    match value {
        Value::Array(items) => items
            .iter()
            .filter_map(|each| match each {
                Value::Array(parts) => Some(parts.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn table_in(value: &Value) -> Table {
    let mut table = Table::new();
    for parts in rows(value) {
        if let (Some(measurement), Some(verdict), Some(engine)) = (
            word(&arg(&parts, 0)).and_then(parse::<Measurement>),
            word(&arg(&parts, 1)).and_then(parse::<Verdict>),
            word(&arg(&parts, 2)),
        ) {
            table.insert(measurement, (verdict, engine.to_owned()));
        }
    }
    table
}

fn results_in(value: &Value) -> Results {
    let mut results = Results::new();
    for parts in rows(value) {
        if let (Some(measurement), Some(found)) = (
            word(&arg(&parts, 0)).and_then(parse::<Measurement>),
            word(&arg(&parts, 1)).and_then(parse::<AutoResult>),
        ) {
            results.insert(measurement, found);
        }
    }
    results
}

fn folder(value: &Value) -> Result<PathBuf, Fault> {
    word(value)
        .map(PathBuf::from)
        .ok_or_else(|| Fault::class("TypeError"))
}

fn py<T>(found: Result<T, &'static str>, each: impl FnOnce(T) -> Value) -> Value {
    match found {
        Ok(value) => ok(each(value)),
        Err(class) => object([("raised", text(class))]),
    }
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    Ok(match method {
        "settled" => {
            let measurement = word(&arg(args, 0))
                .and_then(parse::<Measurement>)
                .ok_or_else(|| Fault::class("ValueError"))?;
            ok(text(
                autocheck::settled(
                    measurement,
                    word(&arg(args, 1)),
                    &table_in(&arg(args, 2)),
                    &results_in(&arg(args, 3)),
                )
                .word(),
            ))
        }
        "grade" => {
            let measurements: Vec<Measurement> = crate::list(&arg(args, 0))
                .iter()
                .filter_map(|each| word(each).and_then(parse::<Measurement>))
                .collect();
            let (grade, earlier) = autocheck::grade(
                &measurements,
                word(&arg(args, 1)),
                &table_in(&arg(args, 2)),
                &results_in(&arg(args, 3)),
            );
            ok(Value::Array(vec![
                text(grade.as_str()),
                earlier.map_or(Value::Null, |each| text(&each)),
            ]))
        }
        "attempt" => {
            let tries = whole(&arg(args, 1)).ok_or_else(|| Fault::class("TypeError"))?;
            let now = number(&arg(args, 2)).ok_or_else(|| Fault::class("TypeError"))?;
            let mut made = autocheck::attempt(&arg(args, 0), tries, now);
            // `"tried_at": now` - the very value handed in (an int stays one)
            if let Value::Object(map) = &mut made {
                map.insert("tried_at".into(), arg(args, 2));
            }
            ok(made)
        }
        "due" => {
            let record = arg(args, 0);
            let key = arg(args, 1);
            let now = number(&arg(args, 2)).ok_or_else(|| Fault::class("TypeError"))?;
            py(
                autocheck::due(
                    (!matches!(record, Value::Null)).then_some(&record),
                    (!matches!(key, Value::Null)).then_some(&key),
                    now,
                ),
                Value::Bool,
            )
        }
        "path" => ok(text(
            &autocheck::record_path(&folder(&arg(args, 0))?).to_string_lossy(),
        )),
        "read_record" => py(
            autocheck::read_record(Path::new(&folder(&arg(args, 0))?)),
            |found| found.unwrap_or(Value::Null),
        ),
        "results_for" => py(
            autocheck::results_for(&folder(&arg(args, 0))?, word(&arg(args, 1))),
            |found| {
                Value::Array(
                    found
                        .iter()
                        .map(|(measurement, word)| {
                            Value::Array(vec![text(measurement.as_str()), text(word.as_str())])
                        })
                        .collect(),
                )
            },
        ),
        "diagnostics" => py(autocheck::diagnostics(&folder(&arg(args, 0))?), |found| {
            found.unwrap_or(Value::Null)
        }),
        "write" => {
            let paths = crate::paths_of(line)?;
            ok(match autocheck::write(&paths, &arg(args, 0)) {
                Ok(()) => Value::Null,
                Err(WriteError::Os) => text("os"),
                Err(WriteError::Config(message)) => text(&message),
            })
        }
        other => return Err(Fault::new("AttributeError", other)),
    })
}
