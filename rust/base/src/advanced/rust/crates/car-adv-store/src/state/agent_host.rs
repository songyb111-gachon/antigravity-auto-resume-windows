//! #83. A miss is a settled take-back after the delivery window from the
//! same Agents process (PID, creation time and SDK) bound to the submitted
//! claim. Selection, a changed or unknown holder and an uncertain delete
//! prove nothing. The claim lives in the session gate vector, the receipt
//! in the withdrawal row. P14 reads it on release back to waiting.
//!
//! Only turning other_sessions off clears the private options. A known SDK
//! waits for its own miss, an unidentified build cannot prove an update.
//! Without a holder, Queue for opening and Pending use the conversation's
//! last miss or, for an Agents origin, any miss. Other holders are independent.
use super::{AdvancedState, Result, sql};
use car_machine::json::Value;
use rusqlite::Connection;

pub(crate) fn clear(db: &Connection) -> Result<()> {
    sql::exec(
        db,
        "DELETE FROM options WHERE capability='other_sessions' AND choice GLOB 'host:*'",
        &[],
    )?;
    Ok(())
}

fn version(db: &Connection, choice: &str) -> Result<i64> {
    sql::number(
        db,
        "SELECT value FROM options WHERE capability='other_sessions' AND choice=?",
        &[Value::from(choice)],
    )
}

fn put(db: &Connection, choice: &str, value: i64) -> Result<()> {
    sql::exec(
        db,
        "INSERT OR REPLACE INTO options(capability,choice,value) VALUES ('other_sessions',?,?)",
        &[Value::from(choice), Value::from(value)],
    )?;
    Ok(())
}

const MISS: &str = "host:miss";

impl AdvancedState {
    pub fn discard_old_attempt(&self, choice: &str) -> Result<()> {
        if self.read(|db| match db {
            Some(db) => Ok(version(db, choice)? != 0),
            None => Ok(false),
        })? {
            self.host_end(choice, "", None, &Value::Null, false)?;
        }
        Ok(())
    }

    pub fn host_waiting(&self, sdk: Option<i64>, thread: &str, origin: bool) -> Result<bool> {
        self.read(|db| {
            let Some(db) = db else { return Ok(false) };
            if sdk.is_none() && !origin {
                return Ok(version(db, thread)? != 0);
            }
            let sdk = sdk.unwrap_or(1);
            sql::exists(
                db,
                "SELECT 1 FROM options WHERE capability='other_sessions' AND
                 (choice='host:miss' OR choice GLOB 'host:miss:*') AND
                 (?=1 OR value=1 OR value=?)",
                &[Value::from(sdk), Value::from(sdk)],
            )
        })
    }

    /// Older watchers left one private option per interruption, consumed
    /// once. A new claim never inherits it. Preserve the old single miss too.
    pub fn host_end(
        &self,
        choice: &str,
        thread: &str,
        bound: Option<i64>,
        submitted: &Value,
        missed: bool,
    ) -> Result<bool> {
        self.transaction(false, |db| {
            let Some(db) = db else { return Ok(false) };
            let legacy = version(db, choice)?;
            let sdk = bound.unwrap_or(legacy);
            if sdk != 0 && missed && (bound.is_none() || still_armed(db, submitted)?) {
                let first = version(db, MISS)?;
                let choice = if first == 0 || first == sdk {
                    MISS.to_owned()
                } else {
                    format!("{MISS}:{sdk}")
                };
                if version(db, &choice)? != sdk {
                    put(db, &choice, sdk)?;
                }
                if version(db, thread)? != sdk {
                    put(db, thread, sdk)?;
                }
            }
            if legacy != 0 {
                sql::exec(
                    db,
                    "DELETE FROM options WHERE capability='other_sessions' AND choice=?",
                    &[Value::from(choice)],
                )?;
            }
            Ok(sdk != 0)
        })
    }
}

fn still_armed(db: &Connection, submitted: &Value) -> Result<bool> {
    sql::exists(
        db,
        "SELECT 1 FROM arming WHERE capability='other_sessions' AND state <> 'off' AND since<=?",
        std::slice::from_ref(submitted),
    )
}
