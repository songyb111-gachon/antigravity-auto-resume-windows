//! Opening, reading, making and removing files: each with its share mode, its bound and a fault that says what happened.
use crate::win;
use app_antigravity::relay::worker::Created;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::Duration;

const SHARE_READ: u32 = 1;
const SHARE_ALL: u32 = 1 | 2 | 4;
/// Open a link itself and not what it leads to, so that it can be seen for one on the very handle that is read.
const OPEN_LINK_ITSELF: u32 = 0x0020_0000;
const REPARSE_POINT: u32 = 0x400;

/// How often a file that something holds is looked at again, and the wait between (`HELD_LOOKS`, `HELD_WAIT`).
// Leave a margin beyond one full second, even on high-resolution timers.
pub const HELD_LOOKS: u32 = 24;
pub const HELD_WAIT: Duration = Duration::from_millis(50);

/// Why a file could not be used. "Nothing there" is a word of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NotFound,
    /// Somebody holds it in a way that does not go together with this. It passes.
    Busy,
    /// Windows refuses it. A file that is just being deleted answers the same way.
    Refused,
    /// A link, a junction or a folder where a plain file or folder has to be.
    NotPlain,
    TooLarge,
    /// It was another file, or another length, after it was read.
    Changed,
    /// Its name is of a kind that is never opened (`app_antigravity::forbidden`). It was not opened.
    Forbidden,
    /// It was read and is not what it should be.
    Malformed,
    /// A database without a table or column this version knows.
    OtherShape,
    Other,
}
impl Fault {
    pub fn of(error: &io::Error) -> Self {
        match error.raw_os_error() {
            Some(2 | 3) => Self::NotFound,
            // Sharing violation, lock violation.
            Some(32 | 33) => Self::Busy,
            Some(5) => Self::Refused,
            _ => match error.kind() {
                io::ErrorKind::NotFound => Self::NotFound,
                io::ErrorKind::PermissionDenied => Self::Refused,
                _ => Self::Other,
            },
        }
    }
    /// Whether another look a moment later may find it otherwise. The published relay waits for both.
    pub fn may_pass(self) -> bool {
        matches!(self, Self::Busy | Self::Refused)
    }
}
impl From<io::Error> for Fault {
    fn from(error: io::Error) -> Self {
        Self::of(&error)
    }
}

/// With whom a read shares the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    /// With readers, writers and removers: this read never stands in anybody's way. For files others replace.
    Everyone,
    /// With readers alone. It fails while somebody holds the file for removal, which is what the relay needs of a request
    /// it took (`worker::Marked::read`).
    ReadersOnly,
}

pub(crate) fn is_link(found: &Metadata) -> bool {
    found.file_attributes() & REPARSE_POINT != 0
}

/// Hold every folder above `path` against renames, and refuse one that is a link. A local folder may have moved behind a
/// junction: ignoring what it holds could lose a verdict that blocks sending. The final file is the caller's to check.
pub(crate) fn parents(path: &Path, create: bool) -> Result<Vec<File>, Fault> {
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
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
        let handle = OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(OPEN_LINK_ITSELF | BACKUP_SEMANTICS)
            .open(folder)?;
        if !is_local_folder(folder, &handle.metadata()?) {
            return Err(Fault::NotPlain);
        }
        held.push(handle);
    }
    Ok(held)
}

/// Keep the existing state file and its parents in place while SQLite
/// opens the same name. Nobody gets to supply a link or an empty file.
pub fn pin_database(path: &Path) -> Result<Vec<File>, Fault> {
    let mut held = parents(path, false)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .custom_flags(OPEN_LINK_ITSELF)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || is_link(&meta) || meta.len() == 0 {
        return Err(Fault::NotPlain);
    }
    held.push(file);
    Ok(held)
}

