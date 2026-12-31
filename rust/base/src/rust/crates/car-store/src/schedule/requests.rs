//! Usage requests have a wall time for freshness and a separate identity for acknowledgement.
//! Keep the latter with the answer in one SQLite commit, without changing the state schema.
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use car_machine::{hash, pyfile};
use rusqlite::Connection;

use super::{USAGE_BY_RESCAN, USAGE_BY_RETRY, read_ascii};
use crate::{Error, Result, Store};

const HAS_ANSWERS: &str =
    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='answers')";

pub(super) fn unique() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        std::process::id(),
        crate::session::wall_clock().to_bits(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

// Writers and consumers exclude one another only for publication or comparison and removal.
// Windows releases the lock on process exit, including an interrupted write.
pub(super) fn lock(path: &Path) -> std::io::Result<std::fs::File> {
    let lock = path.with_extension("lock");
    if lock.is_symlink() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    crate::session::publication_lock(&lock)
}

pub(crate) struct Request {
    pub(super) key: String,
    pub(super) source: &'static str,
    pub(super) at: f64,
    pub(super) fingerprint: String,
}

impl Request {
    pub(super) fn read(path: &Path, key: &str) -> Option<Self> {
        let bytes = read_ascii(path)?;
        let source = if car_machine::pytext::split(&bytes).nth(1) == Some(USAGE_BY_RESCAN) {
            USAGE_BY_RESCAN
        } else {
            USAGE_BY_RETRY
        };
        let at = car_machine::pytext::split(&bytes)
            .next()
            .and_then(|word| car_machine::pytext::float_from_text(word).ok())
            .unwrap_or(0.0);
        Some(Self {
            at,
            key: key.into(),
            source,
            fingerprint: hash::hex(&hash::sha256(bytes.as_bytes())),
        })
    }

    pub(super) fn take(&self, store: &Store) {
        if let Some(path) = store.usage_request(&self.key)
            && let Ok(_lock) = lock(&path)
            && let Some(current) = Self::read(&path, &self.key)
            && current.fingerprint == self.fingerprint
        {
            let _ = pyfile::unlink(path);
        }
    }
}

impl Store {
    /// A reader without receipts would ask again for every file. Walk at most the
    /// receipt retention limit and compare the complete request under its writer's lock.
    pub fn finish_usage_requests(&self) -> Result<()> {
        Self::finish_usage_requests_at(&self.state_dir, self.links.as_ref())
    }

    /// Receipts can outlive state.sqlite. Checking them must not create a state.
    pub fn finish_usage_requests_at(state: &Path, links: &dyn crate::session::Links) -> Result<()> {
        let refused = || Error::store("The state could not be downgraded");
        let folder = state.join(super::USAGE_CHECKS);
        if links.is_name_surrogate(state) || links.is_name_surrogate(&folder) {
            return Err(refused());
        }
        if !folder.try_exists().map_err(|_| refused())? {
            return Ok(());
        }
        let path = state.join(include!("../../../car-brand/src/product.in").usage_answers);
        if links.is_name_surrogate(&path) {
            return Err(refused());
        }
        if !path.try_exists().map_err(|_| refused())? {
            return Ok(());
        }
        let db = Connection::open_with_flags(
            pyfile::extended(&path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        if !db.query_row(HAS_ANSWERS, [], |row| row.get(0))? {
            return Ok(());
        }
        let mut query = db.prepare("SELECT id,token FROM answers LIMIT 1001")?;
        let mut rows = query.query([])?;
        let mut left = 1000;
        let start = std::time::Instant::now();
        while let Some(row) = rows.next()? {
            if left == 0 || start.elapsed().as_secs() >= 5 {
                return Err(refused());
            }
            left -= 1;
            let key: String = row.get(0)?;
            if !crate::machine::ids::is_digest_text(&key) {
                return Err(refused());
            }
            let file = folder.join(&key);
            if !file.try_exists().map_err(|_| refused())? {
                continue;
            }
            let _held = lock(&file).map_err(|_| refused())?;
            if links.is_name_surrogate(&file)
                || !file.is_file()
                || file.metadata().map_err(|_| refused())?.len() > 4096
            {
                return Err(refused());
            }
            let request = Request::read(&file, &key).ok_or_else(refused)?;
            if request.fingerprint == row.get::<_, String>(1)? {
                pyfile::unlink(file).map_err(|_| refused())?;
            }
        }
        Ok(())
    }

    pub(super) fn standing(&self, key: &str) -> Option<Request> {
        Request::read(&self.usage_request(key)?, key)
    }

    pub(super) fn observed(&self, key: &str) -> Option<Request> {
        self.usage_request_seen
            .borrow_mut()
            .take()
            .filter(|request| request.key == key)
            .or_else(|| self.standing(key))
    }

    pub(crate) fn receipts(&self) -> Result<std::path::PathBuf> {
        let path = self
            .state_dir
            .join(include!("../../../car-brand/src/product.in").usage_answers);
        if self.links.is_name_surrogate(&path) {
            return Err(Error::store("State paths must not be symbolic links"));
        }
        Ok(path)
    }

    pub(super) fn answered(&self, request: &Request) -> Result<bool> {
        let path = self.receipts()?;
        if !path.exists() {
            return Ok(false);
        }
        let db = crate::session::connect_with_timeout(&path, std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        // A file without the table was made by an answer that could not be written: no request has one yet.
        if !db.query_row(HAS_ANSWERS, [], |row| row.get(0))? {
            return Ok(false);
        }
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM answers WHERE id=? AND token=?)",
            [&request.key, &request.fingerprint],
            |row| row.get(0),
        )?)
    }

    /// The same database can hold confirmed removals and record owners.
    /// Initialize a new or empty file. Leave damage intact and let
    /// answer finish in the main state alone.
    fn receipts_made(path: &Path) -> Result<()> {
        if std::fs::metadata(path).is_ok_and(|file| (1..100).contains(&file.len())) {
            return Err(Error::store("Cannot replace the damaged receipts"));
        }
        let db = crate::session::connect_with_timeout(path, std::time::Duration::ZERO)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS answers (id TEXT PRIMARY KEY, token TEXT NOT NULL)",
        )?;
        Ok(())
    }

    /// One receipt per recovery. The state and receipts use SQLite's rollback
    /// journal, so an interruption leaves both writes or neither.
    pub(super) fn answer<T: Default>(
        &self,
        request: Option<&Request>,
        write: impl Fn(&Connection) -> Result<T>,
    ) -> Result<T> {
        let Some(request) = request else {
            return self.transaction(write);
        };
        let answer = self.with_receipts(|db| {
            let known = "SELECT EXISTS(SELECT 1 FROM receipts.answers WHERE id=? AND token=?)";
            let request = [&request.key, &request.fingerprint];
            if db.query_row(known, request, |row| row.get(0))? {
                return Ok(T::default());
            }
            db.execute("INSERT OR REPLACE INTO receipts.answers VALUES (?,?)", request)?;
            // A receipt is asked for only while its request's file stands: the newest are enough.
            db.execute(
                "DELETE FROM receipts.answers WHERE rowid <= (SELECT max(rowid) FROM receipts.answers) - 1000",
                [],
            )?;
            write(db)
        });
        // If the pair could not be committed, SQLite rolled both writes back.
        // Finish in the main database alone, then remove only this exact request.
        let answer = answer.or_else(|_| self.transaction(write))?;
        request.take(self);
        Ok(answer)
    }

    fn with_receipts<T>(&self, write: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        self.open_connection()?;
        let path = self.receipts()?;
        Self::receipts_made(&path)?;
        self.with_attached_receipts(&path, write)
    }

    pub(crate) fn with_attached_receipts<T>(
        &self,
        path: &Path,
        write: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.open_connection()?;
        let path = pyfile::extended(path);
        let name = path
            .to_str()
            .ok_or_else(|| Error::store("Invalid state path"))?;
        // Use a separate connection so no failed detach can block later writes.
        let db = Connection::open_with_flags(
            pyfile::extended(&self.path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL",
        )?;
        db.execute("ATTACH DATABASE ? AS receipts", [name])?;
        crate::session::begin(&db, crate::tx::Begin::Immediate, write)
    }
}
