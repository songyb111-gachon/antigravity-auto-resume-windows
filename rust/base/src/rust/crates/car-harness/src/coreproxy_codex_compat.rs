//! The core proxy's compatibility model (seat cpcodex, TESTS-RUST-DESIGN 8 row 3b): `coreproxy.codex.fn` cases named
//! `compat.*`, each the car-codex / car-machine function the reference's `compat` names (tests/rustdiff/coreproxy/
//! compat.py is the Python side), as `registry.rs` answers the `registry.*` diffs.
//!
//! A document crosses as the dict the reference's `validate_document` returns (tuples as lists, a frozenset as a sorted
//! list) and is read back into car-machine's `Document` here ([`document_of`]): what the test holds is what car-codex
//! judges. A `DocumentError` is answered as `{"raised": "DocumentError", "message": <code>}`.

use car_codex::compat::model::{self, Advisory, Claim, Document};
use car_codex::compat::{report, standing};
use car_machine::json::{Map, Value};
use car_machine::pyval::{self, Py};

use crate::leaves::Args;

fn raise(class: &str, message: &str) -> Value {
    crate::object([
        ("raised", Value::from(class)),
        ("message", Value::from(message)),
    ])
}

fn refused(code: &str) -> Value {
    raise("DocumentError", code)
}

fn text_of(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

fn option_text(value: &Value) -> Option<String> {
    matches!(value, Value::Str(_)).then(|| text_of(value))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(found) => found.as_i64().map(|whole| whole as f64),
        Value::Float(found) => Some(*found),
        _ => None,
    }
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Int(found) => found.as_i64(),
        _ => None,
    }
}

fn key<const N: usize>(value: &Value) -> Result<Option<[i64; N]>, Value> {
    match value {
        Value::Null => Ok(None),
        Value::Array(parts) if parts.len() == N => {
            let mut out = [0_i64; N];
            for (at, part) in parts.iter().enumerate() {
                out[at] = whole(part).ok_or_else(|| raise("TypeError", ""))?;
            }
            Ok(Some(out))
        }
        _ => Err(raise("TypeError", "")),
    }
}

fn field<'a>(map: &'a Map, name: &str) -> Result<&'a Value, Value> {
    map.get(name)
        .ok_or_else(|| raise("KeyError", &format!("'{name}'")))
}

fn state_word(value: &Value) -> Result<&'static str, Value> {
    match value {
        Value::Str(text) => match text.as_str() {
            Some("VERIFIED") => Ok(standing::VERIFIED),
            Some("CHECKED") => Ok(standing::CHECKED),
            Some("INCOMPATIBLE") => Ok(standing::INCOMPATIBLE),
            _ => Err(raise(
                "ValueError",
                "a claim's state no validated document holds",
            )),
        },
        _ => Err(raise("TypeError", "")),
    }
}

fn texts(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().map(text_of).collect(),
        _ => Vec::new(),
    }
}

/// A validated document, read back from the dict the reference's `validate_document` returns; None for None. What is
/// no such dict raises as the reference's subscripts would (KeyError, TypeError).
pub fn document_of(value: &Value) -> Result<Option<Document>, Value> {
    let map = match value {
        Value::Null => return Ok(None),
        Value::Object(map) => map,
        _ => return Err(raise("TypeError", "")),
    };
    let sequence = whole(field(map, "sequence")?).ok_or_else(|| raise("TypeError", ""))?;
    let published_at = number(field(map, "published_at")?).ok_or_else(|| raise("TypeError", ""))?;
    let expires_at = match field(map, "expires_at")? {
        Value::Null => None,
        other => Some(number(other).ok_or_else(|| raise("TypeError", ""))?),
    };
    let min_product =
        key::<3>(field(map, "min_product")?)?.ok_or_else(|| raise("TypeError", ""))?;
    let Value::Object(listed) = field(map, "engines")? else {
        return Err(raise("AttributeError", ""));
    };
    let mut engines = Vec::new();
    for (version, claims) in listed {
        let Value::Object(claims) = claims else {
            return Err(raise("AttributeError", ""));
        };
        let mut each = Vec::new();
        for (name, claim) in claims {
            let Value::Object(claim) = claim else {
                return Err(raise("TypeError", ""));
            };
            each.push((
                name.as_str().unwrap_or_default().to_owned(),
                Claim {
                    state: state_word(field(claim, "state")?)?,
                    reason: text_of(claim.get("reason").unwrap_or(&Value::Null)),
                    evidence: texts(claim.get("evidence").unwrap_or(&Value::Null)),
                },
            ));
        }
        engines.push((version.as_str().unwrap_or_default().to_owned(), each));
    }
    let Value::Array(given) = field(map, "advisories")? else {
        return Err(raise("TypeError", ""));
    };
    let mut advisories = Vec::new();
    for advisory in given {
        let Value::Object(advisory) = advisory else {
            return Err(raise("TypeError", ""));
        };
        let mut capabilities = texts(field(advisory, "capabilities")?);
        capabilities.sort();
        advisories.push(Advisory {
            id: text_of(field(advisory, "id")?),
            low: key::<6>(field(advisory, "low")?)?,
            high: key::<6>(field(advisory, "high")?)?,
            capabilities,
            reason: text_of(field(advisory, "reason")?),
        });
    }
    Ok(Some(Document {
        sequence,
        published_at,
        expires_at,
        min_product,
        engines,
        advisories,
    }))
}

