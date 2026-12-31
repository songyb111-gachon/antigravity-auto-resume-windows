use super::{field, nested, object, text};
use car_machine::domain::record::Record;
use car_machine::json::{Str, Value};
use car_machine::lax::{Lax, Number};

#[derive(Debug)]
pub struct PendingRow {
    record: Record,
}
impl PendingRow {
    pub fn read(value: Value) -> Option<Self> {
        Some(Self {
            record: Record::from_row(object(value)?),
        })
    }
    pub fn into_value(self) -> Value {
        Value::Object(self.record.into_row())
    }
    pub fn record(&self) -> &Record {
        &self.record
    }
    pub fn name(&self) -> Option<&Str> {
        text(self.record.to_row(), "name")
    }
    pub fn project(&self) -> Option<&Str> {
        text(self.record.to_row(), "project")
    }
    pub fn cwd_basename(&self) -> Option<&Str> {
        text(self.record.to_row(), "cwd_basename")
    }
    pub fn home(&self) -> Option<&Str> {
        text(self.record.to_row(), "home")
    }
    pub fn tier(&self) -> Option<&Str> {
        text(self.record.to_row(), "tier")
    }
    pub fn code(&self) -> Option<&Str> {
        text(self.record.to_row(), "code")
    }
    pub fn reason(&self) -> Option<&Str> {
        text(self.record.to_row(), "reason")
    }
    pub fn category(&self) -> Option<&Str> {
        text(self.record.to_row(), "category")
    }
    pub fn thread_enabled(&self) -> Lax<bool> {
        field(self.record.to_row(), "thread_enabled")
    }
    pub fn attempt_limit(&self) -> Lax<Option<i64>> {
        field(self.record.to_row(), "attempt_limit")
    }
    pub fn once_words(&self) -> Lax<bool> {
        field(self.record.to_row(), "once_words")
    }
    pub fn eligible_at(&self) -> Lax<Option<Number>> {
        field(self.record.to_row(), "eligible_at")
    }
    pub fn recovery_attempts(&self) -> Lax<i64> {
        field(self.record.to_row(), "recovery_attempts")
    }
    pub fn terminal(&self) -> Lax<bool> {
        field(self.record.to_row(), "terminal")
    }

    pub fn usage_check(&self) -> Option<&car_machine::json::Map> {
        nested(self.record.to_row(), "usage_check")
    }
}
