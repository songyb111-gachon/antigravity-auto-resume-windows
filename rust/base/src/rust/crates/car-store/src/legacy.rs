//! The state as an older release wrote it, opened without changing its schema (store/legacy.py).
//!
//! Opened as Python opens it: `timeout=10`, no transaction but its own, `trusted_schema=OFF` - and nothing
//! else, so `foreign_keys` is set OFF here, which is Python's sqlite3 default and not the bundled SQLite's.
//! Every call, a read too, is one `BEGIN IMMEDIATE` transaction.

use std::path::{Path, PathBuf};

use car_machine::json::Value;
use rusqlite::Connection;

use crate::errors::{Error, Result};
use crate::machine::vocab::{STATES, TERMINAL, V2_STATES};
use crate::schema::{TABLES_V2, TABLES_V3, TABLES_V4, table_set, tables};
use crate::session::{Links, begin, connect, read_settings};
use crate::tx::Begin;
use crate::validate::{now as check_now, uuid_text};
use crate::value::{Row, execute, first, int, integer, marks, string, tuples, words};

/// A state an older watcher still owns - schema 1 or 2 (v0.5), 3 (v0.6.0 to v0.6.10) or 4 (v0.6.11 to
/// v0.6.15) - opened without changing it (`LegacyStore`).
pub struct LegacyStore {
    pub path: PathBuf,
    pub version: i64,
    connection: Option<Connection>,
    states: Vec<&'static str>,
    terminal: Vec<&'static str>,
}

