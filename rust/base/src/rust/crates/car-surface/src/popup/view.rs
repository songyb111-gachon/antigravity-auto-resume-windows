//! Readiness is independent of translated words. A failed refresh retains the last successful read.
use super::model::PopupModel;
use crate::py;
use car_machine::json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    NeverRead,
    ReadFailed,
    NoStatus,
}

impl PopupModel {
    pub fn readiness(&self) -> Readiness {
        if self.rows.is_none() {
            if self.read_failed {
                Readiness::ReadFailed
            } else {
                Readiness::NeverRead
            }
        } else if matches!(self.status, None | Some(Value::Null)) {
            Readiness::NoStatus
        } else {
            Readiness::Ready
        }
    }

    /// The harness can give us a partial payload or sequences of pairs instead of objects.
    pub(super) fn apply_payload(&mut self, payload: Value) -> Result<(), &'static str> {
        let Ok(mut map) = payload.into_object() else {
            return Err("TypeError");
        };
        let rows = map.shift_remove("rows").ok_or("KeyError")?;
        let rows = match rows.into_array() {
            Ok(rows) => rows,
            Err(other) => py::items(&other)?,
        };
        // The reference assigns the rows before it asks for status.
        self.apply_rows(rows)?;
        let status = map.shift_remove("status").ok_or("KeyError")?;
        self.status = Some(match status {
            Value::Object(_) => status,
            other => Value::Object(py::dict(&other)?),
        });
        self.read_failed = false;
        Ok(())
    }

    fn apply_rows(&mut self, mut rows: Vec<Value>) -> Result<(), &'static str> {
        for row in &mut rows {
            if !matches!(row, Value::Object(_)) {
                *row = Value::Object(py::dict(row)?);
            }
        }
        self.rows = Some(rows);
        Ok(())
    }

    /// The control has already answered both questions. Take ownership of its maps.
    pub fn apply_read(&mut self, rows: Vec<Value>, status: Map) -> Result<(), &'static str> {
        self.apply_rows(rows)?;
        self.status = Some(Value::Object(status));
        self.read_failed = false;
        Ok(())
    }
}
