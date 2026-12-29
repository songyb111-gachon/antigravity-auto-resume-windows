//! Compatibility files are supplied by the caller. Only the refreshed copy is writable.
use crate::{
    files::{self, Fault, Stamp},
    nonce,
};
use app_antigravity::readiness::{
    compat::{self, Announcement, DesktopData, Executable, Refusal, Selected, Verdict},
    reported::{self, Counts, State, Table},
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

/// Hold the parents against renames. A local folder may have moved behind
/// a junction. Ignoring its bundle could lose a verdict that blocks sending.
/// The final file is always opened directly with OPEN_REPARSE_POINT.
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
        const OPEN_REPARSE_POINT: u32 = 0x00200000;
        const BACKUP_SEMANTICS: u32 = 0x02000000;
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

fn stamp(path: &Path) -> Result<Stamp, Fault> {
    let _held = parents(path, false)?;
    Stamp::read(path)
}

fn bytes(path: &Path, limit: usize) -> Result<Vec<u8>, Fault> {
    let _held = parents(path, false)?;
    files::read_capped(path, limit)
}
fn refusal(fault: Fault) -> Refusal {
    match fault {
        Fault::TooLarge => Refusal::TooLarge,
        _ => Refusal::Unreadable,
    }
}
pub fn read_desktop_data(path: &Path) -> Result<DesktopData, Refusal> {
    compat::parse_desktop_data(&bytes(path, compat::MAX_BYTES).map_err(refusal)?)
}
pub fn desktop_data(bundled: &Path, refreshed: &Path) -> Selected {
    let bundle = read_desktop_data(bundled).ok();
    let cache = match bytes(refreshed, compat::MAX_BYTES) {
        Ok(raw) => compat::parse_desktop_data(&raw).map(Some),
        Err(Fault::NotFound) => Ok(None),
        Err(fault) => Err(refusal(fault)),
    };
    compat::desktop_data(bundle, cache)
}

/// A unique file beside the target, flushed before the single rename (write_json_atomic).
fn write(path: &Path, document: &[u8]) -> Result<(), Fault> {
    let _held = parents(path, true)?;
    let folder = path.parent().ok_or(Fault::NotPlain)?;
    let temporary = folder.join(format!(
        "desktop-compat.{}.json.tmp",
        nonce().ok_or(Fault::Other)?
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&temporary)?;
    let result = file.write_all(document).and_then(|_| file.sync_all());
    drop(file);
    let done = result.and_then(|_| fs::rename(&temporary, path));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(done?)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Import {
    pub reason: Option<Refusal>,
    pub sequence: Option<u32>,
}
impl Import {
    pub fn imported(&self) -> bool {
        self.reason.is_none()
    }
}
pub fn import_desktop_data(bundled: &Path, refreshed: &Path, source: &Path) -> Import {
    if !source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return Import {
            reason: Some(Refusal::NotAJsonFile),
            sequence: None,
        };
    }
    let new = match read_desktop_data(source) {
        Ok(data) => data,
        Err(reason) => {
            return Import {
                reason: Some(reason),
                sequence: None,
            };
        }
    };
    let result = compat::import_desktop_data(&desktop_data(bundled, refreshed), &new)
        .and_then(|_| new.document())
        .and_then(|doc| write(refreshed, &doc).map_err(|_| Refusal::WriteFailed));
    Import {
        reason: result.err(),
        sequence: Some(new.sequence()),
    }
}

fn read_table(read: impl FnOnce(usize) -> Result<Vec<u8>, Fault>) -> Result<Table, Refusal> {
    let raw = read(reported::MAX_BYTES).map_err(refusal)?;
    reported::parse(&raw)
}

#[test]
fn reports_are_bounded_before_parsing() {
    // The parser has its own cap, so the final refusal alone cannot prove
    // that the reader did not first fetch an oversized file.
    let result = read_table(|limit| {
        assert_eq!(limit, 128 * 1024);
        Err(Fault::TooLarge)
    });
    assert_eq!(result, Err(Refusal::TooLarge));
}

/// One view's bundled community table. A rejected file is also parsed only once per stamp.
#[derive(Default)]
pub struct Reports {
    held: Option<(PathBuf, Stamp, Result<Table, Refusal>)>,
}
impl Reports {
    pub fn lookup(&mut self, path: &Path, version: Option<&str>) -> (State, Counts) {
        if reported::named(version).is_none() {
            return reported::lookup(version, Ok(None));
        }
        let mark = match stamp(path) {
            Ok(mark) => mark,
            Err(Fault::NotFound) => return reported::lookup(version, Ok(None)),
            Err(_) => return reported::lookup(version, Err(Refusal::Unreadable)),
        };
        if self
            .held
            .as_ref()
            .is_none_or(|(name, old, _)| name != path || *old != mark)
        {
            let table = read_table(|limit| bytes(path, limit));
            self.held = Some((path.to_owned(), mark, table));
        }
        let table = self
            .held
            .as_ref()
            .map(|(_, _, t)| t.as_ref().map_err(|e| *e))
            .transpose();
        reported::lookup(version, table)
    }
}

#[derive(PartialEq, Eq)]
struct Key {
    refreshed: Result<Stamp, Fault>,
    program: Option<(String, Result<Stamp, Fault>)>,
}

/// The bundle is fixed for the watcher's lifetime. Check the choice on each poll,
/// but ask the held executable for its version only on a change.
pub struct DesktopVerdict {
    bundled: PathBuf,
    refreshed: PathBuf,
    last: Option<(Key, Announcement)>,
}
impl DesktopVerdict {
    pub fn new(bundled: &Path, refreshed: &Path) -> Self {
        Self {
            bundled: bundled.into(),
            refreshed: refreshed.into(),
            last: None,
        }
    }
    /// Pass the path and origin from discover_held and its file_version as the lazy read.
    pub fn word(
        &mut self,
        found: Option<(&Path, Executable)>,
        read: impl FnOnce() -> Option<String>,
        log: impl FnMut(&str),
    ) -> Verdict {
        let found = found.filter(|(_, source)| *source != Executable::NotFound);
        let program = found.map(|(path, _)| {
            (
                path.to_string_lossy().replace('/', "\\").to_lowercase(),
                stamp(path),
            )
        });
        let key = Key {
            refreshed: stamp(&self.refreshed),
            program,
        };
        if let Some((old, said)) = &self.last
            && *old == key
        {
            return said.word;
        }
        let data = desktop_data(&self.bundled, &self.refreshed);
        let version = found.and_then(|_| read());
        let next = Announcement::new(
            &data,
            version.as_deref(),
            found.map_or(Executable::NotFound, |(_, source)| source),
        );
        if self.last.as_ref().is_none_or(|(_, said)| *said != next) {
            next.say(log);
        }
        let word = next.word;
        self.last = Some((key, next));
        word
    }
}
