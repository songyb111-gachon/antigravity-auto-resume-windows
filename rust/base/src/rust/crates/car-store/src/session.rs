//! One connection to the state, opened and closed (store/session.py).
//!
//! The connection is opened as Python's `sqlite3.connect(path, timeout=10, isolation_level=None)`: read-write,
//! created if missing, no URI parsing, a busy timeout of 10 s, and no transaction but the ones the store
//! begins itself. Then `trusted_schema=OFF`, `foreign_keys=ON`, `synchronous=FULL`; the journal stays
//! SQLite's default (DELETE, never WAL), as Python leaves it. A write is `BEGIN IMMEDIATE`, a read `BEGIN`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use car_machine::domain::record::Record;
use car_machine::json::{Str, Value};
use rusqlite::{Connection, OpenFlags};

use crate::columns::{notice_select, record_select};
use crate::errors::{Error, Kind, Result};
use crate::migrations::migrate_for;
use crate::schema::{
    SCHEMA_VERSION, TABLES_V4, marked, readable_from, table_set, tables, validate_schema,
    write_mark,
};
use crate::tx::{Begin, Tx};
use crate::validate::{flag, timestamp, uuid, validated_notice, validated_record, validated_tier};
use crate::value::{Row, checked, checked_by, execute, get, integer, rows_kept, string};

/// Python sqlite3's `timeout=10`.
pub const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Per-connection page cache in KiB (64 pages at 4 KiB). Limiting SQLite's default 2 MiB
/// costs a few milliseconds per whole-table read without changing the state file
/// (docs/rust/GROUNDWORK.md, "memfix2b" and "sqlcache").
pub const CACHE_SIZE_KIB: i64 = 256;

/// How many KiB of dirty pages a write transaction may hold before SQLite writes them out early (`PRAGMA cache_spill`,
/// negative for KiB), set to where the default cache starts to. Spilling takes the exclusive lock before the commit and
/// so locks every other connection's read out until then; with only the smaller cache that began at 64 pages, where
/// v0.6.26's default cache begins at 433 pages (a transaction's dirty pages, measured on SQLite 3.54.1 with a reader on a
/// second connection, in the first row whose insert makes the reader fail). SQLite spills at 90 % of the cache the
/// default holds, 90 % of 2000 KiB being 1800 KiB, but it counts each page with its header overhead, so the setting that
/// lands on the same page as the default is -1791 (-1790 to -1793 all do; -1800 is two pages late). The test in
/// `tests/sqlcache.rs` sweeps the transaction size across that page against a default connection, so a SQLite whose
/// counting moves fails it. Memory is unaffected: the cache is still 256 KiB once a transaction is over (the pages
/// held in an open large transaction are dirty and are held in either case).
pub const CACHE_SPILL_KIB: i64 = 1791;

/// The store's clock: seconds since 1970, as `time.time()`.
pub type Clock = Box<dyn Fn() -> f64 + Send>;

/// `time.time()`.
pub fn wall_clock() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// Only held while publishing or consuming a fully written file.
pub(crate) fn publication_lock(path: &Path) -> std::io::Result<std::fs::File> {
    use car_machine::pyfile;
    for _ in 0..100 {
        match pyfile::sole(path) {
            Err(e) if e.raw_os_error() == Some(pyfile::IN_USE) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => return result,
        }
    }
    pyfile::sole(path)
}

