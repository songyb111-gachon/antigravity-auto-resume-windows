//! A stored record for one look. Policy reads its fields, plug questions
//! borrow the same object, and a launch can take ownership without a copy.
use crate::{Row, py};
use car_machine::domain::{record::Record, states::RecordState};
use car_machine::json::Value;
use std::sync::LazyLock;

pub(crate) struct Rec(Value);

pub(crate) fn state_of(row: &Row) -> Option<RecordState> {
    py::text_of(row, "state").and_then(RecordState::parse)
}

impl Rec {
    pub(crate) fn of(record: Record) -> Self {
        Self::from_row(record.into_row())
    }

    pub(crate) fn state(&self) -> Option<RecordState> {
        state_of(self.row())
    }

    pub(crate) fn state_text(&self) -> &str {
        py::text_of(self.row(), "state").unwrap_or_default()
    }

    pub(crate) fn from_row(row: Row) -> Self {
        Self(Value::Object(row))
    }

    pub(crate) fn row(&self) -> &Row {
        static EMPTY: LazyLock<Row> = LazyLock::new(Row::new);
        match &self.0 {
            Value::Object(row) => row,
            _ => &EMPTY,
        }
    }

    pub(crate) fn set(&mut self, name: &str, value: Value) {
        if let Value::Object(row) = &mut self.0 {
            row.insert(name.into(), value);
        }
    }

    pub(crate) fn into_row(self) -> Row {
        self.0.into_object().unwrap_or_default()
    }

    pub(crate) fn whole(&self) -> &Value {
        &self.0
    }

    pub(crate) fn key(&self) -> &str {
        py::text_of(self.row(), "interruption_id").unwrap_or_default()
    }

    pub(crate) fn thread(&self) -> &str {
        py::text_of(self.row(), "thread_id").unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_replaces_in_place_and_appends_only_new_keys() {
        let mut rec = Rec::from_row(py::row(vec![
            ("state", Value::from("ready")),
            ("words", Value::Null),
        ]));
        rec.set("state", Value::from("in_flight"));
        rec.set("withdraw", Value::Bool(false));
        let row = rec.into_row();
        let keys: Vec<_> = row.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(keys, ["state", "words", "withdraw"]);
        assert_eq!(py::text_of(&row, "state"), Some("in_flight"));
    }
}