type Owned = Vec<(String, Option<Document>, bool)>;

fn sources_of(value: &Value) -> Result<Owned, Value> {
    let Value::Array(items) = value else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in items {
        let Value::Array(parts) = item else {
            return Err(raise("TypeError", ""));
        };
        out.push((
            text_of(parts.first().unwrap_or(&Value::Null)),
            document_of(parts.get(1).unwrap_or(&Value::Null))?,
            pyval::truthy(parts.get(2).unwrap_or(&Value::Null)),
        ));
    }
    Ok(out)
}

fn borrowed(owned: &Owned) -> Vec<standing::Source<'_>> {
    owned
        .iter()
        .map(|(name, doc, allowed)| (name.as_str(), doc.as_ref(), *allowed))
        .collect()
}

/// The raw bytes `decode` reads: text as UTF-8, bytes as car-machine's tagged hex; anything else is no JSON.
fn raw(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::Str(text) => text.as_str().map(|each| each.as_bytes().to_vec()),
        Value::Object(map) if map.len() == 1 => {
            let hex = text_of(map.get("\u{0}bytes")?);
            (0..hex.len() / 2)
                .map(|at| u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok())
                .collect()
        }
        _ => None,
    }
}

fn limit(value: &Value) -> usize {
    whole(value).map_or(model::MAX_DOCUMENT_BYTES, |found| found.max(0) as usize)
}

fn numbers(parts: &[i64]) -> Value {
    Value::Array(parts.iter().map(|each| Value::from(*each)).collect())
}

fn with_py<T>(found: Py<T>, make: impl FnOnce(T) -> Value) -> Value {
    match found {
        Ok(value) => make(value),
        Err(class) => raise(class, ""),
    }
}

macro_rules! held {
    ($found:expr) => {
        match $found {
            Ok(found) => found,
            Err(raised) => return Some(raised),
        }
    };
}

