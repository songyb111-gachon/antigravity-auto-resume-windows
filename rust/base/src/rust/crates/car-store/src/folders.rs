//! A Codex home that changed its part: the folder of the default home became one of the others in Settings, or back.
//!
//! The default home's records start with an empty `home_key` and the ids v0.6.26 and v0.6.28 make. Their folder is kept
//! in the same transaction, in receipts for a single home and in state once roles matter. For earlier readers the
//! store also notes the default folder and when it changed in `default-home.txt`, one line per change, `<since> <key>`. A record those lines
//! would give to another folder, as one made after the clock went back, has a line of its own, `record:<id> <key>`. No
//! path is in it.
pub(crate) mod owners;
mod single;
pub(crate) use single::Unwritten;

use std::path::PathBuf;

use car_machine::domain::states::RecordState;
use car_machine::json::Value;
use rusqlite::Connection;

use crate::Store;
use crate::errors::{Error, Result};
use crate::journal::{Event, event};
use crate::machine::{ids, vocab::WAITING};
use crate::records::Register;
use crate::validate::now as check_now;
use crate::value::{Row, execute, first, get, marks, string, text, text_of, truthy, words};

const FILE: &str = include!("../../car-brand/src/product.in").default_home;
const KEPT: usize = 50;
const OWNERS: usize = 200;

#[derive(Default)]
struct Defaults {
    changes: Vec<(f64, String)>,
    owners: Vec<(String, String)>,
}

impl Defaults {
    fn at(&self, detected: &Value) -> Option<&str> {
        let at = car_machine::pyval::Num::of(detected)?.as_f64();
        let then = self.changes.iter().rev().find(|(since, _)| *since <= at);
        then.or(self.changes.first()).map(|(_, key)| key.as_str())
    }
}

impl Store {
    fn default_homes(&self) -> Result<(PathBuf, Defaults)> {
        Self::read_homes(self.state_dir.join(FILE), &*self.links)
    }

    fn read_homes(path: PathBuf, links: &dyn crate::session::Links) -> Result<(PathBuf, Defaults)> {
        if links.is_name_surrogate(&path) {
            return Err(Error::store("State paths must not be symbolic links"));
        }
        let said = match car_machine::pyfile::read(&path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return Err(Error::store("Cannot read which home was the default")),
        };
        let mut homes = Defaults::default();
        // Unknown formats belong to a later version. Leave the entire file alone.
        let unknown = || Error::store("A later version noted the default home");
        for line in said.lines().filter(|line| !line.trim().is_empty()) {
            let (tag, key) = line
                .split_once(' ')
                .filter(|(_, key)| ids::is_digest_text(key))
                .ok_or_else(unknown)?;
            if let Some(id) = tag
                .strip_prefix("record:")
                .filter(|id| ids::is_digest_text(id))
            {
                homes.owners.push((id.to_owned(), key.to_owned()));
            } else {
                let since = tag
                    .parse::<f64>()
                    .ok()
                    .filter(|at| at.is_finite())
                    .ok_or_else(unknown)?;
                homes.changes.push((since, key.to_owned()));
            }
        }
        Ok((path, homes))
    }

