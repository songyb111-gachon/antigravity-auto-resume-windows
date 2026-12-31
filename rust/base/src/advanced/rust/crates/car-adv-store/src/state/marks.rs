//! What the capabilities' own code keeps across a restart of the watcher, beside their choices in `options` (v0.6.29),
//! and what an errand asks again of the stored state.
//!
//! A mark's name is no choice and no stamp of any version, so every version since v0.6.26 passes over it and no surface
//! shows it. The table refuses a value under 1: a mark that is over is taken away.

use car_machine::json::Value;

use super::continuations::capability_of;
use super::errors::Result;
use super::py;
use super::session::AdvancedState;
use super::sql::{self, int, string};
use crate::vocabulary::ArmingState;

const AUTO_SWITCH: &str = "account_auto_switch";
/// The marks of the sets of waits account_auto_switch tried: this and the set's number; the value is their order.
const TRIED: &str = "tried:";
/// How many of those sets are kept. A set is one more wait at a limit, or one less; at most ten switches are made a day.
const SETS_KEPT: i64 = 64;

impl AdvancedState {
    /// Whether the stored state of `capability` says it is not on, read afresh; false where nothing is stored.
    pub fn turned_off_now(&self, capability: &Value) -> Result<bool> {
        let arming = self.arming()?;
        Ok(py::text(capability)
            .and_then(|capability| arming.get(capability))
            .is_some_and(|row| match row {
                Value::Object(row) => {
                    !py::is_word(sql::get(row, "state"), &[ArmingState::Armed.as_str()])
                }
                _ => true,
            }))
    }

    /// The mark `name` of `capability`, or None.
    pub fn mark(&self, capability: &str, name: &str) -> Result<Option<i64>> {
        self.read(|connection| match connection {
            None => Ok(None),
            Some(connection) => Ok(sql::one(
                connection,
                "SELECT value FROM options WHERE capability=? AND choice=?",
                &[string(capability), string(name)],
            )?
            .and_then(|row| py::small(sql::get(&row, "value")))),
        })
    }

    /// The mark `name` of `capability` is `value` from now on; None (or a value under 1): there is none.
    pub fn set_mark(&self, capability: &str, name: &str, value: Option<i64>) -> Result<()> {
        self.writing(|connection| {
            let which = [string(capability), string(name)];
            match value.filter(|value| *value >= 1) {
                Some(value) => sql::exec(
                    connection,
                    "INSERT OR REPLACE INTO options (capability, choice, value) VALUES (?,?,?)",
                    &[which[0].clone(), which[1].clone(), int(value)],
                )?,
                None => sql::exec(
                    connection,
                    "DELETE FROM options WHERE capability=? AND choice=?",
                    &which,
                )?,
            };
            Ok(())
        })
    }

    /// Whether account_auto_switch tried a switch for this set of waits, a number its own code makes of them.
    pub fn switch_tried(&self, set: i64) -> Result<bool> {
        Ok(self.mark(AUTO_SWITCH, &format!("{TRIED}{set}"))?.is_some())
    }

    /// `set` tried (`tried`), or not after all: the newest SETS_KEPT stay.
    pub fn note_switch_tried(&self, set: i64, tried: bool) -> Result<()> {
        self.writing(|connection| {
            let which = [string(AUTO_SWITCH), string(&format!("{TRIED}{set}"))];
            if !tried {
                sql::exec(
                    connection,
                    "DELETE FROM options WHERE capability=? AND choice=?",
                    &which,
                )?;
                return Ok(());
            }
            let ours = [string(AUTO_SWITCH), string(&format!("{TRIED}*"))];
            let last = sql::number(
                connection,
                "SELECT coalesce(max(value), 0) FROM options WHERE capability=? AND choice GLOB ?",
                &ours,
            )?;
            sql::exec(
                connection,
                "INSERT OR REPLACE INTO options (capability, choice, value) VALUES (?,?,?)",
                &[which[0].clone(), which[1].clone(), int(last + 1)],
            )?;
            sql::exec(
                connection,
                "DELETE FROM options WHERE capability=? AND choice GLOB ? AND value<=?",
                &[ours[0].clone(), ours[1].clone(), int(last + 1 - SETS_KEPT)],
            )?;
            Ok(())
        })
    }

    /// The app is about to be asked for this continuation's turn: `launching_at` is `at`, its words kept, so a watcher
    /// started before the answer is known does not ask again at once (bug hunt ADVE-6); None: the app said it did not
    /// start that turn. v0.6.26 reads the same mark as a start in doubt and never sends it again.
    pub fn launch_continuation(
        &self,
        answer_id: &Value,
        capability: &Value,
        at: Option<f64>,
    ) -> Result<bool> {
        py::key(answer_id, "answer id")?;
        self.transaction(false, |connection| match connection {
            None => Ok(false),
            Some(connection) => Ok(sql::exec(
                connection,
                "UPDATE continuations SET launching_at=? WHERE answer_id=? AND capability=? AND words IS NOT NULL \
                 AND finished_at IS NULL",
                &[
                    at.map_or(Value::Null, Value::Float),
                    answer_id.clone(),
                    capability_of(capability)?,
                ],
            )? == 1),
        })
    }

    /// A stop may outlive its watcher. Clear the receipts with the window that owns them.
    pub fn stop_owed(&self, since: Option<i64>) -> Result<()> {
        self.writing(|db| {
            sql::exec(
                db,
                "DELETE FROM options WHERE capability='usage_pause' AND choice GLOB 'owed:*'",
                &[],
            )?;
            if let Some(at) = since {
                sql::exec(
                    db,
                    "INSERT INTO options VALUES ('usage_pause','owed:since',?)",
                    &[int(at)],
                )?;
            }
            Ok(())
        })
    }

    /// Record the attempt before IPC. On restart the running turn could be a new one.
    pub fn first_stop(&self, thread: &str) -> Result<bool> {
        self.writing(|db| {
            if !sql::exists(
                db,
                "SELECT 1 FROM options WHERE capability='usage_pause' AND choice='owed:since'",
                &[],
            )? {
                return Ok(true);
            }
            let key = format!("owed:asked:{thread}");
            Ok(sql::exec(
                db,
                "INSERT OR IGNORE INTO options VALUES ('usage_pause',?,1)",
                &[string(&key)],
            )? == 1)
        })
    }
}
