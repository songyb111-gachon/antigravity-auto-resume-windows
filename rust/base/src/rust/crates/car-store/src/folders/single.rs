//! Evidence for records made while the default home was the only one.
//! Never infer a legacy record's owner from a date range or from the first
//! home to open a restored state file.
use super::*;
use crate::value::number;
use rusqlite::{OptionalExtension, params};

// Only failed writes, retried at the next settings check. Keep the same
// bound as the exceptions in the earlier reader's text file.
pub(crate) type Unwritten = std::cell::RefCell<std::collections::VecDeque<(String, f64, String)>>;

const TABLE: &str = "default_records (
    id TEXT PRIMARY KEY, detected REAL NOT NULL, folder TEXT NOT NULL
)";

// Column names alone do not establish uniqueness. Never read a first
// match from, or replace rows in, an unknown version of this table.
fn our_table(db: &Connection, catalog: &str) -> Result<bool> {
    let sql = format!(
        "SELECT 1 FROM {catalog}.sqlite_master
        WHERE type='table' AND name='default_records' AND sql=?"
    );
    Ok(first(db, &sql, &[string(&format!("CREATE TABLE {TABLE}"))])?.is_some())
}

fn ensure_table(db: &Connection) -> Result<()> {
    db.execute_batch(&format!("CREATE TABLE IF NOT EXISTS receipts.{TABLE}"))?;
    if !our_table(db, "receipts")? {
        return Err(Error::store("Unsupported or malformed state schema"));
    }
    Ok(())
}

const MATCH: &str = "SELECT 1 FROM interruptions
    WHERE interruption_id=? AND detected_at=? AND home_key=''";

// One receipt per interruption. A restored file can reuse an id, so
// match the detection instant as well, both here and on every read.
const REMEMBER: &str = "INSERT OR REPLACE INTO receipts.default_records(id,detected,folder)
    SELECT interruption_id,detected_at,?3 FROM interruptions
    WHERE interruption_id=?1 AND detected_at=?2 AND home_key=''";

fn proof(row: &rusqlite::Row<'_>) -> Option<(String, f64, String)> {
    let key = row.get::<_, String>(2).ok()?;
    if !ids::is_digest_text(&key) {
        return None;
    }
    Some((row.get(0).ok()?, row.get(1).ok()?, key))
}

impl Store {
    fn with_single_receipts<T>(&self, write: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let path = self.receipts()?;
        if !path.exists() {
            crate::session::connect_with_timeout(&path, std::time::Duration::ZERO)?;
        }
        self.with_attached_receipts(&path, write)
    }

    /// No disk access on the ordinary path. The watcher spaces failed
    /// retries out and has the in-memory proof in the meantime.
    pub fn retry_folder_receipts(&self) -> Result<()> {
        if self.unwritten_owners.borrow().is_empty() {
            return Ok(());
        }
        if !owners::exists(self.open_connection()?)? {
            self.with_single_receipts(|db| {
                ensure_table(db)?;
                let mut remember = db.prepare(REMEMBER)?;
                for (id, at, owner) in self.unwritten_owners.borrow().iter() {
                    remember.execute(params![id, at, owner])?;
                }
                Ok(())
            })?;
        }
        self.unwritten_owners.borrow_mut().clear();
        Ok(())
    }

    /// As for usage requests, commit both files or neither. If the optional
    /// database is unavailable, the same registration still works on its own.
    pub(crate) fn register_in_folder(
        &self,
        folder: Option<&str>,
        id: &str,
        now: f64,
        write: impl Fn(&Connection) -> Result<bool>,
    ) -> Result<bool> {
        let Some(folder) = folder else {
            return self.transaction(write);
        };
        let register = |db: &Connection, attached: bool| -> Result<bool> {
            if !write(db)? {
                return Ok(false);
            }
            if owners::exists(db)? {
                db.execute(
                    "INSERT INTO record_folders(interruption_id,folder) VALUES (?,?)",
                    [id, folder],
                )?;
            } else if attached {
                ensure_table(db)?;
                db.execute(REMEMBER, params![id, now, folder])?;
            }
            Ok(true)
        };
        if owners::exists(self.open_connection()?)? {
            return self.transaction(|db| register(db, false));
        }
        if let Ok(added) = self.with_single_receipts(|db| register(db, true)) {
            return Ok(added);
        }
        let added = self.transaction(|db| register(db, false))?;
        if added {
            let mut pending = self.unwritten_owners.borrow_mut();
            if pending.len() >= OWNERS {
                pending.pop_front();
            }
            pending.push_back((id.to_owned(), now, folder.to_owned()));
        }
        Ok(added)
    }