    /// Leave the old reader's bounded exceptions for a returning watcher.
    /// An additional home already carries its proof in home_key. Never
    /// displace another record's proof or rely on the clock to infer one.
    pub(crate) fn keep_waiting_homes(
        state: &std::path::Path,
        links: &dyn crate::session::Links,
        db: &Connection,
    ) -> Result<()> {
        let (path, mut homes) = Self::read_homes(state.join(FILE), links)?;
        let room = OWNERS.saturating_sub(homes.changes.len() + homes.owners.len());
        if room == 0
            || links.is_name_surrogate(&path.with_extension(format!("{}.tmp", std::process::id())))
        {
            return Ok(());
        }
        let (clause, waiting) = crate::downgrade::possible_waits();
        let query = format!("SELECT interruption_id,folder FROM interruptions JOIN record_folders
            USING(interruption_id) WHERE home_key='' AND {clause} ORDER BY detected_at DESC LIMIT {OWNERS}");
        let before = homes.owners.len();
        for pair in crate::value::tuples(db, &query, &waiting)? {
            if homes.owners.len() - before == room {
                break;
            }
            if let (Some(id), Some(key)) = (text(&pair[0]), text(&pair[1]))
                && ids::is_digest_text(id)
                && ids::is_digest_text(key)
                && !homes.owners.iter().any(|(known, _)| known == id)
            {
                homes.owners.push((id.to_owned(), key.to_owned()));
            }
        }
        if homes.owners.len() != before {
            Self::write_homes(path, homes)?;
        }
        Ok(())
    }

    /// The record `id`, made at `detected`, is the folder's of `key`. Written only where the lines of the changes say
    /// otherwise, so that the file does not grow with the history.
    pub(crate) fn note_record_home(&self, id: &str, detected: &Value, key: &str) -> Result<()> {
        let (path, mut homes) = self.default_homes()?;
        if !ids::is_digest_text(key) || homes.at(detected).is_none_or(|known| known == key) {
            return Ok(());
        }
        homes.owners.push((id.to_owned(), key.to_owned()));
        Self::write_homes(path, homes)
    }

    /// The default home is the folder of `key` from now on. Written only where that is news; the first line stands for
    /// every record from before there was one.
    pub fn note_default_home(&self, key: &str) -> Result<()> {
        let (path, mut homes) = self.default_homes()?;
        let lines = &mut homes.changes;
        if !ids::is_digest_text(key) || lines.last().is_some_and(|(_, last)| last == key) {
            return Ok(());
        }
        let mut since = 0.0;
        if let Some((last, _)) = lines.last() {
            // After every record there is, though the clock has gone back since: they are the folder's before.
            let made = self.read(|connection| {
                let newest = "SELECT max(detected_at) FROM interruptions WHERE home_key=''";
                Ok(first(connection, newest, &[])?)
            })?;
            let made = made.and_then(|row| car_machine::pyval::Num::of(&row[0]));
            let made = made.map_or(0.0, |at| at.as_f64().next_up());
            since = last.max((self.clock)()).max(made);
        }
        lines.push((since, key.to_owned()));
        Self::write_homes(path, homes)
    }

    fn write_homes(path: PathBuf, homes: Defaults) -> Result<()> {
        let (lines, owners) = (homes.changes, homes.owners);
        let from = lines.len().saturating_sub(KEPT);
        let own = owners.len().saturating_sub(OWNERS - (lines.len() - from));
        let lines = lines[from..].iter();
        let owners = owners[own..].iter();
        let said: String = lines
            .map(|(since, key)| format!("{since} {key}\n"))
            .chain(owners.map(|(id, key)| format!("record:{id} {key}\n")))
            .collect();
        let failed = |_| Error::store("Cannot keep which home is the default");
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        car_machine::pyfile::write(&temp, said).map_err(failed)?;
        car_machine::pyfile::replace(&temp, &path).map_err(|error| {
            let _ = std::fs::remove_file(&temp);
            failed(error)
        })
    }

    /// `home_keys()`: the other Codex homes records waiting now are of, sorted.
    pub fn home_keys(&self) -> Result<Vec<Value>> {
        let waiting = words(WAITING);
        let found = self.read(|connection| {
            let listed = if owners::exists(connection)? {
                "AND NOT EXISTS (SELECT 1 FROM record_folders f WHERE f.interruption_id=interruptions.interruption_id AND f.listed=0)"
            } else {
                ""
            };
            Ok(crate::value::tuples(
                connection,
                &format!("SELECT DISTINCT home_key FROM interruptions WHERE home_key<>'' AND state IN ({}) {listed}", marks(waiting.len())),
                &waiting,
            )?)
        })?;
        Ok(crate::policy::sorted_set(
            found.into_iter().map(|mut row| row.remove(0)).collect(),
        ))
    }

    /// `cancel_home(home_key, now, reason)`: how many of that home's waiting records were cancelled.
    pub fn cancel_home(&self, home_key: &str, now: f64, reason: &str) -> Result<i64> {
        check_now(now)?;
        if home_key.is_empty() {
            return Err(Error::store("The default Codex home is never removed"));
        }
        let waiting = words(WAITING);
        self.transaction(|connection| {
            let mut parameters = vec![string(home_key)];
            parameters.extend(waiting.iter().cloned());
            let found = self.records(connection, &format!(" WHERE home_key=? AND state IN ({})", marks(waiting.len())), &parameters)?;
            for row in &found {
                execute(
                    connection,
                    "UPDATE interruptions SET state='cancelled', cancel_requested=1, last_error=?, outcome_at=? WHERE interruption_id=?",
                    &[string(reason), Value::Float(now), get(row, "interruption_id").clone()],
                )?;
                event(connection, now, "state", Event {
                    record: Some(row),
                    from_state: text_of(row, "state"),
                    to_state: Some(RecordState::Cancelled.as_str()),
                    reason: string(reason),
                    ..Event::default()
                })?;
            }
            Ok(found.len() as i64)
        })
    }

    /// Whether the failure of `row`, which has no record of its id, is one the store knows already: the same turn under
    /// another identity (journaled), or the same folder's under the part it had before.
    pub(crate) fn known_otherwise(
        &self,
        connection: &Connection,
        now: f64,
        row: &Row,
        options: &Register,
        step: bool,
    ) -> Result<bool> {
        let (thread, turn) = (get(row, "thread_id"), get(row, "turn_id"));
        let home = &options.home_key;
        let drift = first(
            connection,
            "SELECT interruption_id FROM interruptions WHERE thread_id=? AND turn_id=? AND home_key=? AND interruption_id<>? LIMIT 1",
            &[
                thread.clone(),
                turn.clone(),
                home.clone(),
                get(row, "interruption_id").clone(),
            ],
        )?;
        if let Some(drift) = drift
            && !step
        {
            let other = self.row(connection, text(&drift[0]).unwrap_or_default())?;
            let folder = text(home)
                .filter(|key| !key.is_empty())
                .unwrap_or(&options.folder);
            if let Some(previous) = &other
                && ["started_at", "completed_at", "ordinal"]
                    .iter()
                    .all(|field| crate::value::py_eq(get(row, field), get(previous, field)))
                && owners::exists(connection)?
                && owners::owner(connection, text(&drift[0]).unwrap_or_default())?.as_deref()
                    == Some(folder)
                && car_machine::domain::ids::interruption_id(
                    thread,
                    turn,
                    get(row, "completed_at"),
                    get(row, "ordinal"),
                    &string(if *home == string("") { folder } else { "" }),
                )
                .as_deref()
                .ok()
                    == text(&drift[0])
            {
                // A removal ended only the extra home's wait. An older
                // reader can also have closed a wait on seeing just the id
                // of the other role. The same local failure is current again.
                let removed = *home == string("")
                    && text_of(previous, "state") == Some("cancelled")
                    && text_of(previous, "last_error") == Some("home_removed");
                let closed = text_of(previous, "state") == Some("superseded")
                    && text_of(previous, "last_error") == Some("latest_turn_changed")
                    && !truthy(get(previous, "cancel_requested"))
                    && !truthy(get(previous, "attempt_count"));
                if (removed || closed) && matches!(get(previous, "submitted_at"), Value::Null) {
                    execute(
                        connection,
                        "UPDATE interruptions SET state=?, last_error=NULL,
                        outcome_at=NULL, cancel_requested=0 WHERE interruption_id=?",
                        &[string(&options.state), drift[0].clone()],
                    )?;
                }
                return Ok(true);
            }
            let said = Event {
                record: other.as_ref(),
                ..Event::default()
            };
            event(connection, now, "identity_drift", said)?;
            return Ok(true);
        }
        let others = self.records(
            connection,
            " WHERE thread_id=? AND turn_id=? AND home_key<>? AND (home_key='' OR ?='')",
            &[thread.clone(), turn.clone(), home.clone(), home.clone()],
        )?;
        for other in &others {
            let same = if *home == string("") {
                decided(other) && text_of(other, "home_key") == Some(options.folder.as_str())
            } else {
                // A past watcher may have made this row while a different
                // default was in force. Dates cannot prove or disprove that.
                // Do not start a second recovery for an ambiguous turn.
                self.record_owner(connection, other)?
                    .is_none_or(|key| *home == string(&key) && decided(other))
            };
            if same {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Candidate markers across roles, filtered by the engine's folder before use.
    pub fn claimed_on_thread(&self, thread_id: &str) -> Result<Vec<Row>> {
        crate::validate::uuid_text(thread_id, "thread_id")?;
        self.read(|connection| {
            self.records(
                connection,
                " WHERE thread_id=? AND (last_claim_at IS NOT NULL OR submitted_at IS NOT NULL OR legacy=1) ORDER BY detected_at",
                &[string(thread_id)],
            )
        })
    }

    /// A marker on a claimed parent still identifies its original folder.
    pub fn default_owner(&self, row: &Row) -> Option<String> {
        self.checked_owner(row).ok().flatten()
    }

    /// A busy receipt is not evidence that the pending words lack an owner.
    pub fn checked_owner(&self, row: &Row) -> Result<Option<String>> {
        self.read(|db| self.record_owner(db, row))
    }

    fn record_owner(&self, connection: &Connection, row: &Row) -> Result<Option<String>> {
        let id = text_of(row, "interruption_id").unwrap_or_default();
        let proven = if owners::exists(connection)? {
            owners::owner(connection, id)?
        } else {
            self.single_owner(row)?
        };
        if let Some(key) = proven {
            return Ok(Some(key));
        }
        Ok(self.default_homes().ok().and_then(|(_, homes)| {
            homes
                .owners
                .into_iter()
                .rev()
                .find(|(known, _)| known == id)
                .map(|(_, key)| key)
        }))
    }
}

/// Whether a record says more of its failure than that it waited: a person's cancel, a send, an end. One that only
/// waited, was cancelled because its home left Settings, or was closed by an engine that reads another folder decides
/// nothing: the folder's engine of now takes the failure up, as in v0.6.28.
fn decided(row: &Row) -> bool {
    let why = text_of(row, "last_error");
    match text_of(row, "state").and_then(RecordState::parse) {
        Some(state) if state.is_waiting() => false,
        Some(RecordState::Cancelled) => why != Some("home_removed"),
        Some(RecordState::Superseded) => why != Some("latest_turn_changed"),
        _ => true,
    }
}

// Optional restart hints in the receipts database, independent of the state schema.
impl Store {
    pub const WATCHED_LIMIT: usize = 16;

    pub fn remember_folder(&self, key: &str, path: &str) -> Result<()> {
        self.write_folders([(key, path, false)], false)
    }

    /// The watcher owns the list. Commit the paths and the confirmed removals
    /// together, including the removal of a path whose last item settled.
    pub fn save_watched_folders<'a>(
        &self,
        folders: impl IntoIterator<Item = (&'a str, &'a str, bool)>,
    ) -> Result<()> {
        self.write_folders(folders, true)
    }

    fn write_folders<'a>(
        &self,
        folders: impl IntoIterator<Item = (&'a str, &'a str, bool)>,
        replace: bool,
    ) -> Result<()> {
        let mut db =
            crate::session::connect_with_timeout(&self.receipts()?, std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS watched_folders (
            key TEXT PRIMARY KEY, path TEXT NOT NULL, removing INTEGER NOT NULL DEFAULT 0)",
        )?;
        if !has_removals(&tx)? {
            tx.execute_batch(
                "ALTER TABLE watched_folders ADD COLUMN removing INTEGER NOT NULL DEFAULT 0",
            )?;
        }
        if replace {
            tx.execute("DELETE FROM watched_folders", [])?;
        }
        for (key, path, removing) in folders.into_iter().take(Self::WATCHED_LIMIT) {
            tx.execute(
                "INSERT OR REPLACE INTO watched_folders(key,path,removing) VALUES (?,?,?)",
                rusqlite::params![key, path, removing],
            )?;
        }
        tx.execute("DELETE FROM watched_folders WHERE rowid IN
            (SELECT rowid FROM watched_folders ORDER BY removing DESC,rowid DESC LIMIT -1 OFFSET ?)",
            [Self::WATCHED_LIMIT as i64])?;
        tx.commit()?;
        Ok(())
    }

    pub fn watched_folders(&self) -> Result<Vec<(String, String, bool)>> {
        let path = self.receipts()?;
        if !path
            .try_exists()
            .map_err(|e| Error::Python("OSError", e.to_string()))?
        {
            return Ok(vec![]);
        }
        let db = crate::session::connect_with_timeout(&path, std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        if first(
            &db,
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name='watched_folders'",
            &[],
        )?
        .is_none()
        {
            return Ok(vec![]);
        }
        // Older receipts remember the path but do not prove a removal.
        let flag = if has_removals(&db)? { "removing" } else { "0" };
        let mut query = db.prepare(&format!(
            "SELECT key,path,{flag} FROM watched_folders
            WHERE length(key)=64 AND length(path)<=260 ORDER BY rowid DESC LIMIT ?"
        ))?;
        Ok(query
            .query_map([Self::WATCHED_LIMIT as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}

fn has_removals(db: &Connection) -> rusqlite::Result<bool> {
    Ok(db
        .prepare("SELECT * FROM watched_folders LIMIT 0")?
        .column_index("removing")
        .is_ok())
}
