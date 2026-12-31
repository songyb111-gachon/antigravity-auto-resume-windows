//! What arrives from outside, typed without changing what happens to it (RUSTIFY-DESIGN section 2, maintainer Q2 (a)).
//!
//! A person can write `"enabled": "yes"` into settings.json, a foreign tool an odd value into a stored column, Codex
//! a field of another kind. The reference raises at the point where it uses such a value, and an `except` (or the
//! watcher's failure line, "... failed (KeyError); ...") makes that an answer. So a field read from outside is a
//! [`Lax<T>`]: [`Lax::Typed`] when the value is exactly a `T`, [`Lax::Odd`] with the value itself otherwise. Product
//! logic matches `Typed`; the `Odd` arm raises the reference's exception as a [`Fault`] at the same point, so the side
//! effects and log lines before it are unchanged, and [`Lax::to_value`] gives back the very value read, so nothing
//! written changes. The audit may turn an `Odd` arm into a deliberate fix later; stage 3 never does.
//!
//! [`Fault`] is the reference's exception, typed: its class as Python names it (what a log line, a reply or the
//! differential harness shows) and its text. It replaces `Py<T>`'s bare class name and the panics that carry a class
//! (`caught`) as each crate's seat moves its seams to `Result<T, Fault>`; panics are then bugs only, caught at the D15
//! boundaries. No dependency: written by hand (maintainer Q7 (a)).

use std::fmt;

use crate::domain::states::RecordState;
use crate::json::{Int, Str, Value};

/// An exception the reference raises, as a value: the class Python names (`type(error).__name__`, what a log line, a
/// reply or the differential harness shows) and the text it carries. One struct, not a variant per class: the class
/// is the caller's word for the point where the reference raises, so no class list lives here to drift.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    class: &'static str,
    message: String,
}

impl Fault {
    /// A fault of a class and a text (`Fault::of("KeyError", "enabled")`).
    pub fn of(class: &'static str, message: impl Into<String>) -> Fault {
        Fault {
            class,
            message: message.into(),
        }
    }

    /// What a [`crate::pyval::Py`] error is: the class alone, no text.
    pub fn from_class(class: &'static str) -> Fault {
        Fault::of(class, String::new())
    }

    /// The class name, as `type(error).__name__` gives it.
    pub fn class(&self) -> &'static str {
        self.class
    }

    /// The text the exception carries (`str(error)`).
    pub fn message(&self) -> &str {
        &self.message
    }
}

// Preserve the class when a typed operation calls a seam that still returns Py<T>.
impl From<&'static str> for Fault {
    fn from(class: &'static str) -> Self {
        Self::from_class(class)
    }
}

impl fmt::Display for Fault {
    /// Python's last traceback line: `Class: text`, or the class alone when there is no text.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.message() {
            "" => formatter.write_str(self.class()),
            message => write!(formatter, "{}: {message}", self.class()),
        }
    }
}

impl std::error::Error for Fault {}

/// A kind a value from outside can be exactly: decoded only when writing it back gives the same value, bit for bit
/// and kind for kind (a `bool` is not an `int`, an `int` is not a `float`), so [`Lax::to_value`] never changes it.
pub trait Decode: Sized {
    fn decode(value: &Value) -> Option<Self>;
    fn encode(&self) -> Value;
}

impl Decode for bool {
    fn decode(value: &Value) -> Option<bool> {
        match value {
            Value::Bool(on) => Some(*on),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::Bool(*self)
    }
}

impl Decode for i64 {
    fn decode(value: &Value) -> Option<i64> {
        match value {
            Value::Int(int) => int.as_i64(),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::Int(Int::from(*self))
    }
}

impl Decode for f64 {
    fn decode(value: &Value) -> Option<f64> {
        match value {
            Value::Float(x) => Some(*x),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::Float(*self)
    }
}

/// A Python number that is not a `bool`: an `int` of any size or a `float`, kept as it was.
#[derive(Clone, Debug, PartialEq)]
pub enum Number {
    Int(Int),
    Float(f64),
}

impl Decode for Number {
    fn decode(value: &Value) -> Option<Number> {
        match value {
            Value::Int(int) => Some(Number::Int(int.clone())),
            Value::Float(x) => Some(Number::Float(*x)),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        match self {
            Number::Int(int) => Value::Int(int.clone()),
            Number::Float(x) => Value::Float(*x),
        }
    }
}

impl Decode for Str {
    fn decode(value: &Value) -> Option<Str> {
        match value {
            Value::Str(text) => Some(text.clone()),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::Str(self.clone())
    }
}

/// A text without a lone surrogate (one with is `Odd`: no Rust `String` holds it).
impl Decode for String {
    fn decode(value: &Value) -> Option<String> {
        match value {
            Value::Str(text) => text.as_str().map(str::to_owned),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::Str(Str::new(self))
    }
}

/// One of the 27 state words; any other text, or anything not a text, is `Odd`.
impl Decode for RecordState {
    fn decode(value: &Value) -> Option<RecordState> {
        match value {
            Value::Str(text) => text.as_str().and_then(RecordState::parse),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        Value::lit(self.as_str())
    }
}

/// A value from outside: exactly a `T`, or the odd value as it came.
#[derive(Clone, Debug, PartialEq)]
pub enum Lax<T> {
    Typed(T),
    Odd(Value),
}

impl<T: Decode> Lax<T> {
    /// `Typed` when the value is exactly a `T` (writing it back gives the same value), else `Odd(value)`.
    pub fn decode(value: Value) -> Lax<T> {
        match T::decode(&value) {
            Some(typed) => Lax::Typed(typed),
            None => Lax::Odd(value),
        }
    }

    /// The value it was read from, unchanged.
    pub fn to_value(&self) -> Value {
        match self {
            Lax::Typed(typed) => typed.encode(),
            Lax::Odd(value) => value.clone(),
        }
    }
}

impl<T> Lax<T> {
    pub fn typed(&self) -> Option<&T> {
        match self {
            Lax::Typed(typed) => Some(typed),
            Lax::Odd(_) => None,
        }
    }

    pub fn is_odd(&self) -> bool {
        matches!(self, Lax::Odd(_))
    }

    /// The `T`, or the reference's exception at this point: `fault` is given the odd value and names the class
    /// the reference raises here (`|_| Fault::of("KeyError", "enabled")`).
    pub fn require(&self, fault: impl FnOnce(&Value) -> Fault) -> Result<&T, Fault> {
        match self {
            Lax::Typed(typed) => Ok(typed),
            Lax::Odd(value) => Err(fault(value)),
        }
    }
}
