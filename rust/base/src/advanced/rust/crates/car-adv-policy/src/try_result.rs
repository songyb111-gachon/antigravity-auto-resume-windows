//! The goal channel's outcome counts and their persisted representation.

use car_machine::json::{Map, Value};

/// How long Codex has to take the item before it is taken back (the maintainer's Q2: 150 s, not M2b's 60 s).
pub const WINDOW_SECONDS: f64 = 150.0;

/// What a try came to. VOID is no result: nothing is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    Worked,
    DidNot,
    Unknown,
    Void,
}

impl Came {
    pub const fn as_str(self) -> &'static str {
        match self {
            Came::Worked => "worked",
            Came::DidNot => "did_not",
            Came::Unknown => "unknown",
            Came::Void => "void",
        }
    }

    fn parse(text: &str) -> Option<Came> {
        [Came::Worked, Came::DidNot, Came::Unknown]
            .into_iter()
            .find(|came| came.as_str() == text)
    }
}

/// One engine's results.
#[derive(Clone, Debug, PartialEq)]
pub struct Results {
    pub engine: String,
    pub worked: i64,
    pub did_not: i64,
    pub unknown: i64,
    pub last: Option<Came>,
    pub last_at: Option<f64>,
}

pub fn text_of<'a>(map: &'a Map, name: &str) -> Option<&'a str> {
    match map.get(name) {
        Some(Value::Str(text)) => text.as_str(),
        _ => None,
    }
}

pub fn number_of(map: &Map, name: &str) -> Option<f64> {
    let found = match map.get(name) {
        Some(Value::Float(number)) => *number,
        Some(Value::Int(number)) => number.as_i64()? as f64,
        _ => return None,
    };
    found.is_finite().then_some(found)
}

fn count_of(map: &Map, name: &str) -> Option<i64> {
    match map.get(name) {
        Some(Value::Int(number)) => number.as_i64().filter(|count| *count >= 0),
        _ => None,
    }
}

pub fn engine_text(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}

impl Results {
    pub fn new(engine: &str) -> Results {
        Results {
            engine: engine.to_owned(),
            worked: 0,
            did_not: 0,
            unknown: 0,
            last: None,
            last_at: None,
        }
    }

    pub fn read(value: &Value) -> Option<Results> {
        let Value::Object(map) = value else {
            return None;
        };
        let last = match map.get("last") {
            None | Some(Value::Null) => None,
            Some(Value::Str(text)) => Some(Came::parse(text.as_str()?)?),
            _ => return None,
        };
        let last_at = match map.get("last_at") {
            None | Some(Value::Null) => None,
            Some(_) => Some(number_of(map, "last_at")?),
        };
        Some(Results {
            engine: text_of(map, "engine")
                .filter(|engine| engine_text(engine))?
                .to_owned(),
            worked: count_of(map, "worked")?,
            did_not: count_of(map, "did_not")?,
            unknown: count_of(map, "unknown")?,
            last,
            last_at,
        })
    }

    pub fn value(&self) -> Value {
        let mut map = Map::new();
        map.insert("engine".into(), Value::from(self.engine.as_str()));
        map.insert("worked".into(), Value::from(self.worked));
        map.insert("did_not".into(), Value::from(self.did_not));
        map.insert("unknown".into(), Value::from(self.unknown));
        map.insert(
            "last".into(),
            self.last
                .map_or(Value::Null, |came| Value::from(came.as_str())),
        );
        map.insert(
            "last_at".into(),
            self.last_at.map_or(Value::Null, Value::Float),
        );
        Value::Object(map)
    }
}
