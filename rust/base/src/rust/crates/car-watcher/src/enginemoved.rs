//! `App.engine_moved()`'s decision (`runtime/app.py`, v0.6.24 final), apart from the command's App that keeps the
//! backend (cliengine.rs): whether the engine is named (never second-guessed), which engines the app's main serves from
//! instead that are official (OpenAI's signature, asked of a [`System`]) with their files' stamps, and whether the
//! engine moved - its file gone or replaced, or the app serving from another official engine. Each input is a
//! parameter, so a test hands in the app's served paths, Windows' signature answers and the stamps (seat heldfix).

use std::collections::{BTreeMap, BTreeSet};

use car_codex::system::System;

/// `_file_stamp(path)`: (size, write time in ns), or None when nothing stands there.
pub type Stamp = Option<(u64, u128)>;

/// `_file_stamp(path)` of the file itself.
pub fn file_stamp(path: &str) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), modified))
}

/// `os.path.normcase`.
fn normcase(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

/// The named engine, never second-guessed: the override (`--codex-exe` or the `codex_exe` setting), else
/// `CODEX_AUTO_RESUME_CODEX_EXE`; an empty one names nothing.
pub fn named(codex_exe: Option<&str>, env: &dyn Fn(&str) -> Option<String>) -> bool {
    codex_exe.is_some_and(|named| !named.is_empty())
        || env(car_config::paths::ENV_CODEX_EXE).is_some_and(|found| !found.is_empty())
}

/// `_served_elsewhere()`: of the engines the app's main serves from instead (`served`), the official ones, each with
/// its file's stamp (one that cannot be stamped is left out); none where the engine is named.
pub fn served_elsewhere(
    system: &dyn System,
    served: Vec<String>,
    named: bool,
    stamp: &dyn Fn(&str) -> Stamp,
) -> BTreeSet<(String, (u64, u128))> {
    if served.is_empty() || named {
        return BTreeSet::new();
    }
    let mut stamps: BTreeMap<String, Stamp> = BTreeMap::new();
    for path in served {
        if car_codex::pairing::official_engine(system, &path).0 {
            stamps.insert(normcase(&path), stamp(&path));
        }
    }
    stamps
        .into_iter()
        .filter_map(|(key, stamp)| stamp.map(|stamp| (key, stamp)))
        .collect()
}

/// Why the engine moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// The file found earlier is gone or was replaced.
    Replaced,
    /// The app's main serves from another official engine.
    Elsewhere,
}

impl Moved {
    /// The line `engine_moved` logs for it.
    pub fn line(self) -> &'static str {
        match self {
            Moved::Replaced => {
                "the Codex engine found earlier is gone or was replaced; looking for it again"
            }
            Moved::Elsewhere => {
                "the ChatGPT app runs its Codex server from another official Codex engine than the one found earlier; looking for it again"
            }
        }
    }
}

/// `engine_moved()` of a fresh App: the engine found's stamp now against the one kept with it, then - only where it
/// is the same - whether the app serves from another official engine (`elsewhere`, asked only then).
pub fn moved(now: Stamp, kept: Stamp, elsewhere: impl FnOnce() -> bool) -> Option<Moved> {
    if now != kept {
        Some(Moved::Replaced)
    } else if elsewhere() {
        Some(Moved::Elsewhere)
    } else {
        None
    }
}