/// The one question the store asks of Windows about a path (cut C3, as [`crate::open::Windows`]): whether it is a
/// symbolic link as Python's `Path.is_symlink()` says. A junction is not one, so a junction redirecting the state
/// folder is not refused, as the reference does not refuse it. car-platform has the one probe
/// (`car_platform::links::is_symlink`); the harness and the entry points wire it in.
pub trait Links: Send + Sync {
    /// Publish a new state without replacing an existing one.
    fn publish(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        car_machine::pyfile::rename(from, to)
    }
    /// `Path(path).is_symlink()`.
    fn is_symlink(&self, path: &Path) -> bool;
    /// Whether `path` is a symbolic link or a junction (any name-surrogate reparse point), which the store refuses for
    /// its state folder, F1 (AUDIT-v0628), where the reference asked `is_symlink()` alone. A probe that cannot tell a
    /// junction from a folder answers as `is_symlink` does.
    fn is_name_surrogate(&self, path: &Path) -> bool {
        self.is_symlink(path)
    }
    /// `(os.stat(path).st_dev, os.stat(path).st_ino)`, as `os.path.samefile` compares two files (P11's ATTACH,
    /// `store/ledger.py` `_same_file`): None where `stat` raises OSError, and so where nothing is wired in.
    fn file_identity(&self, _path: &Path) -> Option<(u32, u64)> {
        None
    }
}

/// Cap one database's page cache at [`CACHE_SIZE_KIB`] and keep SQLite's spill threshold where the default cache has
/// it ([`CACHE_SPILL_KIB`]), so that the memory is smaller and nothing else differs: the rows, the errors, the file and
/// when another connection is locked out are the same as with SQLite's default cache. `schema` is `main` for the
/// connection's own file, or the name a file was ATTACHed under (each database has a cache of its own).
pub fn cap_page_cache(connection: &Connection, schema: &str) -> rusqlite::Result<()> {
    let schema = schema.replace('"', "\"\"");
    connection.execute_batch(&format!(
        "PRAGMA \"{schema}\".cache_size=-{CACHE_SIZE_KIB}; PRAGMA \"{schema}\".cache_spill=-{CACHE_SPILL_KIB}"
    ))
}

/// Python's connection settings with a smaller page cache. See [`cap_page_cache`].
pub fn connect(path: &Path) -> rusqlite::Result<Connection> {
    connect_with_timeout(path, BUSY_TIMEOUT)
}
pub(crate) fn connect_with_timeout(path: &Path, timeout: Duration) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE
        | OpenFlags::SQLITE_OPEN_CREATE
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let connection = Connection::open_with_flags(car_machine::pyfile::extended(path), flags)?;
    connection.busy_timeout(timeout)?;
    cap_page_cache(&connection, "main")?;
    Ok(connection)
}

/// How a store is opened (`Store(state_dir, migrate=..., check=..., clock=...)`).
pub struct Options {
    /// Only the watcher, or a caller holding its mutex, may upgrade an older schema.
    pub migrate: bool,
    /// The full integrity check and every row validated at open.
    pub check: bool,
    pub clock: Clock,
    /// `Path.is_symlink()`.
    pub links: Arc<dyn Links>,
}

impl Options {
    /// The defaults of `Store(state_dir)`: no migration, the full check, the wall clock.
    pub fn new(links: Arc<dyn Links>) -> Self {
        Options {
            migrate: false,
            check: true,
            clock: Box::new(wall_clock),
            links,
        }
    }
}

/// One connection to our own state database (`codex_auto_resume.store.Store`).
pub struct Store {
    pub(crate) indexed: bool,
    pub state_dir: PathBuf,
    pub path: PathBuf,
    pub(crate) clock: Clock,
    pub(crate) links: Arc<dyn Links>,
    connection: Option<Connection>,
    pub(crate) unwritten_owners: crate::folders::Unwritten,
    pub(crate) usage_request_seen: std::cell::RefCell<Option<crate::schedule::Request>>,
    /// The schema the open upgraded from, or None.
    pub migrated_from: Option<i64>,
    /// How a record is read: `SELECT *`, or this version's own columns in a later version's readable state.
    pub(crate) record_sql: String,
}

impl Store {
    /// `Store(state_dir, migrate=False, check=True)`.
    pub fn open(state_dir: &Path, links: Arc<dyn Links>) -> Result<Store> {
        Store::open_with(state_dir, Options::new(links))
    }

