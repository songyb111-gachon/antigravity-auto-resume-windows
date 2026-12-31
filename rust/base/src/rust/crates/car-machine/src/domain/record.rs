//! An owned record view over the ordered row which arrived from storage or an existing store seam.
//! Store validation still decides whether a persisted row is admissible. This view never changes the row.

use super::newtypes::{InterruptionId, ThreadId, TurnId};
use super::states::RecordState;
use crate::json::{Map, NULL, Str, Value};
use crate::lax::{Decode, Lax, Number};

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    row: Map,
}

impl Record {
    pub fn from_row(row: Map) -> Self {
        Self { row }
    }

    pub fn to_row(&self) -> &Map {
        &self.row
    }

    pub fn into_row(self) -> Map {
        self.row
    }

    /// A missing column is read as None, just as the existing row's optional field reads do.
    pub fn field(&self, name: &str) -> &Value {
        self.row.get(name).unwrap_or(&NULL)
    }

    fn view<T: Decode>(&self, name: &str) -> Lax<T> {
        let value = self.field(name);
        match T::decode(value) {
            Some(typed) => Lax::Typed(typed),
            None => Lax::Odd(value.clone()),
        }
    }

    // Even mandatory IDs can have the wrong kind in a legacy seam's stand-in row. Preserve that information
    // at the point where callers decide whether to raise; validated store rows always have typed IDs.
    pub fn id(&self) -> Lax<InterruptionId> {
        self.view("interruption_id")
    }

    pub fn thread_id(&self) -> Lax<ThreadId> {
        self.view("thread_id")
    }

    pub fn state(&self) -> Lax<RecordState> {
        self.view("state")
    }

    pub fn turn_id(&self) -> Lax<Option<TurnId>> {
        self.view("turn_id")
    }

    pub fn attempts(&self) -> Lax<i64> {
        self.view("attempt_count")
    }

    pub fn number(&self, name: &str) -> Lax<Number> {
        self.view(name)
    }

    pub fn text(&self, name: &str) -> Lax<Option<Str>> {
        self.view(name)
    }
}

impl<T: Decode> Decode for Option<T> {
    fn decode(value: &Value) -> Option<Self> {
        match value {
            Value::Null => Some(None),
            other => T::decode(other).map(Some),
        }
    }

    fn encode(&self) -> Value {
        self.as_ref().map_or(Value::Null, Decode::encode)
    }
}
