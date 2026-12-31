//! A generated corpus of JSON values (seat R1): every kind, nested a few levels, with the edges the product meets -
//! empty texts and containers, lone surrogates, ints past i64 and u64, negative zero, NaN and the infinities (which
//! the reader never makes but a caller can), repeated keys in a different order, unicode keys. Seeded, so every run
//! and every machine draws the same values.

#![allow(dead_code)]

use car_machine::json::{Int, Map, Str, Value};

use crate::float_corpus::Rng;

pub const SEED: u64 = 0x5EA7_0001_2026_1201;

const KEYS: &[&str] = &[
    "",
    "state",
    "id",
    "a",
    "b",
    "가",
    "é",
    "\u{1F600}",
    "reset_at",
    "Windows",
    "$ref",
];

fn text(rng: &mut Rng) -> Str {
    match rng.below(8) {
        0 => Str::new(""),
        1 => Str::from_code_points([0xD800]).unwrap_or_default(),
        2 => Str::from_code_points([0xD83D, 0xDE00, 0x41]).unwrap_or_default(),
        3 => Str::new("waiting_reset"),
        _ => {
            let length = rng.below(12) as usize;
            let points = (0..length).map(|_| match rng.below(4) {
                0 => 0x20 + rng.below(0x5F) as u32,
                1 => 0xAC00 + rng.below(0x2BA4) as u32,
                2 => rng.below(0x20) as u32,
                _ => 0x1F300 + rng.below(0x300) as u32,
            });
            Str::from_code_points(points).unwrap_or_default()
        }
    }
}

fn leaf(rng: &mut Rng) -> Value {
    match rng.below(12) {
        0 => Value::Null,
        1 => Value::Bool(rng.below(2) == 1),
        2 => Value::Int(Int::from(rng.next() as i64)),
        3 => Value::Int(Int::from(u64::MAX - rng.below(1000))),
        4 => Value::Int(Int::parse("-123456789012345678901234567890").unwrap_or(Int::from(0))),
        5 => Value::Float(f64::from_bits(rng.next())),
        6 => Value::Float(
            [
                0.0,
                -0.0,
                f64::NAN,
                f64::INFINITY,
                f64::NEG_INFINITY,
                1e-320,
            ][rng.below(6) as usize],
        ),
        7 => Value::Float(rng.below(1_000_000) as f64 / 100.0),
        _ => Value::Str(text(rng)),
    }
}

/// One value, at most `depth` containers deep.
pub fn value(rng: &mut Rng, depth: u32) -> Value {
    if depth == 0 || rng.below(3) == 0 {
        return leaf(rng);
    }
    let length = rng.below(6) as usize;
    if rng.below(2) == 0 {
        Value::Array((0..length).map(|_| value(rng, depth - 1)).collect())
    } else {
        let mut map = Map::new();
        for _ in 0..length {
            let key = if rng.below(4) == 0 {
                text(rng)
            } else {
                Str::new(KEYS[rng.below(KEYS.len() as u64) as usize])
            };
            map.insert(key, value(rng, depth - 1));
        }
        Value::Object(map)
    }
}

/// `count` values from the seed.
pub fn corpus(count: usize) -> Vec<Value> {
    let mut rng = Rng(SEED);
    (0..count).map(|_| value(&mut rng, 5)).collect()
}

/// The same object with its keys in reverse order: equal as a `dict` is, written differently.
pub fn reversed(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map.iter().rev() {
                out.insert(key.clone(), reversed(item));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(reversed).collect()),
        other => other.clone(),
    }
}
