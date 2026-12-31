//! What the status says of a watcher running without its supervisor (`engine/supervise.py`'s view).

use std::path::Path;

use car_machine::json::Value;

use crate::control::kit::text as word;

pub const CAPABILITY: &str = "crash_restart";
/// Written by the launcher where a watcher runs in its own process for want of an answer: its pid and the word.
pub const UNSUPERVISED_FILE: &str = car_config::names::UNSUPERVISED;

/// `view(runtime)`: `{"crash_restart": {"unsupervised": word}}` while crash_restart stands on (`armed`) and the watcher
/// running now started without its supervisor - the file's process still running (`process_there`) - else `{}`.
pub fn view(armed: bool, logs_dir: &Path, process_there: &dyn Fn(i64) -> bool) -> Value {
    let mut found = car_machine::json::Map::new();
    if !armed {
        return Value::Object(found);
    }
    let Ok(bytes) = std::fs::read(logs_dir.join(UNSUPERVISED_FILE)) else {
        return Value::Object(found);
    };
    // read_text(encoding="utf-8"): a byte that is not UTF-8 is a UnicodeDecodeError, a ValueError.
    let Ok(text) = String::from_utf8(bytes) else {
        return Value::Object(found);
    };
    // Universal newlines change nothing `split()` sees.
    let parts: Vec<&str> = text
        .split(car_machine::pytext::is_space)
        .filter(|part| !part.is_empty())
        .collect();
    let [pid, said] = parts.as_slice() else {
        return Value::Object(found);
    };
    let Some(parsed) = car_machine::pytext::parse_int(pid, 10) else {
        return Value::Object(found);
    };
    let pid = match parsed.magnitude.and_then(|m| i64::try_from(m).ok()) {
        Some(m) if parsed.negative => -m,
        Some(m) => m,
        // Past what a process id can be: no such process is there.
        None => return Value::Object(found),
    };
    if process_there(pid) {
        let mut inner = car_machine::json::Map::new();
        inner.insert("unsupervised".into(), word(said));
        found.insert(CAPABILITY.into(), Value::Object(inner));
    }
    Value::Object(found)
}
