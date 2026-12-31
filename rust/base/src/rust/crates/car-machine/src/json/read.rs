//! The reader: serde_json (D5), read straight into Python's values as `json.loads` gives them (seat R1: one pass and
//! one tree, where it was serde_json's `Value` converted afterwards; every answer, error and order the same).
//!
//! Where serde_json and `json.loads` part (neither the wire nor the goldens reach these):
//! serde_json refuses a lone surrogate escape (`"\ud800"`), the literals `NaN`, `Infinity`
//! and `-Infinity`, and nesting past 128; `json.loads` takes all three. Numbers are read as
//! Python reads them: an integer literal as an `int` of any size (`-0` as 0), anything with
//! a fraction or an exponent as the nearest float (`1e400` as infinity).

use std::cell::Cell;
use std::fmt;

use serde::de::{self, Deserialize, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

use super::text::Str;
use super::value::{Int, Map, Value};
use super::write::MAX_INT_DIGITS;

/// Why a text could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// Not JSON, as serde_json reads it.
    Syntax(serde_json::Error),
    /// An integer literal past Python's digit limit, which `json.loads` refuses (ValueError).
    IntTooLong { digits: usize },
}

impl fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Syntax(error) => write!(formatter, "{error}"),
            ReadError::IntTooLong { digits } => write!(
                formatter,
                "Exceeds the limit ({MAX_INT_DIGITS} digits) for integer string conversion: value has {digits} digits"
            ),
        }
    }
}

impl std::error::Error for ReadError {}

/// `json.loads(text)`.
pub fn from_str(text: &str) -> Result<Value, ReadError> {
    let mut parser = serde_json::Deserializer::from_str(text);
    finish(read(&mut parser, u8::MAX), parser)
}

/// `json.loads(bytes)` for UTF-8 bytes.
pub fn from_slice(bytes: &[u8]) -> Result<Value, ReadError> {
    from_slice_bounded(bytes, u8::MAX)
}

/// As in [`from_slice`], with a caller-specified maximum number of
/// nested arrays and objects. The parser's own recursion limit still applies.
pub fn from_slice_bounded(bytes: &[u8], levels: u8) -> Result<Value, ReadError> {
    let mut parser = serde_json::Deserializer::from_slice(bytes);
    finish(read(&mut parser, levels), parser)
}

/// `serde_json::from_str`'s own steps: the value, then nothing but white space after it.
fn finish<'de, R: serde_json::de::Read<'de>>(
    read: Result<(Value, bool), serde_json::Error>,
    mut parser: serde_json::Deserializer<R>,
) -> Result<Value, ReadError> {
    let (value, long_int) = read.map_err(ReadError::Syntax)?;
    parser.end().map_err(ReadError::Syntax)?;
    if long_int && let Some(digits) = first_long_int(&value) {
        return Err(ReadError::IntTooLong { digits });
    }
    Ok(value)
}

fn read<'de, R: serde_json::de::Read<'de>>(
    parser: &mut serde_json::Deserializer<R>,
    levels: u8,
) -> Result<(Value, bool), serde_json::Error> {
    let long_int = Cell::new(false);
    let value = Seed(&long_int, levels).deserialize(parser)?;
    Ok((value, long_int.get()))
}

/// The first integer past Python's digit limit, in the order the reference met them: its reader built the whole
/// document first and then converted it item by item, so a key given twice is met once, at its first place, with its
/// last value (seat R1 reads straight into a `Value`, and keeps that order by looking only at what was kept).
fn first_long_int(value: &Value) -> Option<usize> {
    let mut pending = vec![value];
    while let Some(each) = pending.pop() {
        match each {
            Value::Int(int) if int.digits() > MAX_INT_DIGITS => return Some(int.digits()),
            Value::Array(items) => pending.extend(items.iter().rev()),
            Value::Object(map) => pending.extend(map.values().rev()),
            _ => {}
        }
    }
    None
}

/// serde_json's private name for a number kept as written (`arbitrary_precision`): a number reaches a visitor as a
/// one-entry map under this key, as it reaches serde_json's own `Value`.
const NUMBER_TOKEN: &str = "$serde_json::private::Number";

/// Reads one value straight into [`Value`] (seat R1: once, where the reader before it built serde_json's tree and
/// converted it). It notes in the cell that an integer past the digit limit was read, and keeps it: the limit is
/// checked over the finished value, as the conversion checked it.
#[derive(Clone, Copy)]
struct Seed<'a>(&'a Cell<bool>, u8);

impl Seed<'_> {
    fn inside<E: de::Error>(self) -> Result<Self, E> {
        let left = self
            .1
            .checked_sub(1)
            .ok_or_else(|| E::custom("nesting limit exceeded"))?;
        Ok(Seed(self.0, left))
    }
}