impl LegacyStore {
    /// `LegacyStore(state_dir)`.
    pub fn open(state_dir: &Path, links: &dyn Links) -> Result<LegacyStore> {
        let path = state_dir.join(include!("../../car-brand/src/product.in").database);
        let unreadable = || Error::store("Cannot open valid auto-resume state");
        if links.is_symlink(state_dir) || links.is_symlink(&path) || !path.is_file() {
            return Err(unreadable());
        }
        let opened =
            (|| -> rusqlite::Result<(Connection, i64, std::collections::BTreeSet<String>)> {
                let connection = connect(&path)?;
                execute(&connection, "PRAGMA trusted_schema=OFF", &[])?;
                execute(&connection, "PRAGMA foreign_keys=OFF", &[])?;
                let version = integer(&connection, "PRAGMA user_version", &[])?;
                let found = tables(&connection)?;
                Ok((connection, version, found))
            })();
        let (connection, version, found) = opened.map_err(|_| unreadable())?;
        let known = [
            (1, TABLES_V2),
            (2, TABLES_V2),
            (3, TABLES_V3),
            (4, TABLES_V4),
        ];
        if !known
            .iter()
            .any(|(v, names)| *v == version && table_set(names) == found)
        {
            return Err(Error::store("Not a state an older watcher owns"));
        }
        let states: Vec<&'static str> = if version < 3 {
            V2_STATES.to_vec()
        } else {
            STATES.to_vec()
        };
        let terminal = states
            .iter()
            .copied()
            .filter(|state| TERMINAL.contains(state))
            .collect();
        Ok(LegacyStore {
            path,
            version,
            connection: Some(connection),
            states,
            terminal,
        })
    }

    /// `close()`.
    pub fn close(&mut self) {
        self.connection = None;
    }

    fn transaction<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let connection = self.connection.as_ref().ok_or_else(|| {
            Error::Python(
                "AttributeError",
                "'NoneType' object has no attribute 'execute'".into(),
            )
        })?;
        begin(connection, Begin::Immediate, body)
    }

    /// One PRAGMA's value on this store's connection, read only (as [`Store::pragma`](crate::Store::pragma)).
    pub fn pragma(&self, name: &str) -> Result<Value> {
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        {
            return Err(Error::Python("ValueError", "not a PRAGMA name".into()));
        }
        let connection = self
            .connection
            .as_ref()
            .ok_or_else(|| Error::store("Store is closed"))?;
        Ok(crate::value::scalar(
            connection,
            &format!("PRAGMA {name}"),
            &[],
        )?)
    }

    /// `settings()`.
    pub fn settings(&self) -> Result<Row> {
        self.transaction(read_settings)
    }

    /// Serialize the last check before a watcher start with Pause. Observe only still needs its watcher.
    pub fn start_if_enabled<T>(&self, start: impl FnOnce() -> T) -> Result<Option<T>> {
        self.transaction(|connection| {
            let settings = read_settings(connection)?;
            Ok(matches!(settings.get("enabled"), Some(Value::Bool(true))).then(start))
        })
    }

    /// `set_enabled(enabled, now)`.
    pub fn set_enabled(&self, enabled: bool, now: f64) -> Result<()> {
        check_now(now)?;
        self.transaction(|connection| {
            // `row[0]` of no row is Python's TypeError, which the transaction rolls back and lets through.
            let row = first(
                connection,
                "SELECT enabled, armed_at FROM settings WHERE singleton=1",
                &[],
            )?
            .ok_or_else(|| {
                Error::Python("TypeError", "'NoneType' object is not subscriptable".into())
            })?;
            let was = row.first().is_some_and(crate::value::truthy);
            let armed = if enabled && !was {
                Value::Float(now)
            } else {
                row.get(1).cloned().unwrap_or(Value::Null)
            };
            execute(
                connection,
                "UPDATE settings SET enabled=?, armed_at=? WHERE singleton=1",
                &[int(i64::from(enabled)), armed],
            )?;
            Ok(())
        })
    }

    /// `thread_enabled(thread_id)`.
    pub fn thread_enabled(&self, thread_id: &str) -> Result<bool> {
        uuid_text(thread_id, "thread_id")?;
        let row = self.transaction(|connection| {
            Ok(first(
                connection,
                "SELECT enabled FROM threads WHERE thread_id=?",
                &[string(thread_id)],
            )?)
        })?;
        Ok(row.is_none_or(|row| crate::value::truthy(&row[0])))
    }

    /// `set_thread_enabled(thread_id, enabled)`.
    pub fn set_thread_enabled(&self, thread_id: &str, enabled: bool) -> Result<()> {
        uuid_text(thread_id, "thread_id")?;
        self.transaction(|connection| {
            execute(
                connection,
                "INSERT INTO threads (thread_id, enabled) VALUES (?,?) ON CONFLICT(thread_id) DO UPDATE SET enabled=excluded.enabled",
                &[string(thread_id), int(i64::from(enabled))],
            )?;
            Ok(())
        })
    }

    /// One recovery stopped, the conversation's switch and its other recoveries left as they are (A28): from schema 3 the
    /// record's whole chain, a finished one marked so that nothing starts from it again, as those releases' own
    /// `cancel_interruption` does. The conversation, and whether anything was stopped; None for no such record.
    pub fn cancel_interruption(
        &self,
        interruption_id: &str,
        now: f64,
    ) -> Result<Option<(String, bool)>> {
        Ok(self
            .cancel_for_notice(interruption_id, now)?
            .map(|(thread, changed, _)| (thread, changed)))
    }

    /// Thread, whether anything changed, and whether a submitted recovery
    /// could only be asked to stop. Both counts belong to the same transaction.
    pub fn cancel_for_notice(
        &self,
        interruption_id: &str,
        now: f64,
    ) -> Result<Option<(String, bool, bool)>> {
        check_now(now)?;
        let finished = words(&self.terminal);
        let (these, reason) = if self.version >= 3 {
            (
                "chain_origin_id=(SELECT chain_origin_id FROM interruptions WHERE interruption_id=?)",
                ", last_error='user_cancelled'",
            )
        } else {
            ("interruption_id=?", "")
        };
        self.transaction(|connection| {
            let key = string(interruption_id);
            let row = first(
                connection,
                "SELECT thread_id FROM interruptions WHERE interruption_id=?",
                std::slice::from_ref(&key),
            )?;
            let Some(thread) = row.and_then(|mut row| row.remove(0).into_text().ok()) else {
                return Ok(None);
            };
            let mut waiting = vec![Value::Float(now), key.clone()];
            waiting.extend(finished.iter().cloned());
            let cancelled = execute(
                connection,
                &format!(
                    "UPDATE interruptions SET state='cancelled', cancel_requested=1{reason}, next_retry_at=? WHERE {these} AND submitted_at IS NULL AND state NOT IN ({})",
                    marks(finished.len())
                ),
                &waiting,
            )?;
            // From schema 3 an uncertain submission, which may still be in Codex's queue, is taken back on this mark.
            let mut sent = vec![key.clone()];
            sent.extend(finished.iter().filter(|state| {
                self.version < 3 || **state != string("submission_unknown")
            }).cloned());
            let asked = execute(
                connection,
                &format!(
                    "UPDATE interruptions SET cancel_requested=1 WHERE {these} AND cancel_requested=0 AND state NOT IN ({})",
                    marks(sent.len() - 1)
                ),
                &sent,
            )?;
            if self.version >= 3 {
                execute(
                    connection,
                    &format!("UPDATE interruptions SET cancel_requested=1 WHERE {these}"),
                    &[key],
                )?;
            }
            let thread = String::from_utf8_lossy(thread.as_bytes()).into_owned();
            Ok(Some((thread, cancelled + asked > 0, asked > 0)))
        })
    }

    /// `cancel_thread(thread_id, now)`: v0.5's cancel, exactly.
    pub fn cancel_thread(&self, thread_id: &str, now: f64) -> Result<()> {
        uuid_text(thread_id, "thread_id")?;
        check_now(now)?;
        let terminal = words(&self.terminal);
        let reason = if self.version >= 3 {
            ", last_error='user_cancelled'"
        } else {
            ""
        };
        self.transaction(|connection| {
            execute(
                connection,
                "INSERT INTO threads (thread_id, enabled) VALUES (?,0) ON CONFLICT(thread_id) DO UPDATE SET enabled=0",
                &[string(thread_id)],
            )?;
            let mut parameters = vec![string(thread_id)];
            parameters.extend(terminal.iter().cloned());
            execute(
                connection,
                &format!(
                    "UPDATE interruptions SET cancel_requested=1 WHERE thread_id=? AND submitted_at IS NOT NULL AND state NOT IN ({})",
                    marks(terminal.len())
                ),
                &parameters,
            )?;
            let mut parameters = vec![Value::Float(now), string(thread_id)];
            parameters.extend(terminal.iter().cloned());
            execute(
                connection,
                &format!(
                    "UPDATE interruptions SET state='cancelled', cancel_requested=1{reason}, next_retry_at=? WHERE thread_id=? AND submitted_at IS NULL AND state NOT IN ({})",
                    marks(terminal.len())
                ),
                &parameters,
            )?;
            Ok(())
        })
    }

    /// `status_counts()`: by the states that older watcher knows.
    pub fn status_counts(&self) -> Result<Row> {
        let found = self.transaction(|connection| {
            Ok(tuples(
                connection,
                "SELECT state, count(*) FROM interruptions GROUP BY state",
                &[],
            )?)
        })?;
        let mut counts = Row::new();
        for row in found {
            if let Value::Str(state) = &row[0]
                && crate::value::is_in(&row[0], &self.states)
            {
                counts.insert(state.clone(), row[1].clone());
            }
        }
        Ok(counts)
    }

    /// `thread_of(interruption_id)`.
    pub fn thread_of(&self, interruption_id: &str) -> Result<Value> {
        let row = self.transaction(|connection| {
            Ok(first(
                connection,
                "SELECT thread_id FROM interruptions WHERE interruption_id=?",
                &[string(interruption_id)],
            )?)
        })?;
        Ok(row.map_or(Value::Null, |mut row| row.remove(0)))
    }

    /// `disabled_threads()`, sorted.
    pub fn disabled_threads(&self) -> Result<Vec<Value>> {
        let found = self.transaction(|connection| {
            Ok(tuples(
                connection,
                "SELECT thread_id FROM threads WHERE enabled=0",
                &[],
            )?)
        })?;
        Ok(crate::policy::sorted_set(
            found.into_iter().map(|mut row| row.remove(0)).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v0.5's schema knows no chain: a cancel stops the one record it names, waiting or sent, and a finished one not at all.
    #[test]
    fn a_v05_state_has_one_recovery_cancelled_and_the_others_left() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE threads (thread_id TEXT PRIMARY KEY, enabled INTEGER NOT NULL);
                 CREATE TABLE interruptions (interruption_id TEXT PRIMARY KEY, thread_id TEXT, state TEXT,
                     submitted_at REAL, cancel_requested INTEGER NOT NULL DEFAULT 0, next_retry_at REAL);
                 INSERT INTO interruptions (interruption_id, thread_id, state, submitted_at) VALUES
                     ('done', 't', 'resumed', 1.0), ('sent', 't', 'queued', 1.0),
                     ('one', 't', 'waiting_reset', NULL), ('other', 't', 'waiting_reset', NULL);",
            )
            .unwrap();
        let store = LegacyStore {
            path: PathBuf::new(),
            version: 2,
            connection: Some(connection),
            states: V2_STATES.to_vec(),
            terminal: V2_STATES
                .iter()
                .copied()
                .filter(|state| TERMINAL.contains(state))
                .collect(),
        };
        let cancel = |key: &str| store.cancel_interruption(key, 5.0).unwrap();
        let thread = |stopped: bool| Some(("t".to_owned(), stopped));
        assert_eq!(cancel("done"), thread(false));
        assert_eq!(cancel("sent"), thread(true));
        assert_eq!(cancel("one"), thread(true));
        assert_eq!(cancel("one"), thread(false));
        assert_eq!(cancel("nobody"), None);
        let connection = store.connection.as_ref().unwrap();
        let mut left = connection
            .prepare(
                "SELECT interruption_id, state, cancel_requested FROM interruptions ORDER BY 1",
            )
            .unwrap();
        let left: Vec<(String, String, i64)> = left
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        let row = |key: &str, state: &str, asked| (key.to_owned(), state.to_owned(), asked);
        assert_eq!(
            left,
            [
                row("done", "resumed", 0),
                row("one", "cancelled", 1),
                row("other", "waiting_reset", 0),
                row("sent", "queued", 1),
            ]
        );
        let switched: i64 = connection
            .query_row("SELECT count(*) FROM threads", [], |row| row.get(0))
            .unwrap();
        assert_eq!(switched, 0, "the conversation is not switched off");
    }
}
