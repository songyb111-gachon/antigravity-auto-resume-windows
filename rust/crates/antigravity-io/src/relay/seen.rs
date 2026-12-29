//! File-backed memory of whether this version has seen Antigravity's relay on (`relay.read_relay_seen`,
//! `relay.RelaySeen`).
//!
//! Bounded to `SEEN_MAX_BYTES`, written whole or not at all in Python's exact `write_json_atomic` form,
//! and never following a link at the destination.
use crate::{
    files::{self, Fault},
    nonce,
};
use app_antigravity::relay::seen::{Kept, RelaySeen as PureSeen, SEEN_MAX_BYTES};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// Pin parent folders against links and renames before writing, creating missing ones when asked.
fn parents(path: &Path, create: bool) -> Result<Vec<File>, Fault> {
    let absolute = std::path::absolute(path)?;
    let mut held = Vec::new();
    let folders: Vec<_> = absolute.ancestors().skip(1).collect();
    for folder in folders.into_iter().rev().skip(1) {
        if create
            && let Err(error) = fs::create_dir(folder)
            && error.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let handle = OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .open(folder)?;
        let info = handle.metadata()?;
        if !files::is_local_folder(folder, &info) {
            return Err(Fault::NotPlain);
        }
        held.push(handle);
    }
    Ok(held)
}

/// Fail-closed reader for `config/relay-seen.json` (`relay.read_relay_seen`).
pub fn read_relay_seen(path: &Path) -> Option<Kept> {
    let raw = files::read_capped(path, SEEN_MAX_BYTES).ok()?;
    Kept::read(&raw)
}

/// Write `config/relay-seen.json` whole or not at all in Python's exact `write_json_atomic` form.
/// Refuses a link or directory at `path` without touching it.
pub fn write_relay_seen(path: &Path, kept: &Kept) -> Result<(), Fault> {
    let document = kept.encode().ok_or(Fault::Malformed)?;
    let _held = parents(path, true)?;
    match fs::symlink_metadata(path) {
        Ok(meta) if files::is_link(&meta) || !meta.is_file() => return Err(Fault::NotPlain),
        Ok(_) => {}
        Err(err) if Fault::of(&err) == Fault::NotFound => {}
        Err(err) => return Err(Fault::of(&err)),
    }
    let folder = path.parent().ok_or(Fault::NotPlain)?;
    let temporary = folder.join(format!(
        "relay-seen.{}.json.tmp",
        nonce().ok_or(Fault::Other)?
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&temporary)?;
    let result = file.write_all(&document).and_then(|()| file.sync_all());
    drop(file);
    let done = result.and_then(|()| fs::rename(&temporary, path));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(done?)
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