    /// `Store(state_dir, migrate=..., check=..., clock=...)`.
    pub fn open_with(state_dir: &Path, options: Options) -> Result<Store> {
        Self::open_for(state_dir, options, crate::schema::RESERVATION_INDEX)
    }

    /// Require the shared owner check even when exercising a boundary join in a native build.
    pub fn open_indexed(state_dir: &Path, options: Options) -> Result<Store> {
        Self::open_for(state_dir, options, true)
    }

    fn open_for(state_dir: &Path, options: Options, indexed: bool) -> Result<Store> {
        let mut store = Store {
            indexed,
            state_dir: state_dir.to_path_buf(),
            path: state_dir.join(include!("../../car-brand/src/product.in").database),
            clock: options.clock,
            links: options.links,
            connection: None,
            unwritten_owners: Default::default(),
            usage_request_seen: Default::default(),
            migrated_from: None,
            record_sql: "SELECT * FROM interruptions".into(),
        };
        match store.opening(options.migrate, options.check) {
            Ok(()) => Ok(store),
            Err(error) => {
                store.close();
                match error {
                    Error::Store(..) | Error::Python(..) => Err(error),
                    Error::Sqlite(_) => Err(Error::store("Cannot open valid auto-resume state")),
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.connection = None;
    }

    pub(crate) fn connection(&self) -> &Connection {
        self.connection.as_ref().expect("an open store")
    }

    /// The connection, or None once closed (the soak probe's question).
    #[cfg(feature = "soak-probe")]
    pub(crate) fn connection_if_open(&self) -> Option<&Connection> {
        self.connection.as_ref()
    }

    pub(crate) fn open_connection(&self) -> Result<&Connection> {
        self.connection
            .as_ref()
            .ok_or_else(|| Error::store("Store is closed"))
    }

    /// `_transaction()`: a write transaction, taken before anything that might change a row.
    pub(crate) fn transaction<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        begin(self.open_connection()?, Begin::Immediate, body)
    }

    /// `_transaction()` for core's errand guard alone (seat fix72, issue #72): a write transaction on this connection
    /// with nothing ATTACHed to it. A plug's ledger attaches its own file here inside core's claim (P11,
    /// `ledger_holds`) and leaves it attached for the rest of the process; every `BEGIN IMMEDIATE` then reserves that
    /// file too. An errand's body writes that file on a connection of its own (window_anchor stamps its start,
    /// usage_pause writes its message's launch), and so waited out its busy time on a lock its own thread held and
    /// failed - from the first claim on, until the watcher restarted. So the file is let go first (`DETACH`, only
    /// between transactions; the next claim's ledger attaches it again): the guard's transaction reserves core's file
    /// alone, as it did before the first claim. A file that cannot be let go stays attached, as before the fix.
    pub(crate) fn transaction_alone<T>(
        &self,
        body: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let connection = self.open_connection()?;
        if connection.is_autocommit() {
            detach_attached(connection);
        }
        begin(connection, Begin::Immediate, body)
    }

    /// `_read()`: one consistent snapshot, without blocking writers.
    pub(crate) fn read<T>(&self, body: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        begin(self.open_connection()?, Begin::Deferred, body)
    }

    /// `_row(connection, interruption_id)`.
    pub(crate) fn row(
        &self,
        connection: &Connection,
        interruption_id: &str,
    ) -> Result<Option<Row>> {
        Ok(self
            .record_row(connection, interruption_id)?
            .map(Record::into_row))
    }

    pub(crate) fn record_row(
        &self,
        connection: &Connection,
        interruption_id: &str,
    ) -> Result<Option<Record>> {
        // Asked for every failure at every look: the statement is kept, not made again each time.
        let found = rows_kept(
            connection,
            &format!("{} WHERE interruption_id=?", self.record_sql),
            &[string(interruption_id)],
        )?;
        found
            .into_iter()
            .next()
            .map(|row| validated_record(row).map(Record::from_row))
            .transpose()
    }

    /// Every record the query (after the record select) gives, validated.
    pub(crate) fn records(
        &self,
        connection: &Connection,
        rest: &str,
        parameters: &[Value],
    ) -> Result<Vec<Row>> {
        Ok(self
            .record_rows(connection, rest, parameters)?
            .into_iter()
            .map(Record::into_row)
            .collect())
    }

    pub(crate) fn record_rows(
        &self,
        connection: &Connection,
        rest: &str,
        parameters: &[Value],
    ) -> Result<Vec<Record>> {
        self.records_as(connection, rest, parameters, Record::from_row)
    }

    /// The same, each record handed to `keep` once it is validated: what `keep` lets go is not held until the last
    /// is read.
    pub(crate) fn records_as<T>(
        &self,
        connection: &Connection,
        rest: &str,
        parameters: &[Value],
        keep: impl Fn(Row) -> T,
    ) -> Result<Vec<T>> {
        let sql = format!("{}{rest}", self.record_sql);
        checked(connection, &sql, parameters, |row| {
            validated_record(row).map(&keep)
        })
    }

    /// Sort only the primary keys. A compatible table may have its own rowid column or no rowid at all.
    /// Both reads use the same restrictions and transaction. Only the list has an order and limit.
    pub(crate) fn sorted_as<T>(
        &self,
        connection: &Connection,
        filter: &str,
        order: &str,
        parameters: &[Value],
        mut keep: impl FnMut(Row) -> Option<T>,
    ) -> Result<Vec<T>> {
        let keys = format!("SELECT interruption_id FROM interruptions WHERE 1{filter}{order}");
        let one = format!("{} WHERE interruption_id=?{filter}", self.record_sql);
        let whole = format!("{} WHERE 1{filter}{order}", self.record_sql);
        checked_by(connection, &keys, parameters, &one, &whole, |row| {
            validated_record(row).map(&mut keep)
        })
    }

    /// `_now(at)`.
    pub(crate) fn now(&self, at: Option<f64>) -> Result<f64> {
        let at = at.unwrap_or_else(|| (self.clock)());
        timestamp(&Value::Float(at), "now", false)?;
        Ok(at)
    }

    /// `_forensic_copy(version)`: a copy of the old state taken before any schema change. Forensic only,
    /// never a restore path.
    pub(crate) fn forensic_copy(&self, version: i64) -> Result<()> {
        let name = |at| {
            self.state_dir
                .join(format!("state.v{version}-backup-{}.sqlite", utc_stamp(at)))
        };
        let now = wall_clock();
        let mut target = name(now);
        if target.exists() {
            // A rolled-back migration can be retried in the same second. Never reuse its copy.
            std::thread::sleep(std::time::Duration::from_secs_f64(1.001 - now.fract()));
            target = name(wall_clock());
        }
        if target.exists() {
            return Err(Error::store(
                "Cannot take a copy of the state before upgrading it",
            ));
        }
        let target = target.to_string_lossy().into_owned();
        execute(self.connection(), "VACUUM INTO ?", &[string(&target)])
            .map_err(|_| Error::store("Cannot take a copy of the state before upgrading it"))?;
        Ok(())
    }

    /// One PRAGMA's value on this store's own connection (`store._connection.execute("PRAGMA name")`), read
    /// only: how the differential harness holds the connection's settings to Python's.
    pub fn pragma(&self, name: &str) -> Result<Value> {
        if !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        {
            return Err(Error::Python("ValueError", "not a PRAGMA name".into()));
        }
        Ok(crate::value::scalar(
            self.open_connection()?,
            &format!("PRAGMA {name}"),
            &[],
        )?)
    }

    /// `schema_version()`: the schema on disk now.
    pub fn schema_version(&self) -> Result<i64> {
        self.read(|connection| Ok(integer(connection, "PRAGMA user_version", &[])?))
    }

    /// `readable_from()`: the oldest version whose reader may use the state on disk now.
    pub fn readable_from(&self) -> Result<i64> {
        self.read(|connection| {
            let version = integer(connection, "PRAGMA user_version", &[])?;
            Ok(readable_from(connection, version)?)
        })
    }
}

fn newer() -> Error {
    Error::Store(
        Kind::StateFromNewerVersion,
        concat!(
            "This state was written by a newer version of ",
            car_machine::product_text!(slug)
        )
        .into(),
    )
}

fn pending() -> Error {
    Error::Store(
        Kind::UpgradePending,
        "Upgrade pending: an older watcher still owns the state".into(),
    )
}

fn integer_text(connection: &Connection, sql: &str) -> Result<String> {
    Ok(match &crate::value::scalar(connection, sql, &[])? {
        Value::Str(found) => found.as_str().unwrap_or_default().to_string(),
        _ => String::new(),
    })
}

/// Every database ATTACHed to `connection` let go (`DETACH`): all but `main` and `temp`, in `PRAGMA database_list`'s
/// order. Core attaches nothing of its own; what is here a plug's ledger attached. A list that cannot be read, or a file
/// that cannot be let go, is left as it is.
fn detach_attached(connection: &Connection) -> bool {
    let names: Vec<String> = match connection.prepare("PRAGMA database_list") {
        Ok(mut statement) => match statement.query_map([], |row| row.get::<_, String>(1)) {
            Ok(rows) => rows.filter_map(std::result::Result::ok).collect(),
            Err(_) => return false,
        },
        Err(_) => return false,
    };
    let mut detached = false;
    for name in names {
        if name == "main" || name == "temp" {
            continue;
        }
        detached |= connection
            .execute_batch(&format!(
                "DETACH DATABASE \"{}\"",
                name.replace('"', "\"\"")
            ))
            .is_ok();
    }
    detached
}

/// `_begin(statement)`: the statement, the body, COMMIT; on any error ROLLBACK where a transaction is open,
/// and SQLite's own error as `StoreError("State transaction failed")`. A panic in the body rolls back too.
pub(crate) fn begin<T>(
    connection: &Connection,
    mode: Begin,
    body: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    begin_with(
        connection,
        mode,
        matches!(car_machine::product_text!(retry_busy_ledger, ""), "yes"),
        body,
    )
}

fn begin_with<T>(
    connection: &Connection,
    mode: Begin,
    retry: bool,
    body: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let outcome = (|| {
        // Only acquisition can be repeated. A claim's body must attach its ledger again
        // and neither the body nor COMMIT may be replayed.
        let acquired = Tx::begin(connection, mode).or_else(|error| {
            if retry
                && matches!(mode, Begin::Immediate)
                && matches!(
                    error.sqlite_error_code(),
                    Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
                )
                && connection.is_autocommit()
                && detach_attached(connection)
            {
                Tx::begin(connection, mode)
            } else {
                Err(error)
            }
        });
        let tx = match acquired {
            Ok(tx) => tx,
            Err(error) => {
                Tx::rollback_open(connection)?;
                return Err(error.into());
            }
        };
        match body(connection) {
            Ok(value) => {
                tx.commit()?;
                Ok(value)
            }
            Err(error) => {
                tx.rollback()?;
                Err(error)
            }
        }
    })();
    outcome.map_err(|error| match error {
        Error::Sqlite(_) => Error::store("State transaction failed"),
        other => other,
    })
}

#[cfg(test)]
mod ledger_test;

mod opening;
mod settings;
pub use settings::SettingsFacts;
pub(crate) use settings::{read_settings, read_settings_facts};

mod stamp;
pub use stamp::utc_stamp;

#[cfg(test)]
#[path = "session_tests.rs"]
mod tx_properties;

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "../tests/reservation/proof.rs"]
mod proof;