impl<'de> DeserializeSeed<'de> for Seed<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Seed<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("any valid JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: de::Error>(self, on: bool) -> Result<Value, E> {
        Ok(Value::Bool(on))
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<Value, E> {
        Ok(Value::Int(number.into()))
    }

    fn visit_u64<E: de::Error>(self, number: u64) -> Result<Value, E> {
        Ok(Value::Int(number.into()))
    }

    fn visit_f64<E: de::Error>(self, number: f64) -> Result<Value, E> {
        Ok(Value::Float(number))
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Value, E> {
        Ok(Value::Str(Str::new(text)))
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Value, E> {
        Ok(Value::Str(Str::from(text)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Value, A::Error> {
        let child = self.inside()?;
        let mut list = Vec::with_capacity(items.size_hint().unwrap_or(0));
        while let Some(item) = items.next_element_seed(child)? {
            list.push(item);
        }
        Ok(Value::Array(list))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        // serde_json's own Value visitor: the first key decides whether this is a number kept as written.
        let Some(Key(first)) = entries.next_key()? else {
            self.inside()?;
            return Ok(Value::Object(Map::new()));
        };
        if first.as_bytes() == NUMBER_TOKEN.as_bytes() {
            let NumberText(literal) = entries.next_value()?;
            return Ok(number_of(&literal, self.0));
        }
        let child = self.inside()?;
        let mut map = Map::new();
        map.insert(first, entries.next_value_seed(child)?);
        while let Some(Key(key)) = entries.next_key()? {
            let item = entries.next_value_seed(child)?;
            map.insert(key, item);
        }
        Ok(Value::Object(map))
    }
}

/// Copy a key directly from the parser into its final storage. A short key
/// needs no temporary String, even when the parser has unescaped it.
struct Key(Str);

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Key, D::Error> {
        struct Text;

        impl Visitor<'_> for Text {
            type Value = Key;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a string")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Key, E> {
                Ok(Key(Str::new(text)))
            }
        }

        deserializer.deserialize_str(Text)
    }
}

/// serde_json's `NumberFromString`: the text of a number, checked as a JSON number (its error words kept).
struct NumberText(String);

impl<'de> Deserialize<'de> for NumberText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<NumberText, D::Error> {
        struct Text;

        impl Visitor<'_> for Text {
            type Value = NumberText;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("string containing a number")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<NumberText, E> {
                let number: serde_json::Number = text.parse().map_err(de::Error::custom)?;
                Ok(NumberText(number.as_str().to_owned()))
            }
        }

        deserializer.deserialize_str(Text)
    }
}

/// A number as written (serde_json's `arbitrary_precision` keeps the literal). An integer past the digit limit is
/// kept and noted; [`first_long_int`] refuses it once the document is read.
fn number_of(literal: &str, long_int: &Cell<bool>) -> Value {
    if literal.contains(['.', 'e', 'E']) {
        // Rust's parse rounds to nearest as Python's float() does, and overflows to infinity.
        return Value::Float(literal.parse().unwrap_or(f64::NAN));
    }
    let Some(int) = Int::parse(literal) else {
        return Value::Null;
    };
    if int.digits() > MAX_INT_DIGITS {
        long_int.set(true);
    }
    Value::Int(int)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_python_reads_them() {
        assert_eq!(from_str("-0").unwrap(), Value::Int(0.into()));
        assert_eq!(from_str("1e400").unwrap(), Value::Float(f64::INFINITY));
        assert_eq!(from_str("1E400").unwrap(), Value::Float(f64::INFINITY));
        assert_eq!(from_str("-0.0").unwrap(), Value::Float(-0.0));
        assert_eq!(from_str("1.0").unwrap(), Value::Float(1.0));
        assert_eq!(
            from_str("18446744073709551615").unwrap(),
            Value::Int(u64::MAX.into())
        );
        let big = "123456789012345678901234567890";
        assert_eq!(from_str(big).unwrap(), Value::Int(Int::parse(big).unwrap()));
        assert!(from_str(&"9".repeat(4300)).is_ok());
        assert!(matches!(
            from_str(&"9".repeat(4301)),
            Err(ReadError::IntTooLong { digits: 4301 })
        ));
    }

    #[test]
    fn keys_keep_their_order_and_a_repeated_key_its_first_place() {
        let value = from_str(r#"{"b": 1, "a": 2, "b": 3}"#).unwrap();
        let Value::Object(map) = &value else {
            panic!("an object")
        };
        let keys: Vec<_> = map.keys().map(|key| key.as_str().unwrap()).collect();
        assert_eq!(keys, ["b", "a"]);
        assert_eq!(map.get("b"), Some(&Value::Int(3.into())));
    }
}
