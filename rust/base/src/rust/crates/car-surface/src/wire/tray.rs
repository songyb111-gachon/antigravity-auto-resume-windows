use super::{field, text};
use car_machine::json::{Map, Str, Value};
use car_machine::lax::{Lax, Number};
owned_view!(TraySnapshot);
impl TraySnapshot {
    pub fn enabled(&self) -> Lax<bool> {
        field(&self.map, "enabled")
    }
    pub fn waiting(&self) -> Lax<i64> {
        field(&self.map, "waiting")
    }
    pub fn running(&self) -> Lax<i64> {
        field(&self.map, "running")
    }
    pub fn held(&self) -> Lax<i64> {
        field(&self.map, "held")
    }
    pub fn unmatched(&self) -> Lax<i64> {
        field(&self.map, "unmatched")
    }
    pub fn next_at(&self) -> Lax<Option<Number>> {
        field(&self.map, "next_at")
    }
    pub fn blocked(&self) -> Lax<bool> {
        field(&self.map, "blocked")
    }
    pub fn failure_unseen(&self) -> Lax<bool> {
        field(&self.map, "failure_unseen")
    }
    pub fn unconfirmed_unseen(&self) -> Lax<bool> {
        field(&self.map, "unconfirmed_unseen")
    }
    pub fn power_armed(&self) -> Option<&Str> {
        text(&self.map, "power_armed")
    }

    pub fn failures(&self) -> Option<&Value> {
        self.map.get("failures")
    }
}
