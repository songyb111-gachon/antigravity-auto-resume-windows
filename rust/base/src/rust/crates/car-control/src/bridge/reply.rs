//! The three ordered shapes emitted by the bridge.
use crate::error::ControlError;
use car_machine::json::{Map, Str, Value};

pub enum Reply {
    Named { key: &'static str, value: Value },
    Whole(Map),
    Refused { message: Str, code: Str },
}

impl From<ControlError> for Reply {
    fn from(error: ControlError) -> Self {
        Self::Refused {
            message: error.message,
            code: Str::from(error.code),
        }
    }
}

impl Reply {
    pub fn named(key: &'static str, value: Value) -> Self {
        Self::Named { key, value }
    }
    pub fn is_ok(&self) -> bool {
        !matches!(self, Self::Refused { .. })
    }
    pub fn into_value(self) -> Value {
        let mut map = Map::new();
        map.insert("ok".into(), Value::Bool(self.is_ok()));
        match self {
            Self::Named { key, value } => {
                map.insert(key.into(), value);
            }
            Self::Whole(fields) => map.extend(fields),
            Self::Refused { message, code } => {
                map.insert("error".into(), Value::Str(message));
                map.insert("error_code".into(), Value::Str(code));
            }
        }
        Value::Object(map)
    }
}
