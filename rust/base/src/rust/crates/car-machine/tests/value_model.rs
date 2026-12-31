//! Seat R1's properties of the value model (RUSTIFY-DESIGN 3.3, car-machine row):
//!
//! * `Clone` and `==`, now walked with a list instead of the stack, answer what the derived ones answered: held to a
//!   recursive copy of the derived rules over the generated corpus, its objects reversed, and the edges (NaN, -0.0,
//!   ints of every size, lone surrogates);
//! * `deep_drop.rs` exercises million-level trees on a 1 MiB stack;
//! * `Str::lit` is `Str::new` in everything the product sees: equal, ordered, hashed and written the same, and found
//!   in a `Map` either way.

#[path = "support/float_corpus.rs"]
mod float_corpus;
#[path = "support/value_corpus.rs"]
mod value_corpus;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use car_machine::json::{Int, Map, NULL, Options, Str, Value, to_string};

/// The derived `PartialEq` the value model had before seat R1, written out: recursive, an object compared by
/// IndexMap's rule (the same length, each key's value equal under the other's key), a float as an f64.
fn derived_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| derived_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, item)| y.get(key).is_some_and(|other| derived_eq(item, other)))
        }
        _ => false,
    }
}

/// Everything a copy must keep, the order of an object's keys included: the kind, the bits of a float, the bytes of
/// a text and of a key, item by item.
fn identical(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| identical(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((k, p), (l, q))| k.as_bytes() == l.as_bytes() && identical(p, q))
        }
        _ => derived_eq(a, b),
    }
}

#[test]
fn clone_keeps_every_value_of_the_corpus_whole() {
    for (index, value) in value_corpus::corpus(5_000).iter().enumerate() {
        let copy = value.clone();
        assert!(identical(value, &copy), "value {index}: {value:?}");
        assert_eq!(
            to_string(value, &Options::new()).ok(),
            to_string(&copy, &Options::new()).ok(),
            "value {index}"
        );
    }
}

