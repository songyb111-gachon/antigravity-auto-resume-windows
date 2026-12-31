//! The product's ids as types of their own (seat R1, RUSTIFY-DESIGN 1.3 and 2): a thread id, an interruption id, a
//! turn id and a Codex home's key are all texts, and a process id a number, but none can be passed where another is
//! wanted. Each holds its text exactly as read (a [`Str`]: any code points), writes back as the same JSON value, and
//! decodes through [`crate::lax::Lax`] when it comes from outside. What makes an id well formed stays in
//! [`super::ids`] (`is_uuid`, `is_interruption_id`, ...): a newtype says what a text is for, not that it was checked.
//!
//! ```compile_fail
//! use car_machine::domain::newtypes::{InterruptionId, ThreadId};
//! use car_machine::json::Str;
//! fn cancel(_: &InterruptionId) {}
//! cancel(&ThreadId::new(Str::lit("019a0000-0000-7000-8000-000000000000")));
//! ```

use std::fmt;

use crate::json::{Int, Str, Value};
use crate::lax::Decode;

macro_rules! text_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Str);

        impl $name {
            pub fn new(text: Str) -> $name {
                $name(text)
            }

            /// An id the program spells (a test's, a fixture's): no allocation.
            pub const fn lit(text: &'static str) -> $name {
                $name(Str::lit(text))
            }

            pub fn as_text(&self) -> &Str {
                &self.0
            }

            pub fn into_text(self) -> Str {
                self.0
            }

            /// The JSON value it is written as: the text.
            pub fn to_value(&self) -> Value {
                Value::Str(self.0.clone())
            }
        }

        impl Decode for $name {
            fn decode(value: &Value) -> Option<$name> {
                match value {
                    Value::Str(text) => Some($name(text.clone())),
                    _ => None,
                }
            }

            fn encode(&self) -> Value {
                self.to_value()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                match self.0.as_str() {
                    Some(text) => formatter.write_str(text),
                    None => write!(formatter, "{:?}", self.0),
                }
            }
        }
    };
}

text_id!(
    /// A Codex conversation's id (`thread_id`).
    ThreadId
);
text_id!(
    /// A recovery record's id (`interruption_id`, `ids::interruption_id`'s digest).
    InterruptionId
);
text_id!(
    /// A turn's id within a conversation (`turn_id`).
    TurnId
);
text_id!(
    /// The key a Codex home is known by in the store and the settings (`home_key`).
    HomeKey
);

/// A Windows process id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pid(pub u32);

impl Pid {
    pub fn to_value(self) -> Value {
        Value::Int(Int::from(self.0))
    }
}

impl Decode for Pid {
    /// An `int` from 0 to 2^32-1; anything else (a `bool`, a `float`, a text) is odd.
    fn decode(value: &Value) -> Option<Pid> {
        match value {
            Value::Int(int) => int
                .as_u64()
                .and_then(|each| u32::try_from(each).ok())
                .map(Pid),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        self.to_value()
    }
}

impl fmt::Display for Pid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

/// A time as seconds since 1970, as the product stores and compares them (`time.time()`): a `float`.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub struct UnixSeconds(pub f64);

impl UnixSeconds {
    pub fn to_value(self) -> Value {
        Value::Float(self.0)
    }
}

impl Decode for UnixSeconds {
    /// A `float` only: a stored `int` time stays odd here, so writing it back cannot turn `5` into `5.0`.
    fn decode(value: &Value) -> Option<UnixSeconds> {
        match value {
            Value::Float(x) => Some(UnixSeconds(*x)),
            _ => None,
        }
    }

    fn encode(&self) -> Value {
        self.to_value()
    }
}
