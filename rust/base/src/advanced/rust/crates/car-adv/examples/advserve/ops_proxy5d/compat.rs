//! `p5d` `compat.*`: car-adv's `compatdata` for a test's own documents and state folder (advproxy
//! `proxy5d_compat.py`). Every path is the test's; nothing here reaches the network (the module never does).

use std::path::PathBuf;

use car_adv_codex::compatdata;
use car_adv_codex::compatdata::{Document, Product};
use car_adv_machine::vocabulary::{Measurement, Verdict, parse};
use car_adv_policy::measured::Table;
use car_machine::json::{Str, Value};

use super::{arg, number, object, ok, whole};
use crate::Fault;
use crate::wire::{field, text, word};

/// The product a call is judged for: `[major, minor, patch]` as handed in, or `{"version": text}` - the test lane's
/// `codex_auto_resume.__version__`, which the reference's `this_product()` reads; none where it cannot be read.
fn product(value: &Value) -> Option<Product> {
    match value {
        Value::Array(parts) if parts.len() == 3 => {
            Some((whole(&parts[0])?, whole(&parts[1])?, whole(&parts[2])?))
        }
        _ => word(field(value, "version")).and_then(compatdata::this_product),
    }
}

fn bytes(value: &Value) -> Result<Vec<u8>, Fault> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|each| {
                whole(each)
                    .and_then(|byte| u8::try_from(byte).ok())
                    .ok_or_else(|| Fault::class("TypeError"))
            })
            .collect(),
        _ => Err(Fault::class("TypeError")),
    }
}

fn path(value: &Value) -> Option<PathBuf> {
    word(value).map(PathBuf::from)
}

/// A document as the forwarder rebuilds the reference's dict: `{"sequence", "published_at", "expires_at", "engines":
/// [[version, [[measurement, verdict, recorded_at], ...]], ...]}` in the document's order.
pub fn document_out(found: Option<&Document>) -> Value {
    let Some(found) = found else {
        return Value::Null;
    };
    let engines = found
        .engines
        .iter()
        .map(|(version, verdicts)| {
            let rows = verdicts
                .iter()
                .map(|(measurement, (verdict, recorded))| {
                    Value::Array(vec![
                        text(measurement.as_str()),
                        text(verdict.as_str()),
                        Value::Float(*recorded),
                    ])
                })
                .collect();
            Value::Array(vec![Value::Str(version.clone()), Value::Array(rows)])
        })
        .collect();
    object([
        ("sequence", Value::from(found.sequence)),
        ("published_at", Value::Float(found.published_at)),
        ("expires_at", Value::Float(found.expires_at)),
        ("engines", Value::Array(engines)),
    ])
}

/// The forwarder's document back, in the shape `document_out` makes (none where it holds no such document).
fn document_in(value: &Value) -> Option<Document> {
    let Value::Array(engines) = field(value, "engines") else {
        return None;
    };
    let mut made = Vec::new();
    for engine in engines {
        let Value::Array(pair) = engine else {
            return None;
        };
        let (Some(Value::Str(version)), Some(Value::Array(rows))) = (pair.first(), pair.get(1))
        else {
            return None;
        };
        let mut verdicts = Vec::new();
        for row in rows {
            let Value::Array(parts) = row else {
                return None;
            };
            let measurement = parse::<Measurement>(word(&arg(parts, 0))?)?;
            let verdict = parse::<Verdict>(word(&arg(parts, 1))?)?;
            verdicts.push((measurement, (verdict, number(&arg(parts, 2))?)));
        }
        made.push((Str::clone(version), verdicts));
    }
    Some(Document {
        sequence: whole(field(value, "sequence"))?,
        published_at: number(field(value, "published_at"))?,
        expires_at: number(field(value, "expires_at"))?,
        engines: made,
    })
}

/// A table `[[measurement, verdict, engine], ...]` (the forwarder sends only the rows of that shape).
fn table_in(value: &Value) -> Table {
    let mut table = Table::new();
    if let Value::Array(rows) = value {
        for row in rows {
            if let Value::Array(parts) = row
                && let (Some(measurement), Some(verdict), Some(engine)) = (
                    word(&arg(parts, 0)).and_then(parse::<Measurement>),
                    word(&arg(parts, 1)).and_then(parse::<Verdict>),
                    word(&arg(parts, 2)),
                )
            {
                table.insert(measurement, (verdict, engine.to_owned()));
            }
        }
    }
    table
}

fn table_out(table: &Table) -> Value {
    Value::Array(
        table
            .iter()
            .map(|(measurement, (verdict, engine))| {
                Value::Array(vec![
                    text(measurement.as_str()),
                    text(verdict.as_str()),
                    text(engine),
                ])
            })
            .collect(),
    )
}

pub fn call(method: &str, args: &[Value]) -> Result<Value, Fault> {
    Ok(match method {
        "validate" => match compatdata::validate(&bytes(&arg(args, 0))?, product(&arg(args, 1))) {
            Ok(found) => ok(document_out(Some(&found))),
            Err(refused) => object([("refused", text(refused.0))]),
        },
        "in_force" => ok(document_out(
            compatdata::in_force(
                path(&arg(args, 0)).as_deref(),
                path(&arg(args, 1)).as_deref(),
                number(&arg(args, 2)).unwrap_or(0.0),
                product(&arg(args, 3)),
            )
            .as_ref(),
        )),
        "adopt" => {
            if let Some(folder) = path(&arg(args, 0)) {
                compatdata::adopt(
                    &folder,
                    path(&arg(args, 1)).as_deref(),
                    number(&arg(args, 2)).unwrap_or(0.0),
                    product(&arg(args, 3)),
                );
            }
            ok(Value::Null)
        }
        "overlay" => ok(table_out(&compatdata::overlay(
            &table_in(&arg(args, 0)),
            document_in(&arg(args, 1)).as_ref(),
            word(&arg(args, 2)),
        ))),
        "table_for" => ok(table_out(&compatdata::table_for(
            path(&arg(args, 0)).as_deref(),
            word(&arg(args, 1)),
            &table_in(&arg(args, 2)),
            number(&arg(args, 3)).unwrap_or(0.0),
            product(&arg(args, 4)),
        ))),
        "summary" => ok(compatdata::summary(document_in(&arg(args, 0)).as_ref())),
        "dumps" => match compatdata::dumps(&arg(args, 0)) {
            Some(found) => ok(text(&found)),
            None => object([("raised", text("RecursionError"))]),
        },
        "slug" => ok(text(&compatdata::slug(
            word(&arg(args, 0)).unwrap_or_default(),
        ))),
        "evidence_path" => ok(text(&compatdata::evidence_path(
            word(&arg(args, 0)).unwrap_or_default(),
            word(&arg(args, 1)).unwrap_or_default(),
        ))),
        "product" => ok(
            match compatdata::this_product(word(&arg(args, 0)).unwrap_or_default()) {
                Some((a, b, c)) => Value::Array(vec![a.into(), b.into(), c.into()]),
                None => Value::Null,
            },
        ),
        other => return Err(Fault::new("AttributeError", other)),
    })
}
