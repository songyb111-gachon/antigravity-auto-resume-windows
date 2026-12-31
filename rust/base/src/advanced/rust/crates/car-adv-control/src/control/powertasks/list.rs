//! The list of tasks an arming waits for (`engine/powertasks.py`): the file the card writes and the capability answers from.

use std::io::Write;
use std::path::{Path, PathBuf};

use car_config::Paths;
use car_machine::domain::ids;
use car_machine::json::{Map, Options, Value};

use crate::control::kit::text as word;

pub const FILE_NAME: &str = car_config::names::POWER_TASKS;
pub const FORMAT: &str = car_config::names::TASKS_FORMAT;
pub const FILE_LIMIT: u64 = 16 * 1024;
/// How many tasks one arming waits for at most, and how many cut-offs one task is followed through.
pub const MOST: usize = 16;
pub const LOCK_SECONDS: f64 = 5.0;
const KEYS: [&str; 6] = [
    "format",
    "nonce",
    "armed_at",
    "failed",
    "interrupted",
    "tasks",
];

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    match value {
        Value::Object(map) => map.get(key).unwrap_or(&car_machine::json::NULL),
        _ => &car_machine::json::NULL,
    }
}

pub fn path_of(paths: &Paths) -> PathBuf {
    Path::new(&paths.advanced_dir).join(FILE_NAME)
}

// ---------------------------------------------------------------------------------------------- the list
fn exactly(map: &Map, keys: &[&str]) -> bool {
    map.len() == keys.len()
        && keys
            .iter()
            .all(|key| map.contains_key(&car_machine::json::Str::new(key)))
}

/// `valid(document)`: exactly its keys, a power nonce, a number, two booleans, 1 to MOST tasks each exactly a
/// conversation id and a turn id, no conversation twice.
pub fn valid(document: &Value) -> bool {
    let Value::Object(map) = document else {
        return false;
    };
    if !exactly(map, &KEYS) || *field(document, "format") != word(FORMAT) {
        return false;
    }
    if !ids::is_power_nonce(field(document, "nonce"))
        || !matches!(field(document, "armed_at"), Value::Int(_) | Value::Float(_))
    {
        return false;
    }
    if !matches!(field(document, "failed"), Value::Bool(_))
        || !matches!(field(document, "interrupted"), Value::Bool(_))
    {
        return false;
    }
    let Value::Array(tasks) = field(document, "tasks") else {
        return false;
    };
    if !(1..=MOST).contains(&tasks.len()) {
        return false;
    }
    let mut threads: Vec<&Value> = Vec::new();
    for task in tasks {
        let Value::Object(each) = task else {
            return false;
        };
        if !exactly(each, &["thread_id", "turn_id"])
            || !ids::is_uuid(field(task, "thread_id"))
            || !ids::is_uuid(field(task, "turn_id"))
        {
            return false;
        }
        let thread = field(task, "thread_id");
        if threads.iter().any(|seen| **seen == *thread) {
            return false;
        }
        threads.push(thread);
    }
    true
}

/// `read(paths)`: the list as it may be believed, or None: missing, a link, too large, unreadable or not valid.
pub fn read(paths: &Paths) -> Option<Value> {
    let path = path_of(paths);
    let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
    if car_config::paths::is_link(&path.to_string_lossy())
        || car_config::paths::is_link(&parent.to_string_lossy())
    {
        return None;
    }
    if std::fs::metadata(&path).ok()?.len() > FILE_LIMIT {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let document = car_machine::compat::loads(&text).ok()?;
    valid(&document).then_some(document)
}

/// The list's bytes as `json.dump(document, handle, sort_keys=True)` writes them.
pub fn text_of(document: &Value) -> Option<String> {
    car_machine::json::to_string(document, &Options::new().sort_keys(true)).ok()
}

/// `write(paths, document)`: written whole under the list's named lock (a temporary file flushed, then moved over
/// it); false where it is not valid, the lock was not had, or Windows refused - with nothing left behind.
pub fn write(paths: &Paths, document: &Value) -> bool {
    if !valid(document) {
        return false;
    }
    let path = path_of(paths);
    let Some(parent) = path.parent().map(Path::to_path_buf) else {
        return false;
    };
    if std::fs::create_dir_all(&parent).is_err()
        || car_config::paths::is_link(&parent.to_string_lossy())
    {
        return false;
    }
    let Ok(mut lock) = car_platform::sync::Mutex::new(&path.to_string_lossy(), LOCK_SECONDS) else {
        return false;
    };
    if lock.enter().is_err() {
        return false;
    }
    let Some(text) = text_of(document) else {
        return false;
    };
    let Some((temporary, mut handle)) =
        temporary_in(&parent, car_config::names::POWER_TASKS_PREFIX, ".tmp")
    else {
        return false;
    };
    let written = handle
        .write_all(text.as_bytes())
        .and_then(|()| handle.flush())
        .and_then(|()| handle.sync_all());
    drop(handle);
    if written.is_ok() && car_platform::files::replace(&temporary, &path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&temporary);
    false
}

/// `tempfile.mkstemp(dir=folder, prefix=..., suffix=...)`: a new file of its own name, opened for writing.
pub fn temporary_in(folder: &Path, prefix: &str, suffix: &str) -> Option<(PathBuf, std::fs::File)> {
    for _ in 0..100 {
        let mut bytes = [0u8; 6];
        car_platform::random::fill(&mut bytes).ok()?;
        let name: String = bytes
            .iter()
            .map(|byte| char::from(b"abcdefghijklmnopqrstuvwxyz0123456789_"[*byte as usize % 37]))
            .collect();
        let candidate = folder.join(format!("{prefix}{name}{suffix}"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Some((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
}

/// `remove(paths)`: the list gone, where it is. Never raises.
pub fn remove(paths: &Paths) {
    let path = path_of(paths);
    if !car_config::paths::is_link(&path.to_string_lossy()) {
        let _ = std::fs::remove_file(&path);
    }
}
