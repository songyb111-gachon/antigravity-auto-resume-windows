//! The simulated desktop's connections to the final scratch copy only.
use rusqlite::Connection;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(super) struct Writers(Option<RefCell<HashMap<PathBuf, Rc<Connection>>>>);

impl Writers {
    pub(super) fn open(root: &Path, wal: bool) -> Result<Self, String> {
        let writers = Self(wal.then(RefCell::default));
        for name in [
            "state_5.sqlite",
            "thread_history_1.sqlite",
            "queue_1.sqlite",
        ] {
            writers.hold(&root.join("codex-home").join(name))?;
        }
        Ok(writers)
    }

    pub(super) fn hold(&self, path: &Path) -> Result<(), String> {
        if self.0.is_some() {
            self.connection(path)?;
        }
        Ok(())
    }

    pub(super) fn connection(&self, path: &Path) -> Result<Rc<Connection>, String> {
        if let Some(held) = &self.0
            && let Some(db) = held.borrow().get(path)
        {
            return Ok(db.clone());
        }
        if !path.is_file() {
            return Err(format!("missing fixture database {}", path.display()));
        }
        let db = Rc::new(car_store::session::connect(path).map_err(|e| e.to_string())?);
        if let Some(held) = &self.0 {
            let mode: String = db
                .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            // Start a real WAL with a committed frame without changing a fixture value.
            let version: i64 = db
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            db.pragma_update(None, "user_version", version)
                .map_err(|e| e.to_string())?;
            if mode != "wal"
                || !["sqlite-wal", "sqlite-shm"]
                    .iter()
                    .all(|ext| path.with_extension(ext).is_file())
            {
                return Err(format!("no live WAL for {}", path.display()));
            }
            held.borrow_mut().insert(path.to_owned(), db.clone());
        }
        Ok(db)
    }

    /// Copy a self-contained database, then close both writers before renaming on Windows.
    pub(super) fn checkpoint(&self, path: &Path) -> Result<(), String> {
        if self.0.is_some() {
            let busy: i64 = self
                .connection(path)?
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if busy != 0 {
                return Err("fixture checkpoint busy".into());
            }
        }
        Ok(())
    }
    pub(super) fn close(&self, path: &Path) {
        if let Some(held) = &self.0 {
            held.borrow_mut().remove(path);
        }
    }
}