/// Write a setting or a memory that outlives a power cut: a unique file beside the target, flushed before the single
/// rename (`write_json_atomic`). [`write_whole`] is for the relay's short-lived files.
pub(crate) fn keep_json(path: &Path, document: &[u8]) -> Result<(), Fault> {
    let _held = parents(path, true)?;
    let folder = path.parent().ok_or(Fault::NotPlain)?;
    let name = path.file_stem().and_then(|name| name.to_str());
    let temporary = temporary(name.ok_or(Fault::NotPlain)?).ok_or(Fault::Other)?;
    let temporary = folder.join(temporary);
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .open(&temporary)?;
    let result = file.write_all(document).and_then(|()| file.sync_all());
    drop(file);
    let done = result.and_then(|()| fs::rename(&temporary, path));
    if done.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    Ok(done?)
}

/// The name such a file has until it is whole. Eight characters, as Python's `mkstemp` gives: by that the uninstaller knows
/// one that a power cut left behind.
pub fn temporary(stem: &str) -> Option<String> {
    let nonce = win::nonce()?;
    Some(format!("{stem}.{}.json.tmp", nonce.get(..8)?))
}

/// Whether two paths resolve to the same existing file or directory on Windows (`Path.samefile`).
pub(crate) fn same_file(first: &Path, second: &Path) -> bool {
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let id = |path: &Path| {
        OpenOptions::new()
            .access_mode(0x80)
            .share_mode(SHARE_ALL)
            .custom_flags(BACKUP_SEMANTICS)
            .open(path)
            .ok()
            .and_then(|file| win::file_id(&file).ok())
    };
    id(first).zip(id(second)).is_some_and(|(a, b)| a == b)
}

/// Whether this is a folder on this PC: a plain one, or a junction, which leads to a folder of this PC only. A symbolic link
/// to a folder may lead anywhere and is none (`os.lstat` in the reference tells the two apart as well).
pub(crate) fn is_local_folder(path: &Path, found: &Metadata) -> bool {
    const JUNCTION: u32 = 0xa000_0003;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    found.is_dir()
        || found.file_type().is_symlink_dir()
            && OpenOptions::new()
                .access_mode(0x80)
                .share_mode(SHARE_ALL)
                .custom_flags(OPEN_LINK_ITSELF | BACKUP_SEMANTICS)
                .open(path)
                .is_ok_and(|entry| win::link_kind(&entry) == Some(JUNCTION))
}

/// Read a whole small file, at most `limit` bytes.
pub fn read(path: &Path, limit: usize, sharing: Sharing) -> Result<Vec<u8>, Fault> {
    let share = match sharing {
        Sharing::Everyone => SHARE_ALL,
        Sharing::ReadersOnly => SHARE_READ,
    };
    let file = OpenOptions::new()
        .read(true)
        .share_mode(share)
        .custom_flags(OPEN_LINK_ITSELF)
        .open(path)?;
    let found = file.metadata()?;
    if is_link(&found) || !found.is_file() {
        return Err(Fault::NotPlain);
    }
    let mut out = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut out)?;
    if out.len() > limit {
        return Err(Fault::TooLarge);
    }
    Ok(out)
}

/// Compatibility documents over the download cap must cost only a metadata read.
/// Keep the read bound too, in case the file grows while it is open.
pub(crate) fn read_capped(path: &Path, limit: usize) -> Result<Vec<u8>, Fault> {
    let file = open_growing(path)?;
    if file.metadata()?.len() > limit as u64 {
        return Err(Fault::TooLarge);
    }
    let mut out = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut out)?;
    if out.len() > limit {
        return Err(Fault::TooLarge);
    }
    Ok(out)
}

/// Why Windows will not open this file for reading, where it will not. It is closed again at once.
pub fn why_not(path: &Path) -> Option<Fault> {
    let open = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .open(path);
    open.err().map(|error| Fault::of(&error))
}

