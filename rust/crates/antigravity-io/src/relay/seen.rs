//! File-backed memory of whether this version has seen Antigravity's relay on (`relay.read_relay_seen`,
//! `relay.RelaySeen`).
//!
//! Bounded to `SEEN_MAX_BYTES`, written whole or not at all in Python's exact `write_json_atomic` form,
//! and never following a link at the destination.
use crate::files::{self, Fault};
use app_antigravity::relay::seen::{Kept, RelaySeen as PureSeen, SEEN_MAX_BYTES};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Fail-closed reader for `config/relay-seen.json` (`relay.read_relay_seen`).
pub fn read_relay_seen(path: &Path) -> Option<Kept> {
    let raw = files::read_capped(path, SEEN_MAX_BYTES).ok()?;
    Kept::read(&raw)
}

/// Write `config/relay-seen.json` whole or not at all in Python's exact `write_json_atomic` form.
/// Refuses a link or directory at `path` without touching it.
pub fn write_relay_seen(path: &Path, kept: &Kept) -> Result<(), Fault> {
    let document = kept.encode().ok_or(Fault::Malformed)?;
    let _held = files::parents(path, true)?;
    match fs::symlink_metadata(path) {
        Ok(meta) if files::is_link(&meta) || !meta.is_file() => return Err(Fault::NotPlain),
        Ok(_) => {}
        Err(err) if Fault::of(&err) == Fault::NotFound => {}
        Err(err) => return Err(Fault::of(&err)),
    }
    files::keep_json(path, &document)
}

/// Watcher's persisted memory of whether this product version has seen the relay on (`relay.RelaySeen`).
pub struct RelaySeen {
    path: PathBuf,
    inner: PureSeen,
}

impl RelaySeen {
    /// Load prior state from `path` (if readable) and initialize for `code_version`.
    pub fn open(path: impl Into<PathBuf>, code_version: Option<&str>) -> Self {
        let path = path.into();
        let before = read_relay_seen(&path);
        Self {
            path,
            inner: PureSeen::new(before, code_version),
        }
    }

    pub fn seen_current(&self) -> bool {
        self.inner.seen_current
    }

    pub fn updated_from(&self) -> Option<&str> {
        self.inner.updated_from.as_deref()
    }

    /// Record one observation and persist only when the kept state changed (`RelaySeen.look`).
    /// Write failures never abort the caller, matching Python's best-effort persistence.
    pub fn look(
        &mut self,
        relay_on: Option<bool>,
        desktop_open: Option<bool>,
        log: impl FnMut(&str),
    ) -> Option<String> {
        self.look_checked(relay_on, desktop_open, log).0
    }

    /// Like [`Self::look`], also reporting whether the file was stamped anew (`Ok(true)`),
    /// left untouched (`Ok(false)`), or failed to write (`Err`).
    pub fn look_checked(
        &mut self,
        relay_on: Option<bool>,
        desktop_open: Option<bool>,
        mut log: impl FnMut(&str),
    ) -> (Option<String>, Result<bool, Fault>) {
        let found = self.inner.look(relay_on, desktop_open);
        if found.newly_unseen
            && let Some(from) = &found.restart_after
        {
            log(&format!(
                "since this product was updated from {from}, Antigravity's relay has not been seen on, \
                 which that version saw; restart Antigravity"
            ));
        }
        let persisted = match &found.keep {
            Some(state) => write_relay_seen(&self.path, state).map(|()| true),
            None => Ok(false),
        };
        (found.restart_after, persisted)
    }
}
