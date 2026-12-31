//! One read-only connection to a database Antigravity may be writing to.
//!
//! It is an ordinary one, never `immutable` and never over a copy: the newest rows stand in the write-ahead log beside the
//! file, and only an ordinary connection reads them. SQLite shares the files with readers and writers and holds no writer up.
//! What is read together is read in one transaction, which is one picture.
use super::allowed;
use crate::files::{self, Fault};
use rusqlite::types::ValueRef;
use rusqlite::{Connection, ErrorCode, OpenFlags, Row};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

/// How long a lock is waited for. Readers wait for none in this mode, except while a crashed writer's log is put right.
const LOCK_WAIT: Duration = Duration::from_secs(1);
/// The largest text column that is read. A title or a folder is short; a longer one is no value.
pub(super) const MAX_TEXT: usize = 64 * 1024;

pub struct Db {
    connection: Connection,
    snapshot: Option<(std::path::PathBuf, files::Stamp)>,
}
impl Db {
    pub fn open(path: &Path) -> Result<Self, Fault> {
        let real = allowed(path)?;
        // Leave room for SQLite's journal suffix. Only canonical local drive paths
        // can be passed in verbatim form, where Windows no longer resolves dots.
        use std::os::windows::ffi::OsStrExt;
        let real = if real.as_os_str().encode_wide().count() >= 240 {
            let text = real.to_str().ok_or(Fault::Refused)?;
            if !matches!(real.components().next(), Some(std::path::Component::Prefix(p))
                if matches!(p.kind(), std::path::Prefix::Disk(_)))
            {
                return Err(Fault::Refused);
            }
            std::path::PathBuf::from(format!(r"\\?\{text}"))
        } else {
            real
        };
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let connection = Connection::open_with_flags(&real, flags).map_err(|error| {
            match fault(&error) {
                // SQLite has one word for "not there", "somebody holds it" and "not allowed". Windows has three.
                Fault::Refused => files::why_not(&real).unwrap_or(Fault::Refused),
                other => other,
            }
        })?;
        let ready = || {
            connection.busy_timeout(LOCK_WAIT)?;
            connection.pragma_update(None, "query_only", true)?;
            // The file is another program's: nothing in its schema runs with more trust than a plain read needs.
            connection.pragma_update(None, "trusted_schema", false)
        };
        ready().map_err(|error| fault(&error))?;
        Ok(Self {
            connection,
            snapshot: None,
        })
    }

    // Immutable bypasses recovery and shared memory. Never ignore an outstanding journal.
    fn live(path: &Path) -> Result<bool, Fault> {
        use std::os::windows::fs::MetadataExt;
        let side = |suffix: &str| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            match std::fs::symlink_metadata(name) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => Ok(Some(m.len())),
                _ => Err(Fault::Busy),
            }
        };
        if side("-journal")?.is_some() {
            return Err(Fault::Busy);
        }
        if side("-wal")?.is_none_or(|n| n == 0) {
            return Ok(false);
        }
        side("-shm")?.map(|_| true).ok_or(Fault::Busy)
    }
    /// The state of a database that nobody has rows for in a log beside it; `None` where that cannot be said.
    pub(super) fn still(path: &Path) -> Option<files::Stamp> {
        Self::stamp(path).ok()
    }
    fn stamp(path: &Path) -> Result<files::Stamp, Fault> {
        if Self::live(path)? {
            return Err(Fault::Changed);
        }
        files::Stamp::read(path)
    }

    pub(super) fn inspect(path: &Path) -> Result<Self, Fault> {
        let real = allowed(path)?;
        // The ordinary reader sees uncheckpointed rows. Both side files already exist.
        // SQLite can move its reader marks in shared memory while we hold a snapshot.
        if Self::live(&real)? {
            return Self::open(&real);
        }
        let stamp = Self::stamp(&real)?;
        let name = real
            .to_str()
            .ok_or(Fault::Refused)?
            .replace('%', "%25")
            .replace('#', "%23")
            .replace('?', "%3F")
            .replace('\\', "/");
        let uri = format!("file:///{name}?mode=ro&immutable=1");
        let connection = Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| fault(&e))?;
        for (key, value) in [
            ("temp_store", "MEMORY"),
            ("query_only", "ON"),
            ("trusted_schema", "OFF"),
        ] {
            connection
                .pragma_update(None, key, value)
                .map_err(|e| fault(&e))?;
        }
        Ok(Self {
            connection,
            snapshot: Some((real, stamp)),
        })
    }
    fn unchanged(&self) -> Result<(), Fault> {
        if let Some((path, before)) = &self.snapshot
            && Self::stamp(path)? != *before
        {
            return Err(Fault::Changed);
        }
        Ok(())
    }

    /// Read in one transaction, so that everything `read` sees is of one moment.
    pub fn at_once<T>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let one = self
            .connection
            .unchecked_transaction()
            .map_err(|error| fault(&error))?;
        // Dropped without a commit: nothing was written.
        let value = read(&one)?;
        self.unchanged()?;
        Ok(value)
    }

    /// A number that is another one once somebody else has written since it was last asked on this connection.
    pub fn version(&self) -> Result<i64, Fault> {
        self.unchanged()?;
        self.connection
            .query_row("PRAGMA data_version", [], |row| row.get(0))
            .map_err(|error| fault(&error))
    }
}