/// Read a file somebody may be adding to, at most `limit` bytes, and say what it was before and after on the same handle.
pub fn read_growing(path: &Path, limit: usize) -> Result<(Vec<u8>, Stamp, Stamp), Fault> {
    let file = open_growing(path)?;
    let before = Stamp::of(&file)?;
    let mut out = Vec::new();
    (&file)
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut out)?;
    if out.len() > limit {
        return Err(Fault::TooLarge);
    }
    Ok((out, before, Stamp::of(&file)?))
}
/// What tells one state of a file from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    identity: crate::win::FileId,
    pub length: u64,
    written: u64,
    created: u64,
}
impl Stamp {
    pub(crate) fn changed_ns(self) -> i128 {
        (i128::from(self.written) - 116_444_736_000_000_000) * 100
    }
    pub(crate) fn identity_bytes(self) -> [u8; 24] {
        self.identity.bytes()
    }
    pub(crate) fn of(file: &File) -> Result<Self, Fault> {
        let found = file.metadata()?;
        Ok(Self {
            identity: crate::win::file_id(file)?,
            length: found.file_size(),
            written: found.last_write_time(),
            created: found.creation_time(),
        })
    }
    /// Asked of an open handle: what a folder's listing says of a file that is still being written to can be old.
    pub fn read(path: &Path) -> Result<Self, Fault> {
        Self::of(&open_growing(path)?)
    }
}
/// Shared with everybody: the app goes on writing, renaming and removing while this reads.
pub(crate) fn open_growing(path: &Path) -> Result<File, Fault> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(SHARE_ALL)
        .custom_flags(OPEN_LINK_ITSELF)
        .open(path)?;
    let found = file.metadata()?;
    if is_link(&found) || !found.is_file() {
        return Err(Fault::NotPlain);
    }
    Ok(file)
}

/// Move `from` to `to` for one alone. Two renames by name can both succeed: each opens the file before either moves it, and
/// the second moves it on from where the first put it. So the file is held first, in a way that lets nobody else in who
/// would move or remove it.
pub fn take(from: &Path, to: &Path) -> Result<(), Fault> {
    let to = win::rename_target(&std::path::absolute(to)?);
    Ok(win::rename_held(&hold(from)?, &to)?)
}

fn hold(path: &Path) -> Result<File, Fault> {
    const DELETE: u32 = 0x0001_0000;
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let file = OpenOptions::new()
        .access_mode(DELETE | 0x80) // FILE_READ_ATTRIBUTES for the check on this handle.
        .share_mode(SHARE_READ)
        .custom_flags(OPEN_LINK_ITSELF | BACKUP_SEMANTICS)
        .open(path)?;
    let found = file.metadata()?;
    if !found.is_file() || is_link(&found) {
        return Err(Fault::NotPlain);
    }
    Ok(file)
}

/// Look again while something holds the file, for about a second.
pub fn patiently<T>(
    sleep: impl Fn(Duration),
    mut look: impl FnMut() -> Result<T, Fault>,
) -> Result<T, Fault> {
    let mut last = look();
    for _ in 1..HELD_LOOKS {
        match last {
            Err(fault) if fault.may_pass() => sleep(HELD_WAIT),
            done => return done,
        }
        last = look();
    }
    last
}

/// Make an empty marker, which fails where the file exists. Nothing is written into it, and it is closed at once.
pub fn make_marker(path: &Path) -> Created {
    // An older sidecar can still sweep this shared folder. Make the claim
    // read-only at creation so its ordinary unlink cannot erase the proof.
    const FILE_ATTRIBUTE_READONLY: u32 = 1;
    let made = OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(FILE_ATTRIBUTE_READONLY)
        .share_mode(SHARE_ALL)
        .open(path);
    match made {
        Ok(_) => Created::Made,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Created::Exists,
        Err(_) => match is_there(path) {
            Some(false) => Created::Failed,
            _ => Created::Unknown,
        },
    }
}

/// Whether a file of this name is there. `None` where that cannot be told.
pub fn is_there(path: &Path) -> Option<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Some(true),
        Err(error) if Fault::of(&error) == Fault::NotFound => Some(false),
        Err(_) => None,
    }
}

