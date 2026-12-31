use super::{object, take_text};
use car_machine::json::{Int, Map, Str, Value};

#[derive(Debug)]
pub struct Envelope {
    pub id: Option<Int>,
    pub reply: Reply,
    // The bridge echoes even a malformed id when it refuses that request.
    invalid_id: Option<Value>,
}

#[derive(Debug)]
pub enum Reply {
    Ok(Map),
    Refused(Refusal),
}
#[derive(Debug)]
pub struct Refusal {
    pub error: Str,
    pub error_code: Str,
}

impl Envelope {
    pub fn read(line: &Value) -> Option<Self> {
        Self::from_value(line.clone())
    }
    pub fn from_value(line: Value) -> Option<Self> {
        let mut map = object(line)?;
        let reply = Reply::read(map.shift_remove("reply")?)?;
        let (id, invalid_id) = match map.shift_remove("id")?.into_int() {
            Ok(n) => (Some(n), None),
            Err(Value::Null) => (None, None),
            Err(other) if matches!(reply, Reply::Refused(_)) => (None, Some(other)),
            _ => return None,
        };
        Some(Self {
            id,
            invalid_id,
            reply,
        })
    }
    pub fn invalid_id(&self) -> Option<&Value> {
        self.invalid_id.as_ref()
    }
    pub fn into_value(self) -> Value {
        let mut map = Map::new();
        let id = self
            .invalid_id
            .or_else(|| self.id.map(Value::Int))
            .unwrap_or(Value::Null);
        map.insert("id".into(), id);
        map.insert("reply".into(), self.reply.into_value());
        Value::Object(map)
    }
}

impl Reply {
    pub fn read(value: Value) -> Option<Self> {
        let mut map = object(value)?;
        match map.get("ok")? {
            Value::Bool(true) => Some(Self::Ok(map)),
            Value::Bool(false) => Some(Self::Refused(Refusal {
                error: take_text(&mut map, "error")?,
                error_code: take_text(&mut map, "error_code")?,
            })),
            _ => None,
        }
    }

    pub fn into_value(self) -> Value {
        match self {
            Self::Ok(map) => Value::Object(map),
            Self::Refused(refusal) => {
                let mut map = Map::new();
                map.insert("ok".into(), Value::Bool(false));
                map.insert("error".into(), Value::Str(refusal.error));
                map.insert("error_code".into(), Value::Str(refusal.error_code));
                Value::Object(map)
            }
        }
    }
}
