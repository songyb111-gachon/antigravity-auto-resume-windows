//! Helpers that know nothing of Codex and only happen to live in its crate. They open no Codex file and start nothing,
//! so every product may link them. Named here once, so that no caller names that crate for them.

/// Upper and lower case letters matched as the first version's patterns matched them.
pub use car_codex::refold;
/// The labels of a skipped turn this version does not know, read from rows already in hand.
pub use car_codex::unknown;

/// The clock a reader's deadline is given on (its zero is not the zero of car-watcher's own clock).
pub fn reader_clock() -> f64 {
    car_codex::rollout::monotonic()
}

/// Write JSON beside `path` and move it into place: whole, or not at all.
pub fn write_json_atomic(
    path: &str,
    written: &car_machine::json::Value,
    prefix: &str,
) -> std::io::Result<()> {
    car_codex::compat::files::write_json_atomic(path, written, prefix)
        .map_err(|_| std::io::ErrorKind::Other.into())
}