/// How far writing a file whole came before it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPublished {
    /// The file under its own name was never touched, so nobody can have seen it.
    Before(Fault),
    /// Giving it its name failed. By what Windows says it has it not, and nobody should build on that.
    AtTheName(Fault),
}

/// The file name of a file that is still being written: the reader of every folder looks for other shapes.
pub fn is_unfinished(name: &str) -> bool {
    name.strip_suffix(".part")
        .is_some_and(app_antigravity::relay::name::is_request_id)
}

/// Write a file whole or not at all: under a name nobody looks for, then renamed (`relay.atomic_json`). It replaces what is
/// there. The bytes are not flushed to the disk: a power cut ends every request anyway, since a start of Windows takes
/// longer than a request lives, and an answer that is lost leaves its request unclear.
pub fn write_whole(
    folder: &Path,
    name: &str,
    bytes: &[u8],
    sleep: impl Fn(Duration),
    written: impl FnOnce(),
) -> Result<(), NotPublished> {
    let nonce = win::nonce().ok_or(NotPublished::Before(Fault::Other))?;
    let unfinished = folder.join(format!("{nonce}.part"));
    let write = || -> io::Result<()> {
        // Shared with nobody: no one has business with it before it has its name.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&unfinished)?;
        file.write_all(bytes)
    };
    let before = write().map_err(|error| NotPublished::Before(Fault::of(&error)));
    let done = before.and_then(|()| {
        written();
        // A virus scanner may hold the new file, or a reader the old one, for a moment.
        patiently(sleep, || Ok(fs::rename(&unfinished, folder.join(name))?))
            .map_err(NotPublished::AtTheName)
    });
    if done.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    done
}

/// Add one line to a log others may read, add to or remove meanwhile. A log that cannot be written changes nothing.
pub fn append_line(path: &Path, line: &str) {
    let open = || -> io::Result<File> {
        OpenOptions::new()
            .append(true)
            .create(true)
            .share_mode(SHARE_ALL)
            .custom_flags(OPEN_LINK_ITSELF)
            .open(path)
    };
    if let Ok(mut file) = open()
        && file.metadata().is_ok_and(|found| !is_link(&found))
    {
        // One write, so that two relays never mix their lines.
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
}

/// One file of a folder.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// Seconds since 1970 of its last write. `None` where it cannot be read.
    pub written_at: Option<f64>,
    pub plain_file: bool,
}
/// The names in a folder, at most `limit`, in their order. The flag says whether these are all. A name that is no text is
/// nobody's here and is left out.
pub fn list(folder: &Path, limit: usize) -> Result<(Vec<Entry>, bool), Fault> {
    let mut out = Vec::new();
    let mut whole = true;
    for entry in fs::read_dir(folder)? {
        let Ok(entry) = entry else {
            whole = false;
            continue;
        };
        if out.len() >= limit {
            whole = false;
            break;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        // From the listing itself: the file is not opened.
        let found = entry.metadata().ok();
        out.push(Entry {
            name,
            written_at: found.as_ref().and_then(|found| {
                let at = found.modified().ok()?;
                let since = at.duration_since(std::time::UNIX_EPOCH).ok()?;
                Some(since.as_secs_f64())
            }),
            plain_file: found.is_some_and(|found| found.is_file() && !is_link(&found)),
        });
    }
    out.sort_by(|one, two| one.name.cmp(&two.name));
    Ok((out, whole))
}

/// A folder that is there and is no link. With `create` it is made where it is missing, but never the folders above it.
pub fn plain_folder(path: &Path, create: bool) -> Result<(), Fault> {
    if create
        && let Err(error) = fs::create_dir(path)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(Fault::of(&error));
    }
    let found = fs::symlink_metadata(path)?;
    if found.is_dir() && !is_link(&found) {
        Ok(())
    } else {
        Err(Fault::NotPlain)
    }
}
