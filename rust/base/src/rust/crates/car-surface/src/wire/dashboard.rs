use super::{PendingRow, StatusSnapshot, object, take_text};
use car_machine::json::{Map, Str, Value};

#[derive(Debug)]
pub enum Part<T> {
    Got(T),
    Failed(Str),
}

impl<T> Part<T> {
    fn read(map: &mut Map, key: &str, parse: impl FnOnce(Value) -> Option<T>) -> Option<Self> {
        let error = format!("{key}_error");
        match map.shift_remove(key) {
            Some(value) if !map.contains_key(error.as_str()) => parse(value).map(Self::Got),
            None => take_text(map, &error).map(Self::Failed),
            _ => None,
        }
    }
    fn write(self, map: &mut Map, key: &str, encode: impl FnOnce(T) -> Value) {
        match self {
            Self::Got(value) => map.insert(key.into(), encode(value)),
            Self::Failed(error) => map.insert(format!("{key}_error").into(), Value::Str(error)),
        };
    }
}

#[derive(Debug)]
pub struct Dashboard {
    pub status: Part<StatusSnapshot>,
    pub pending: Part<Vec<PendingRow>>,
    pub history: Part<Vec<PendingRow>>,
    pub week: Part<Value>,
}

fn rows(value: Value) -> Option<Vec<PendingRow>> {
    let items = value.into_array().ok()?;
    items.into_iter().map(PendingRow::read).collect()
}
fn listing(items: Vec<PendingRow>) -> Value {
    Value::Array(items.into_iter().map(PendingRow::into_value).collect())
}

impl Dashboard {
    pub fn read(value: Value) -> Option<Self> {
        let mut map = object(value)?;
        if map.shift_remove("ok") != Some(Value::Bool(true)) {
            return None;
        }
        Some(Self {
            status: Part::read(&mut map, "status", StatusSnapshot::read)?,
            pending: Part::read(&mut map, "pending", rows)?,
            history: Part::read(&mut map, "history", rows)?,
            week: Part::read(&mut map, "week", Some)?,
        })
    }
    pub fn into_value(self) -> Value {
        let mut map = Map::new();
        map.insert("ok".into(), Value::Bool(true));
        self.status
            .write(&mut map, "status", StatusSnapshot::into_value);
        self.pending.write(&mut map, "pending", listing);
        self.history.write(&mut map, "history", listing);
        self.week.write(&mut map, "week", |value| value);
        Value::Object(map)
    }
}
