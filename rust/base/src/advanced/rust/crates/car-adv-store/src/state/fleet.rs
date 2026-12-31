//! The two wordings and the proof of the last publication belong to one location.
use super::choices::current_generation;
use super::errors::Result;
use super::session::AdvancedState;
use super::sql::{self, float, string};
use crate::vocabulary::{JournalCode, OptionKey, WordingKey};
use car_machine::json::Value;

impl AdvancedState {
    pub fn save_fleet(&self, alias: &Value, folder: &Value, generation: &Value) -> Result<()> {
        let cap = string("fleet_view");
        let now = self.now(&Value::Null)?;
        self.writing(|db| {
            current_generation(db, generation)?;
            let mut changed = false;
            for (key, value) in [
                (WordingKey::FleetAlias, alias),
                (WordingKey::FleetFolder, folder),
            ] {
                let choice = string(key.as_str());
                changed |= !sql::exists(
                    db,
                    "SELECT 1 FROM wordings WHERE capability=? AND choice=? AND words=?",
                    &[cap.clone(), choice.clone(), value.clone()],
                )?;
                sql::exec(
                    db,
                    "INSERT INTO wordings (capability, choice, words, changed_at) VALUES (?,?,?,?) \
                     ON CONFLICT (capability, choice) DO UPDATE SET words=excluded.words, \
                     changed_at=excluded.changed_at",
                    &[cap.clone(), choice, value.clone(), float(now)],
                )?;
                self.note_in(
                    db,
                    now,
                    &string(JournalCode::OptionChanged.as_str()),
                    &cap,
                    &Value::Null,
                    &string("dashboard"),
                    &Value::Null,
                    &Value::Null,
                )?;
            }
            for key in [
                OptionKey::LastFleetWrite,
                OptionKey::FleetWaiting,
                OptionKey::FleetWroteAt,
            ] {
                if changed || key != OptionKey::FleetWroteAt {
                    sql::exec(
                        db,
                        "DELETE FROM options WHERE capability=? AND choice=?",
                        &[cap.clone(), string(key.as_str())],
                    )?;
                }
            }
            sql::exec(db, "UPDATE meta SET generation=generation+2", &[])?;
            Ok(())
        })
    }
}