/// One `compat.*` case, or None where the name is not one of them.
pub fn case(name: &str, a: &Args) -> Option<Value> {
    Some(match name {
        "compat.decode" => match raw(a.get(0)) {
            None => refused("not_json"),
            Some(bytes) => match model::decode(&bytes, limit(a.get(1))) {
                Ok(value) => value,
                Err(error) => refused(error.code),
            },
        },
        "compat.parse_document" => match raw(a.get(0)) {
            None => refused("not_json"),
            Some(bytes) => match model::parse_document(&bytes, limit(a.get(1))) {
                Ok(document) => document.to_value(),
                Err(error) => refused(error.code),
            },
        },
        "compat.validate_document" => match model::validate_document(a.get(0)) {
            Ok(document) => document.to_value(),
            Err(error) => refused(error.code),
        },
        "compat.parse_version" => {
            model::parse_version(a.get(0)).map_or(Value::Null, |found| numbers(&found))
        }
        "compat.product_key" => {
            model::product_key(a.get(0)).map_or(Value::Null, |found| numbers(&found))
        }
        "compat.safe_version" => model::safe_version(a.get(0)).map_or(Value::Null, Value::from),
        "compat.document_standing" => {
            let Some(document) = held!(document_of(a.get(0))) else {
                return Some(raise("TypeError", ""));
            };
            let bundled = held!(document_of(a.get(2)));
            Value::from(standing::document_standing(
                &document,
                &text_of(a.get(1)),
                bundled.as_ref(),
                number(a.get(3)).unwrap_or(f64::NAN),
                pyval::is(a.get(4), "bundled"),
            ))
        }
        "compat.combine" => {
            let items = match a.get(0) {
                Value::Array(items) => items.iter().collect::<Vec<_>>(),
                _ => Vec::new(),
            };
            Value::from(standing::combine(&items))
        }
        "compat.resolve" => {
            let local = if matches!(a.get(0), Value::Str(_)) {
                text_of(a.get(0))
            } else {
                String::new()
            };
            let evidence = option_text(a.get(1));
            let (state, reason) = standing::resolve(&local, evidence.as_deref());
            Value::Array(vec![Value::from(state), Value::from(reason)])
        }
        "compat.evidence_for" => {
            let owned = held!(sources_of(a.get(2)));
            let (state, source, why) =
                standing::evidence_for(&text_of(a.get(0)), a.get(1), &borrowed(&owned));
            Value::Array(vec![
                state.map_or(Value::Null, Value::from),
                source.map_or(Value::Null, Value::from),
                why.as_deref().map_or(Value::Null, Value::from),
            ])
        }
        "compat.evaluate" => {
            let owned = held!(sources_of(a.get(2)));
            let checks = match a.get(0) {
                Value::Object(map) => map.clone(),
                _ => Map::new(),
            };
            Value::Object(standing::evaluate(&checks, a.get(1), &borrowed(&owned)))
        }
        "compat.aggregate" => {
            let names: Vec<String> = match a.get(1) {
                Value::Array(items) => items.iter().map(text_of).collect(),
                _ => standing::SEND_GATE
                    .iter()
                    .map(|each| (*each).to_owned())
                    .collect(),
            };
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            with_py(standing::aggregate(a.get(0), &names), Value::from)
        }
        "compat.accepted_word" => {
            let owned = held!(sources_of(a.get(1)));
            Value::from(standing::accepted_word(a.get(0), &borrowed(&owned)))
        }
        "compat.verified_versions" => {
            let document = if pyval::truthy(a.get(0)) {
                held!(document_of(a.get(0)))
            } else {
                None
            };
            Value::Array(
                standing::verified_versions(document.as_ref())
                    .iter()
                    .map(|each| Value::from(each.as_str()))
                    .collect(),
            )
        }
        "compat.validate_report" => {
            let now = match a.get(1) {
                Value::Null => None,
                other => number(other),
            };
            with_py(report::validate_report(a.get(0), now), |found| {
                found.unwrap_or(Value::Null)
            })
        }
        "compat.build_report" => {
            let checks = match a.get(4) {
                Value::Object(map) => map.clone(),
                _ => Map::new(),
            };
            let acting = option_text(a.get(6));
            with_py(
                report::build_report(
                    number(a.get(0)).unwrap_or(f64::NAN),
                    &text_of(a.get(1)),
                    a.get(2).clone(),
                    a.get(3).clone(),
                    &checks,
                    a.get(5).clone(),
                    acting.as_deref(),
                ),
                |found| found,
            )
        }
        "compat.unusable_view" => {
            let engine = a.get(3);
            report::unusable_view(
                &text_of(a.get(0)),
                a.get(1).clone(),
                a.get(2).clone(),
                (!matches!(engine, Value::Null)).then_some(engine),
            )
        }
        "compat.view_of" => report::view_of(a.get(0)),
        "compat.mcp_view" => with_py(report::mcp_view(a.get(0)), |found| found),
        "compat.permits" => {
            let (allowed, reason) = car_policy::classify::permits::permits(
                a.get(0),
                a.get(1),
                a.get(2),
                a.get(3),
                a.get(4),
                a.get(5),
            );
            Value::Array(vec![Value::Bool(allowed), Value::from(reason)])
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_crosses_as_the_dict_it_validates_to_and_back() {
        let text = br#"{"format": "codex-auto-resume-compat/1", "sequence": 3, "published_at": "2026-09-01T00:00:00Z",
            "expires_at": "2026-12-01T00:00:00Z", "min_product": "0.6.4", "engines": [], "advisories": []}"#;
        let document =
            model::parse_document(text, model::MAX_DOCUMENT_BYTES).expect("a valid document");
        let back = document_of(&document.to_value())
            .expect("read back")
            .expect("a document");
        assert_eq!(back, document);
        assert!(document_of(&Value::Null).expect("None").is_none());
    }
}