#[test]
fn equality_answers_what_the_derived_one_answered() {
    let corpus = value_corpus::corpus(2_000);
    let mut compared = 0;
    for (index, a) in corpus.iter().enumerate() {
        let neighbours = [
            a.clone(),
            value_corpus::reversed(a),
            corpus[(index + 1) % corpus.len()].clone(),
            corpus[(index * 7 + 3) % corpus.len()].clone(),
        ];
        for b in &neighbours {
            assert_eq!(a == b, derived_eq(a, b), "{a:?} == {b:?}");
            assert_eq!(b == a, derived_eq(b, a), "{b:?} == {a:?}");
            compared += 2;
        }
    }
    assert_eq!(compared, 16_000);
    let nan = Value::Float(f64::NAN);
    assert_ne!(nan, nan.clone());
    assert_eq!(Value::Float(0.0), Value::Float(-0.0));
    assert_ne!(Value::Int(Int::from(1)), Value::Float(1.0));
    assert_ne!(Value::Bool(true), Value::Int(Int::from(1)));
    let deep_nan = Value::Array(vec![Value::Array(vec![nan.clone()])]);
    assert_ne!(deep_nan, deep_nan.clone());
    let ab: Value = car_machine::json::from_str(r#"{"a": [1, {"b": null}], "b": 2}"#).unwrap();
    let ba: Value = car_machine::json::from_str(r#"{"b": 2, "a": [1, {"b": null}]}"#).unwrap();
    assert_eq!(ab, ba);
    let shorter: Value = car_machine::json::from_str(r#"{"a": [1, {"b": null}]}"#).unwrap();
    assert_ne!(ab, shorter);
    assert_ne!(shorter, ab);
    let other_key: Value =
        car_machine::json::from_str(r#"{"a": [1, {"c": null}], "b": 2}"#).unwrap();
    assert_ne!(ab, other_key);
}

/// `levels` objects inside each other (one key, "a"), around `bottom`.
fn nested(levels: usize, bottom: Value) -> Value {
    let mut value = bottom;
    for _ in 0..levels {
        let mut map = Map::new();
        map.insert(Str::lit("a"), value);
        value = Value::Array(vec![Value::Object(map)]);
    }
    value
}

#[test]
fn a_difference_below_the_stack_levels_is_found_as_above_them() {
    let object = |key: &'static str| {
        let mut map = Map::new();
        map.insert(Str::lit(key), Value::from(1));
        Value::Object(map)
    };
    for levels in [3, 300] {
        let same = nested(levels, object("x"));
        assert_eq!(same, same.clone(), "{levels}");
        assert_ne!(
            nested(levels, object("x")),
            nested(levels, object("y")),
            "{levels}"
        );
        let longer = Value::from(vec![Value::from(1), Value::from(2)]);
        assert_ne!(
            nested(levels, Value::from(vec![Value::from(1)])),
            nested(levels, longer),
            "{levels}"
        );
        assert_ne!(
            nested(levels, Value::Null),
            nested(levels + 1, Value::Null),
            "{levels}"
        );
        drop(same);
    }
}

#[test]
fn drop_takes_shallow_values_and_leaves_as_they_are() {
    drop(Value::Null);
    drop(Value::Array(Vec::new()));
    drop(Value::from(vec![Value::from(1), Value::from("x")]));
    for value in value_corpus::corpus(500) {
        drop(value);
    }
    assert_eq!(NULL, Value::Null);
}

fn hash_of(text: &Str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn a_literal_str_is_the_owned_one_in_everything_the_product_sees() {
    const STATE: Str = Str::lit("state");
    let words = [
        "",
        "state",
        "waiting_reset",
        "가나다",
        "\u{1F600}",
        "a\"b\\c\n",
        "\u{7f}\u{80}",
        "Z",
        "z",
    ];
    for word in words {
        let lit = match word {
            "" => Str::lit(""),
            "state" => STATE,
            "waiting_reset" => Str::lit("waiting_reset"),
            "가나다" => Str::lit("가나다"),
            "\u{1F600}" => Str::lit("\u{1F600}"),
            "a\"b\\c\n" => Str::lit("a\"b\\c\n"),
            "\u{7f}\u{80}" => Str::lit("\u{7f}\u{80}"),
            "Z" => Str::lit("Z"),
            _ => Str::lit("z"),
        };
        let owned = Str::new(word);
        assert_eq!(lit, owned);
        assert_eq!(hash_of(&lit), hash_of(&owned));
        assert_eq!(lit.as_bytes(), owned.as_bytes());
        assert_eq!(lit.len(), owned.len());
        assert_eq!(lit.clone(), owned.clone());
        for other in words {
            assert_eq!(
                lit.cmp(&Str::new(other)),
                owned.cmp(&Str::new(other)),
                "{word} {other}"
            );
        }
        for options in [
            Options::new(),
            Options::wire(),
            Options::wire().ensure_ascii(false),
        ] {
            assert_eq!(
                to_string(&Value::Str(lit.clone()), &options).ok(),
                to_string(&Value::Str(owned.clone()), &options).ok()
            );
            let mut by_lit = Map::new();
            by_lit.insert(lit.clone(), Value::lit("value"));
            let mut by_owned = Map::new();
            by_owned.insert(owned.clone(), Value::from("value"));
            assert_eq!(
                to_string(
                    &Value::Object(by_lit.clone()),
                    &options.clone().sort_keys(true)
                )
                .ok(),
                to_string(&Value::Object(by_owned.clone()), &options.sort_keys(true)).ok()
            );
            assert_eq!(by_lit.get(word), by_owned.get(word));
            assert_eq!(by_lit.get(&owned), Some(&Value::from("value")));
        }
    }
    assert_eq!(Str::default(), Str::lit(""));
}

#[test]
fn into_takes_the_payload_or_gives_the_value_back() {
    assert_eq!(
        Value::from(vec![Value::Null]).into_array().ok(),
        Some(vec![Value::Null])
    );
    assert_eq!(Value::from(1).into_array().err(), Some(Value::from(1)));
    let mut map = Map::new();
    map.insert(Str::lit("k"), Value::Bool(true));
    assert_eq!(Value::Object(map.clone()).into_object().ok(), Some(map));
    let big = Int::parse("18446744073709551616").unwrap();
    assert_eq!(
        Value::Int(big).into_int().unwrap().to_string(),
        "18446744073709551616"
    );
    assert_eq!(Value::Null.into_int(), Err(Value::Null));
    assert_eq!(Value::Null.into_object().err(), Some(Value::Null));
    assert_eq!(Value::lit("t").into_text().ok(), Some(Str::new("t")));
    assert_eq!(Value::Float(1.5).into_text().err(), Some(Value::Float(1.5)));
}
