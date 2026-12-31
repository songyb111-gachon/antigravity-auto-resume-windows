use super::{object, take_text};
use car_machine::json::{Map, Str, Value};

#[derive(Debug)]
pub struct Strings {
    pub language: Str,
    pub strings: Map,
    pub preference: Value,
    pub system_language: Value,
    pub endonyms: Value,
}

impl Strings {
    pub fn read(value: Value) -> Option<Self> {
        let mut map = object(value)?;
        if map.shift_remove("ok") != Some(Value::Bool(true)) {
            return None;
        }
        Some(Self {
            language: take_text(&mut map, "language")?,
            strings: object(map.shift_remove("strings")?)?,
            preference: map.shift_remove("preference")?,
            system_language: map.shift_remove("system_language")?,
            endonyms: map.shift_remove("endonyms")?,
        })
    }
    pub fn into_value(self) -> Value {
        let mut map = Map::new();
        map.insert("ok".into(), Value::Bool(true));
        map.insert("language".into(), Value::Str(self.language));
        map.insert("strings".into(), Value::Object(self.strings));
        map.insert("preference".into(), self.preference);
        map.insert("system_language".into(), self.system_language);
        map.insert("endonyms".into(), self.endonyms);
        Value::Object(map)
    }
}
