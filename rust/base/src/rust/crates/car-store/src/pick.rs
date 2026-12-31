//! A sign-in between Save-PickRecord and program replacement must not upgrade
//! the reduced copy. The installer retains the record to repair registrations.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use crate::Store;
use crate::value::text_of;
use car_machine::json::{self, Map, Value};
use car_machine::pyfile;

const RECORD: &str = include!("../../car-brand/src/product.in").pick_record;

pub fn pending(state: &Path) -> bool {
    state
        .parent()
        .is_some_and(|home| home.join(RECORD).try_exists().unwrap_or(true))
}

/// Form 5 is normally current. Only our journal can say it was reduced.
pub(crate) fn reduced(store: &Store, version: i64) -> bool {
    if !(1..=crate::SCHEMA_VERSION).contains(&version) || !pending(&store.state_dir) {
        return false;
    }
    if version < crate::SCHEMA_VERSION {
        return true;
    }
    store.state_dir.parent().is_some_and(|home| {
        match read(store, &home.join(RECORD)) {
            Ok(record) => {
                // Purge can remove both the program and its backups before
                // the archive retires the root record. New state is then ours.
                record.get("form") == Some(&Value::from(crate::folders::owners::VERSION))
                    && (home.join(include!("../../car-brand/src/product.in").app_dir).try_exists().unwrap_or(true)
                        || !matches!(backup(store, &record), Err(e) if e.kind() == io::ErrorKind::NotFound))
            }
            // A temporary hold must not let the watcher commit to the reduced copy.
            Err(e) => !matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ),
        }
    })
}

fn refused() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn read(store: &Store, path: &Path) -> io::Result<Map> {
    if store.links.is_name_surrogate(path) {
        return Err(refused());
    }
    let mut text = String::new();
    File::open(path)?.take(262145).read_to_string(&mut text)?;
    if text.len() > 262144 {
        return Err(refused());
    }
    json::from_str(text.trim_start_matches('\u{feff}'))
        .ok()
        .and_then(|v| v.into_object().ok())
        .ok_or_else(refused)
}

/// How the copy of a state with folders of its records begins.
fn with_folders() -> String {
    format!("state.v{}-", crate::folders::owners::VERSION)
}

fn backup_name(name: &str) -> bool {
    let version = if name.starts_with(&with_folders()) {
        crate::folders::owners::VERSION
    } else {
        crate::SCHEMA_VERSION
    };
    let pattern = format!("state.v{version}-backup-00000000T000000Z.sqlite");
    name.len() == pattern.len()
        && name.bytes().zip(pattern.bytes()).all(|(byte, want)| {
            if want == b'0' {
                byte.is_ascii_digit()
            } else {
                byte == want
            }
        })
}

fn backup(store: &Store, record: &Map) -> io::Result<PathBuf> {
    let Some(Value::Array(before)) = record.get("before") else {
        return Err(refused());
    };
    let known = before
        .iter()
        .map(car_machine::pyval::text)
        .collect::<Option<std::collections::BTreeSet<_>>>()
        .ok_or_else(refused)?;
    let mut found = None;
    for (index, entry) in fs::read_dir(&store.state_dir)?.enumerate() {
        if index >= 4096 {
            return Err(refused());
        }
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|n| backup_name(n)) else {
            continue;
        };
        let meta = entry.metadata()?;
        if !meta.is_file() || store.links.is_name_surrogate(&entry.path()) {
            continue;
        }
        // DateTime.Ticks starts in year 1, Windows FILETIME in 1601.
        let ticks = meta
            .last_write_time()
            .checked_add(504_911_232_000_000_000)
            .ok_or_else(refused)?;
        if known.contains(format!("{name}|{ticks}|{}", meta.len()).as_str()) {
            continue;
        }
        if found.replace(entry.path()).is_some() {
            return Err(refused());
        }
    }
    found.ok_or_else(|| io::ErrorKind::NotFound.into())
}

pub(crate) fn restore(store: &Store) -> io::Result<()> {
    let home = store.state_dir.parent().ok_or_else(refused)?;
    let record = read(store, &home.join(RECORD))?;
    let app = home.join(include!("../../car-brand/src/product.in").app_dir);
    let folder = app.join(include!("../../car-brand/src/product.in").plugin_dir);
    if store.links.is_name_surrogate(&app) || store.links.is_name_surrogate(&folder) {
        return Err(refused());
    }
    let manifest = read(
        store,
        &folder.join(include!("../../car-brand/src/product.in").plugin_file),
    )?;
    let installed = text_of(&record, "installed")
        .filter(|s| !s.is_empty())
        .ok_or_else(refused)?;
    if text_of(&manifest, "version") != Some(installed) {
        return Err(refused());
    }
    let source = backup(store, &record)?;
    // Hold writers off from the last counter check through atomic replacement, like Restore-PickedState.
    let mut guard = OpenOptions::new()
        .read(true)
        .share_mode(1 | 4)
        .open(&store.path)?;
    let mut head = [0u8; 64];
    guard.read_exact(&mut head)?;
    let change = u32::from_be_bytes(head[24..28].try_into().unwrap());
    let version = u32::from_be_bytes(head[60..64].try_into().unwrap());
    if head[18..20] != [1, 1]
        || !(3..=crate::SCHEMA_VERSION).contains(&i64::from(version))
        || record.get("change") != Some(&Value::from(i64::from(change)))
        || store
            .state_dir
            .join(include!("../../car-brand/src/product.in").db_journal)
            .try_exists()?
        || store
            .state_dir
            .join(include!("../../car-brand/src/product.in").db_wal)
            .try_exists()?
    {
        return Err(refused());
    }
    let mut original = OpenOptions::new().read(true).share_mode(1).open(&source)?;
    let db =
        rusqlite::Connection::open_with_flags(&source, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|_| refused())?;
    db.execute_batch("PRAGMA trusted_schema=OFF")
        .map_err(|_| refused())?;
    let folders = source
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(&with_folders()));
    let version = if folders {
        crate::folders::owners::VERSION
    } else {
        crate::SCHEMA_VERSION
    };
    if i64::from(head[63]) >= version
        || record
            .get("form")
            .is_some_and(|form| form != &Value::from(version))
        || crate::value::integer(&db, "PRAGMA user_version", &[]).ok() != Some(version)
        || (folders && !matches!(crate::folders::owners::ours(&db), Ok(true)))
        || crate::schema::validate_schema(&db, folders).is_err()
        || db
            .query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0))
            .as_deref()
            != Ok("ok")
    {
        return Err(refused());
    }
    drop(db);
    let writing = store
        .state_dir
        .join(include!("../../car-brand/src/product.in").db_restoring);
    // A second power cut may have left the partial copy. Never truncate through a link.
    if store.links.is_name_surrogate(&writing) {
        return Err(refused());
    }
    if writing.try_exists()? {
        pyfile::unlink(&writing)?;
    }
    let mut temp = File::create_new(&writing)?;
    let result = (|| {
        io::copy(&mut original, &mut temp)?;
        temp.sync_all()?;
        drop(temp);
        fs::rename(&writing, &store.path)
    })();
    if result.is_err() {
        let _ = pyfile::unlink(writing);
    }
    result
}