/// The columns a table has; none for a table that is not there. `table` is a word of this program.
pub(super) fn columns(connection: &Connection, table: &str) -> Result<Vec<String>, Fault> {
    let read = || {
        let mut all = connection.prepare(&format!("PRAGMA table_info({table})"))?;
        all.query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()
    };
    read().map_err(|error: rusqlite::Error| fault(&error))
}

/// What an error of SQLite says about the file.
pub(super) fn fault(error: &rusqlite::Error) -> Fault {
    match error {
        rusqlite::Error::SqliteFailure(failure, _) => match failure.code {
            ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => Fault::Busy,
            ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt => Fault::Malformed,
            ErrorCode::PermissionDenied | ErrorCode::ReadOnly | ErrorCode::CannotOpen => {
                Fault::Refused
            }
            ErrorCode::TooBig => Fault::TooLarge,
            // "No such table", "no such column".
            ErrorCode::Unknown => Fault::OtherShape,
            _ => Fault::Other,
        },
        rusqlite::Error::SqlInputError { .. } => Fault::OtherShape,
        _ => Fault::Malformed,
    }
}

/// A column as the part reads it. A blob where a word or a number belongs is neither; it stays apart from "no value", which
/// the part takes for a column nobody filled in.
pub(super) fn value(row: &Row<'_>, at: usize) -> Result<Value, rusqlite::Error> {
    Ok(match row.get_ref(at)? {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => Value::from(number),
        ValueRef::Real(number) => Value::from(number),
        ValueRef::Text(raw) => match std::str::from_utf8(raw) {
            Ok(text) => Value::from(text),
            Err(_) => Value::Bool(true),
        },
        ValueRef::Blob(_) => Value::Bool(true),
    })
}
/// The same with a blob, or a text that is too long, turned into one byte before SQLite hands it over: something is there
/// and it is no value, which [`value`] says.
pub(super) fn bounded(column: &str) -> String {
    format!(
        "CASE WHEN typeof({column}) = 'blob' OR typeof({column}) = 'text' AND length(CAST({column} AS BLOB)) > {MAX_TEXT} \
         THEN x'00' ELSE {column} END"
    )
}
/// A blob of at most the size the part decodes, else none.
pub(super) fn blob(column: &str) -> String {
    let most = app_antigravity::wire::MAX_BYTES;
    format!("CASE WHEN typeof({column}) = 'blob' AND length({column}) <= {most} THEN {column} END")
}