    pub(super) fn single_receipts(&self) -> Result<Option<Connection>> {
        // A transient lock must not permanently decide a role change. The
        // engine binds again before its next look. Missing or damaged
        // receipts leave old rows unproved, just like an earlier writer.
        match self.open_single_receipts() {
            Err(e) if e.is_busy() => Err(e),
            read => Ok(read.ok().flatten()),
        }
    }

    fn open_single_receipts(&self) -> Result<Option<Connection>> {
        let path = self.receipts()?;
        if !path.exists() {
            return Ok(None);
        }
        let db = Connection::open_with_flags(
            car_machine::pyfile::extended(&path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
        Ok(our_table(&db, "main")?.then_some(db))
    }

    pub(super) fn single_owner(&self, row: &Row) -> Result<Option<String>> {
        let (Some(id), Some(detected)) = (
            text_of(row, "interruption_id"),
            number(get(row, "detected_at")),
        ) else {
            return Ok(None);
        };
        if let Some((_, _, key)) = self
            .unwritten_owners
            .borrow()
            .iter()
            .rev()
            .find(|(i, t, _)| i == id && *t == detected)
        {
            return Ok(Some(key.clone()));
        }
        let Some(db) = self.single_receipts()? else {
            return Ok(None);
        };
        Ok(db
            .query_row(
                "SELECT folder FROM default_records WHERE id=? AND detected=?",
                params![id, detected],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .filter(|key| ids::is_digest_text(key)))
    }

    /// Check once per engine. An extra already in state may be today's
    /// default, even if a previous version never kept a default-home note.
    pub(super) fn roles_changed(&self, db: &Connection, folder: &str) -> Result<bool> {
        if first(
            db,
            "SELECT 1 FROM interruptions WHERE home_key=? LIMIT 1",
            &[string(folder)],
        )?
        .is_some()
        {
            return Ok(true);
        }
        if self
            .unwritten_owners
            .borrow()
            .iter()
            .any(|(_, _, key)| key != folder)
        {
            return Ok(true);
        }
        if let Ok((_, notes)) = self.default_homes()
            && (notes.changes.iter().any(|(_, key)| key != folder)
                || notes.owners.iter().any(|(_, key)| key != folder))
        {
            return Ok(true);
        }
        // A missing or unwritable text note does not erase per-record evidence.
        if first(
            db,
            "SELECT 1 FROM interruptions WHERE home_key='' LIMIT 1",
            &[],
        )?
        .is_none()
        {
            return Ok(false);
        }
        let Some(receipts) = self.single_receipts()? else {
            return Ok(false);
        };
        let mut other =
            receipts.prepare("SELECT id,detected,folder FROM default_records WHERE folder<>?")?;
        let mut rows = other.query([folder])?;
        while let Some(row) = rows.next()? {
            if let Some((id, at, _)) = proof(row)
                && db
                    .query_row(MATCH, params![id, at], |_| Ok(()))
                    .optional()?
                    .is_some()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn import_single_owners(
        &self,
        db: &Connection,
        receipts: Option<&Connection>,
    ) -> Result<()> {
        let mut insert = db.prepare(
            "INSERT OR IGNORE INTO record_folders(interruption_id,folder)
             SELECT interruption_id,?3 FROM interruptions
             WHERE interruption_id=?1 AND detected_at=?2 AND home_key=''",
        )?;
        for (id, at, key) in self.unwritten_owners.borrow().iter() {
            insert.execute(params![id, at, key])?;
        }
        let Some(receipts) = receipts else {
            return Ok(());
        };
        let mut scan = receipts.prepare("SELECT id,detected,folder FROM default_records")?;
        let mut rows = scan.query([])?;
        while let Some(row) = rows.next()? {
            if let Some((id, at, key)) = proof(row) {
                insert.execute(params![id, at, key])?;
            }
        }
        Ok(())
    }
}
