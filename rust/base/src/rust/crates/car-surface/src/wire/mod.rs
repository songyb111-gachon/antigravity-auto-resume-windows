//! Ordered bridge replies and snapshot fields read by a window.
//! Containers own their maps. Nested views borrow them, including text that is not UTF-8.
use car_machine::json::{Map, NULL, Str, Value};
use car_machine::lax::{Decode, Lax};

fn object(value: Value) -> Option<Map> {
    value.into_object().ok()
}
fn nested<'a>(map: &'a Map, key: &str) -> Option<&'a Map> {
    match map.get(key)? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}
fn array<'a>(map: &'a Map, key: &str) -> Option<&'a [Value]> {
    match map.get(key)? {
        Value::Array(items) => Some(items),
        _ => None,
    }
}
fn text<'a>(map: &'a Map, key: &str) -> Option<&'a Str> {
    match map.get(key)? {
        Value::Str(s) => Some(s),
        _ => None,
    }
}
fn take_text(map: &mut Map, key: &str) -> Option<Str> {
    map.shift_remove(key)?.into_text().ok()
}
fn field<T: Decode>(map: &Map, key: &str) -> Lax<T> {
    let value = map.get(key).unwrap_or(&NULL);
    match T::decode(value) {
        Some(typed) => Lax::Typed(typed),
        None => Lax::Odd(value.clone()),
    }
}

macro_rules! owned_view {
    ($name:ident) => {
        #[derive(Debug)]
        pub struct $name {
            map: Map,
        }
        impl $name {
            pub fn read(value: Value) -> Option<Self> {
                Some(Self {
                    map: super::object(value)?,
                })
            }
            pub fn as_map(&self) -> &Map {
                &self.map
            }
            pub fn into_value(self) -> Value {
                Value::Object(self.map)
            }
        }
    };
}

mod dashboard;
mod envelope;
mod pending;
mod popup;
mod status;
mod strings;
mod tray;

pub use dashboard::{Dashboard, Part};
pub use envelope::{Envelope, Refusal, Reply};
pub use pending::PendingRow;
pub use popup::{Activity, NotReady, PopupField, PopupView};
pub use status::{StatusSnapshot, UsageReading, UsageWindow, WatcherView};
pub use strings::Strings;
pub use tray::TraySnapshot;
