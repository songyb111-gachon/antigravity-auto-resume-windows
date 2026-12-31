//! See your other PCs (`fleet_view`, v0.6.22): this PC's status in a folder the person syncs themselves, and the
//! other PCs' files read from it (seat S7.2e2, `engine/fleet.py`). There is no network code here: the folder may be a
//! network share Windows reaches, and this only opens files there.
//!
//! At P8, at most every EVERY seconds, a thread of its own writes `<folder>/<alias>.json` - statusfile's closed document
//! with the alias and the edition, nothing else (KEYS, `clean`) - whole or not at all, and replaces only a regular file
//! that says it is this PC's own (`ours`). The folder is checked on every pass (`folder_problem`). Nothing waits on the
//! folder past BOUND seconds an access: a tick that finds one running longer gives that pass up (LATE). The peers are
//! `*.json` there, at most MOST files of at most LIMIT bytes each, this PC's alias skipped (`read_peers`); a hostile
//! file is ignored and counted. What a pass came to is taken up by the next tick, which alone writes to the state.

use std::cell::RefCell;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use car_config::Paths;
use car_machine::json::{Map, Options, Str, Value};
use car_policy::plug::{Errand, Guards, HookFailed, View};
use car_policy::settings::statusfile;

use super::supervise::{Bound, field, lock, word};
use crate::capabilities::{Binding, Code, Raised, Said, Spoke};
use crate::control::fleet::peers::{
    EVERY, HELD, INSIDE, INVALID, LATE, LINK, MISSING, NOT_OURS, OK, UNSET, WAITING_WORDS,
    alias_valid, casefold,
};
use crate::vocabulary::{OptionKey, WordingKey};

mod own;
pub use own::{ours, remove_if_owned, remove_old_name};

pub const CAPABILITY: &str = crate::control::fleet::CAPABILITY;
pub const FORMAT: &str = car_config::names::FLEET_FORMAT;
pub const EDITION: &str = "advanced";
pub const MOST: usize = 16;
pub const LIMIT: u64 = 16 * 1024;
pub const SCAN_MOST: usize = 1024;
pub const FOLDER_MOST: usize = 248;
pub const PENDING_MOST: i64 = 100_000;
pub const IGNORED_EVERY: f64 = 3600.0;
pub const VERSION_MOST: usize = 32;
pub const BOUND: f64 = 5.0;
pub const REFUSALS: [&str; 3] = [INSIDE, LINK, INVALID];
pub const WROTE: &str = "wrote";
pub const WAITING: &str = "waiting";
pub const REFUSED: &str = "refused";
pub const IGNORED: &str = "ignored";
const CLOUD_MASK: u32 = 0xFFFF_0FFF;
const CLOUD: u32 = 0x9000_001A;
const ONEDRIVE: u32 = 0x8000_0021;
pub const SEEN_NAME: &str = car_config::names::FLEET_SEEN;
pub const SEEN_FORMAT: &str = car_config::names::SEEN_FORMAT;
pub const SEEN_KEYS: [&str; 5] = ["format", "read_at", "ignored", "held", "peers"];
pub const SEEN_LIMIT: u64 = (MOST as u64 + 1) * LIMIT;

/// `KEYS`: exactly what leaves this PC, in the order it is written.
pub fn keys() -> Vec<&'static str> {
    ["format", "alias", "edition"]
        .into_iter()
        .chain(statusfile::KEYS.iter().skip(1).copied())
        .collect()
}

// ---------------------------------------------------------------------------------------------- text helpers
fn version_valid(value: &Value) -> bool {
    let Value::Str(text) = value else {
        return false;
    };
    let Some(text) = text.as_str() else {
        return false;
    };
    let count = text.chars().count();
    (1..=VERSION_MOST).contains(&count)
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-+".contains(c))
}

/// `machine.epoch(value, *EPOCH_CODEX)`: an OverflowError for an int too large to be a float.
fn bounded_time(value: &Value) -> Result<bool, &'static str> {
    let (low, high) = car_machine::domain::states::EPOCH_CODEX;
    car_machine::domain::states::epoch(value, low, high, false, true)
}

fn refused(message: &'static str) -> &'static str {
    let _ = message;
    "ValueError"
}

/// `clean(value, stem)`: `value` exactly as a fleet file may hold it, in KEYS' order, or a ValueError (an
/// OverflowError for a time too large to be a float, as `epoch` raises it).
pub fn clean(value: &Value, stem: Option<&str>) -> Result<Value, &'static str> {
    let Value::Object(map) = value else {
        return Err(refused("fleet keys"));
    };
    let keys = keys();
    if map.len() != keys.len() || !keys.iter().all(|key| map.contains_key(&Str::new(key))) {
        return Err(refused("fleet keys"));
    }
    if *field(value, "format") != word(FORMAT) {
        return Err(refused("fleet keys"));
    }
    let alias = field(value, "alias");
    if !alias_valid(alias) {
        return Err(refused("fleet alias"));
    }
    if let Some(stem) = stem {
        let alias = car_adv_text(alias);
        if casefold(&alias) != casefold(stem) {
            return Err(refused("fleet alias"));
        }
    }
    if *field(value, "edition") != word(EDITION) || !version_valid(field(value, "version")) {
        return Err(refused("fleet words"));
    }
    let next = field(value, "next_check_at");
    if !bounded_time(field(value, "written_at"))?
        || !(matches!(next, Value::Null) || bounded_time(next)?)
    {
        return Err(refused("fleet times"));
    }
    match field(value, "pending") {
        Value::Int(number)
            if number
                .as_i64()
                .is_some_and(|n| (0..=PENDING_MOST).contains(&n)) => {}
        _ => return Err(refused("fleet pending")),
    }
    let mut status = Map::new();
    for key in statusfile::KEYS {
        let held = if *key == "format" {
            word(statusfile::FORMAT)
        } else {
            field(value, key).clone()
        };
        status.insert((*key).into(), held);
    }
    statusfile::clean(&Value::Object(status))?;
    let mut ordered = Map::new();
    for key in keys {
        ordered.insert(key.into(), field(value, key).clone());
    }
    Ok(Value::Object(ordered))
}

fn car_adv_text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// `document(status, alias)`: statusfile's document as this PC's file holds it.
pub fn document(status: &Value, alias: &Value) -> Result<Value, &'static str> {
    let mut made = Map::new();
    made.insert("format".into(), word(FORMAT));
    made.insert("alias".into(), alias.clone());
    made.insert("edition".into(), word(EDITION));
    for key in statusfile::KEYS.iter().skip(1) {
        let Value::Object(source) = status else {
            return Err("TypeError");
        };
        let found = source.get(*key).ok_or("KeyError")?;
        made.insert((*key).into(), found.clone());
    }
    let next = made.get("next_check_at").cloned().unwrap_or(Value::Null);
    if !matches!(next, Value::Null) && !bounded_time(&next)? {
        made.insert("next_check_at".into(), Value::Null);
    }
    clean(&Value::Object(made), None)
}

// ---------------------------------------------------------------------------------------------- the file calls
// Seat proxy5k (a test seam; the product installs none): every call this module makes on a file or a folder goes
// through a [`Folder`] - the product's [`System`] (std::fs and car-platform, the calls as before) unless a harness
// installs its own for a thread ([`with_folder`]). The advanced proxy installs one that asks each call of the test, so a
// test's patched `os.lstat`, `os.replace` or `os.scandir` answers car-adv as it answers the reference, and one that says
// a module function the test replaced (`fleet._read_one`, `fleet.folder_problem`, ...) is to be asked in its place.

/// `stat.S_IFMT` and the three kinds of `st_mode` this module tells apart.
pub const S_IFMT: u32 = 0o170_000;
pub const S_IFDIR: u32 = 0o040_000;
pub const S_IFREG: u32 = 0o100_000;
pub const S_IFLNK: u32 = 0o120_000;
/// `stat.FILE_ATTRIBUTE_REPARSE_POINT`.
const REPARSE: u32 = 0x400;

/// `(st_dev, st_ino)`, as `os.path.samestat` compares two.
pub type Identity = (u64, u128);

/// What `os.lstat`, `os.stat` or `os.fstat` say of a path: `st_mode`, `st_size` (None where the answer has none),
/// `st_file_attributes`, `st_reparse_tag` and the identity (None where it was not looked at).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stat {
    pub mode: u32,
    pub size: Option<u64>,
    pub attributes: u32,
    pub tag: u32,
    pub identity: Option<Identity>,
}

impl Stat {
    /// `stat.S_ISDIR(st_mode)`.
    pub fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }
    /// `stat.S_ISREG(st_mode)`.
    pub fn is_reg(&self) -> bool {
        self.mode & S_IFMT == S_IFREG
    }
    /// `stat.S_ISLNK(st_mode)`.
    pub fn is_link(&self) -> bool {
        self.mode & S_IFMT == S_IFLNK
    }
}

/// What a temporary file came to: its path, and how the write into it went (an Err leaves it for the caller to remove).
pub type Temporary = (String, Result<(), Access>);

/// The module's every call on a file or a folder, by the reference's own names.
pub trait Folder: Send + Sync {
    /// `os.lstat(path)`.
    fn lstat(&self, path: &str) -> Result<Stat, Access>;
    /// `os.stat(path)` (links followed): its identity.
    fn stat(&self, path: &str) -> Result<Stat, Access>;
    /// `os.path.islink(path)`.
    fn islink(&self, path: &str) -> bool;
    /// `os.path.isjunction(path)`.
    fn isjunction(&self, path: &str) -> bool;
    /// `os.path.realpath(path)`.
    fn realpath(&self, path: &str) -> Result<String, Access>;
    /// The names `os.scandir(folder)` gives, in its order, at most `most` of them.
    fn scandir(&self, folder: &str, most: usize) -> Result<Vec<String>, Access>;
    /// `open(path, "rb").read(limit + 1)`.
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Access>;
    /// The same, None where what was opened is not what `before` (its `os.lstat`) said (`os.path.samestat(before,
    /// os.fstat(stream))`): swapped for another since it was looked at.
    fn read_checked(
        &self,
        path: &str,
        limit: u64,
        before: &Stat,
    ) -> Result<Option<Vec<u8>>, Access>;
    /// `tempfile.mkstemp(dir=folder, prefix, suffix)` and `bytes` written into it (`sync`: flushed and `os.fsync`ed).
    /// Err where no temporary could be made.
    fn temporary(
        &self,
        folder: &str,
        prefix: &str,
        suffix: &str,
        bytes: &[u8],
        sync: bool,
    ) -> Result<Temporary, Access>;
    fn publish_new(&self, from: &str, to: &str) -> Result<(), Access> {
        self.replace(from, to)
    }
    /// `os.replace(from, to)`.
    fn replace(&self, from: &str, to: &str) -> Result<(), Access>;
    /// `os.unlink(path)`.
    fn unlink(&self, path: &str) -> Result<(), Access>;
    /// `os.makedirs(path, exist_ok=True)`.
    fn makedirs(&self, path: &str) -> Result<(), Access>;
    /// `_guarded(paths)`: the folders the shared folder may never be inside.
    fn guarded(&self, paths: &Paths) -> Vec<String>;
    /// The answer of `fleet.<name>(*args)` where a test replaced that function (`_linked`, `folder_problem`,
    /// `_read_one`, `read_peers`, `write`), asked in this module's place. None (the product's): this module's own.
    fn replaced(&self, _name: &str, _args: &[Value]) -> Option<Result<Value, Access>> {
        None
    }
}

/// The product's file calls: std::fs and car-platform, as this module made them before the seam.
pub struct System;

fn system_stat(metadata: &std::fs::Metadata, path: &Path) -> Stat {
    use std::os::windows::fs::MetadataExt;
    let kind = if metadata.file_type().is_symlink() {
        S_IFLNK
    } else if metadata.is_dir() {
        S_IFDIR
    } else if metadata.is_file() {
        S_IFREG
    } else {
        0
    };
    let attributes = metadata.file_attributes();
    let tag = if attributes & REPARSE != 0 {
        car_platform::links::reparse_tag(path).unwrap_or(0)
    } else {
        0
    };
    Stat {
        mode: kind,
        size: Some(metadata.len()),
        attributes,
        tag,
        identity: None,
    }
}

impl Folder for System {
    fn lstat(&self, path: &str) -> Result<Stat, Access> {
        let path = Path::new(path);
        std::fs::symlink_metadata(path)
            .map(|metadata| system_stat(&metadata, path))
            .map_err(|error| access(&error))
    }
    fn stat(&self, path: &str) -> Result<Stat, Access> {
        car_platform::files::file_identity(Path::new(path))
            .map(|(dev, ino)| Stat {
                identity: Some((u64::from(dev), u128::from(ino))),
                ..Stat::default()
            })
            .ok_or(Access::Os)
    }
    // A symbolic link is S_IFLNK already (`lstat`), and the two reparse tags were links before the seam too.
    fn islink(&self, path: &str) -> bool {
        car_platform::links::reparse_tag(Path::new(path)) == Some(car_platform::links::SYMLINK_TAG)
    }
    fn isjunction(&self, path: &str) -> bool {
        car_platform::links::reparse_tag(Path::new(path))
            == Some(car_platform::links::MOUNT_POINT_TAG)
    }
    fn realpath(&self, path: &str) -> Result<String, Access> {
        Ok(car_platform::paths::realpath(path))
    }
    fn scandir(&self, folder: &str, most: usize) -> Result<Vec<String>, Access> {
        let entries = std::fs::read_dir(folder).map_err(|error| access(&error))?;
        scan_names(
            entries
                .map(|entry| entry.map(|found| found.file_name().to_string_lossy().into_owned())),
            most,
        )
    }
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Access> {
        read_limited(Path::new(path), limit).map(|(_, raw)| raw)
    }
    fn read_checked(
        &self,
        path: &str,
        limit: u64,
        _before: &Stat,
    ) -> Result<Option<Vec<u8>>, Access> {
        let path = Path::new(path);
        let identity = car_platform::files::file_identity(path);
        let (_file, raw) = read_limited(path, limit)?;
        if identity.is_some() && car_platform::files::file_identity(path) != identity {
            return Ok(None);
        }
        Ok(Some(raw))
    }
    fn temporary(
        &self,
        folder: &str,
        prefix: &str,
        suffix: &str,
        bytes: &[u8],
        sync: bool,
    ) -> Result<Temporary, Access> {
        let Some((temporary, mut stream)) =
            crate::control::powertasks::list::temporary_in(Path::new(folder), prefix, suffix)
        else {
            return Err(if Path::new(folder).is_dir() {
                Access::Os
            } else {
                Access::NotFound
            });
        };
        let written = stream.write_all(bytes).and_then(|()| {
            if sync {
                stream.flush().and_then(|()| stream.sync_all())
            } else {
                Ok(())
            }
        });
        drop(stream);
        Ok((
            path_text(&temporary),
            written.map_err(|error| access(&error)),
        ))
    }
    fn publish_new(&self, from: &str, to: &str) -> Result<(), Access> {
        car_platform::files::rename(Path::new(from), Path::new(to)).map_err(|e| access(&e))
    }
    fn replace(&self, from: &str, to: &str) -> Result<(), Access> {
        car_platform::files::replace(Path::new(from), Path::new(to)).map_err(|error| access(&error))
    }
    fn unlink(&self, path: &str) -> Result<(), Access> {
        std::fs::remove_file(path).map_err(|error| access(&error))
    }
    fn makedirs(&self, path: &str) -> Result<(), Access> {
        std::fs::create_dir_all(path).map_err(|error| access(&error))
    }
    fn guarded(&self, paths: &Paths) -> Vec<String> {
        guarded_homes(paths)
    }
}

thread_local! {
    static INSTALLED: RefCell<Option<Arc<dyn Folder>>> = const { RefCell::new(None) };
}

/// The file calls of this thread: the ones a harness installed ([`with_folder`]), else the product's [`System`].
pub fn installed() -> Arc<dyn Folder> {
    static SYSTEM: OnceLock<Arc<dyn Folder>> = OnceLock::new();
    INSTALLED
        .with(|held| held.borrow().clone())
        .unwrap_or_else(|| SYSTEM.get_or_init(|| Arc::new(System)).clone())
}

/// `body` with `calls` as this thread's file calls (a harness's; the product installs none), the earlier put back.
pub fn with_folder<R>(calls: Arc<dyn Folder>, body: impl FnOnce() -> R) -> R {
    struct Back(Option<Arc<dyn Folder>>);
    impl Drop for Back {
        fn drop(&mut self) {
            let earlier = self.0.take();
            INSTALLED.with(|held| *held.borrow_mut() = earlier);
        }
    }
    let _back = Back(INSTALLED.with(|held| held.borrow_mut().replace(calls)));
    body()
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn said(text: &str) -> Value {
    Value::Str(Str::new(text))
}

/// A word a replaced function answered, as this module's own where it is one of them.
fn word_said(found: &Str) -> &'static str {
    let text = found.as_str().unwrap_or_default();
    [OK, UNSET]
        .iter()
        .chain(WAITING_WORDS.iter())
        .find(|each| **each == text)
        .copied()
        .unwrap_or_else(|| Box::leak(text.to_owned().into_boxed_str()))
}

// ---------------------------------------------------------------------------------------------- the folder
/// `_linked(path)`: a symbolic link, a junction or any other reparse point but a cloud drive's own placeholder - or what
/// a test's replacement of `_linked` answers.
pub fn linked(path: &Path) -> bool {
    let calls = installed();
    let text = path_text(path);
    if let Some(found) = calls.replaced("_linked", &[said(&text)]) {
        return found.is_ok_and(|found| car_machine::pyval::truthy(&found));
    }
    linked_in(&*calls, &text)
}

/// `_linked(path)` itself, whatever a test replaced it with (the forwarder of the function).
pub fn linked_own(path: &str) -> bool {
    linked_in(&*installed(), path)
}

fn linked_in(calls: &dyn Folder, path: &str) -> bool {
    let Ok(found) = calls.lstat(path) else {
        return false;
    };
    if found.is_link() || calls.islink(path) || calls.isjunction(path) {
        return true;
    }
    if found.attributes & REPARSE == 0 {
        return false;
    }
    (found.tag & CLOUD_MASK) != CLOUD && found.tag != ONEDRIVE
}

/// `os.path.abspath` of an absolute path: normalised.
fn abspath(text: &str) -> String {
    car_platform::paths::normpath(text)
}

/// The parts of a normalised, case-folded path: (drive, rooted, components).
fn parts_of(text: &str) -> (String, bool, Vec<String>) {
    let (drive, rest) = car_machine::winpath::splitdrive(text);
    let rooted = rest.starts_with('\\') || rest.starts_with('/');
    let parts = rest
        .split(['\\', '/'])
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_owned)
        .collect();
    (drive.to_owned(), rooted, parts)
}

/// `_within(path, root)`: `commonpath((normcase(path), normcase(root))) == normcase(root)`; another drive is not.
pub fn within(path: &str, root: &str) -> bool {
    let (path, root) = (
        car_platform::paths::normcase(path),
        car_platform::paths::normcase(root),
    );
    let (drive, rooted, parts) = parts_of(&path);
    let (root_drive, root_rooted, root_parts) = parts_of(&root);
    if drive != root_drive || rooted != root_rooted {
        return false;
    }
    let common: Vec<&String> = parts
        .iter()
        .zip(&root_parts)
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a)
        .collect();
    let joined: Vec<&str> = common.iter().map(|part| part.as_str()).collect();
    let made = format!(
        "{drive}{}{}",
        if rooted { "\\" } else { "" },
        joined.join("\\")
    );
    made == root
}

/// `_share(drive)`: two separators, then a server and a share, each named.
fn share(drive: &str) -> bool {
    let chars: Vec<char> = drive.chars().collect();
    if chars.len() < 5 || !"\\/".contains(chars[0]) || !"\\/".contains(chars[1]) {
        return false;
    }
    let named: String = chars[2..].iter().collect::<String>().replace('/', "\\");
    let parts: Vec<&str> = named.split('\\').collect();
    parts.len() == 2
        && parts
            .iter()
            .all(|part| !part.trim_matches([' ', '.']).is_empty())
}

/// `_guarded(paths)`: the folders it may never be inside: this product's home and the Codex homes it knows of.
pub type Guarded = Box<dyn Fn(&Paths) -> Vec<String> + Send + Sync>;

/// The product's guarded folders: the home, `inuse.home(paths)` and `config.codex_home()`.
pub fn guarded_homes(paths: &Paths) -> Vec<String> {
    let mut homes = vec![paths.home.clone()];
    if let Ok(home) = crate::codex::home::codex_home(paths) {
        homes.push(home);
    }
    let env = |name: &str| std::env::var(name).ok();
    let os = car_config::Os::here(false, Arc::new(crate::codex::home::PlatformLinks));
    if let Ok(home) = car_config::codex::codex_home(&env, &os) {
        homes.push(home);
    }
    homes
}

/// `_a_home_holds(path, guarded)`: whether `path` or a folder above it is one of the homes, by what the file system
/// says each is.
fn a_home_holds(calls: &dyn Folder, path: &str, guarded: &[String]) -> bool {
    let identity = |path: &str| calls.stat(path).ok().and_then(|found| found.identity);
    let homes: Vec<Identity> = guarded
        .iter()
        .filter_map(|home| identity(home))
        .filter(|(_, inode)| *inode != 0)
        .collect();
    let mut path = abspath(path);
    while !homes.is_empty() {
        if let Some(found) = identity(&path)
            && found.1 != 0
            && homes.contains(&found)
        {
            return true;
        }
        let above = dirname(&path);
        if above == path {
            return false;
        }
        path = above;
    }
    false
}

/// `os.path.dirname(path)` (ntpath): the head of `split`, its trailing separators taken off unless it is all of them.
fn dirname(path: &str) -> String {
    let (drive, rest) = car_machine::winpath::splitdrive(path);
    let cut = rest.rfind(['\\', '/']).map_or(0, |at| at + 1);
    let head = &rest[..cut];
    let stripped = head.trim_end_matches(['\\', '/']);
    format!(
        "{drive}{}",
        if stripped.is_empty() { head } else { stripped }
    )
}

/// `folder_problem(folder, paths)`: the word for what is wrong with `folder`, or None - or what a test's replacement of
/// `folder_problem` answers (a raise as the pass takes it: MISSING for FileNotFoundError, else HELD).
pub fn folder_problem(folder: &Value, guarded: &[String]) -> Option<&'static str> {
    let calls = installed();
    if let Some(found) = calls.replaced("folder_problem", std::slice::from_ref(folder)) {
        return match &found {
            Ok(Value::Str(found)) => Some(word_said(found)),
            Ok(_) => None,
            Err(Access::NotFound) => Some(MISSING),
            Err(_) => Some(HELD),
        };
    }
    folder_problem_in(&*calls, folder, guarded)
}

/// `folder_problem(folder, paths)` itself, whatever a test replaced it with (the forwarder of the function).
pub fn folder_problem_own(folder: &Value, guarded: &[String]) -> Option<&'static str> {
    folder_problem_in(&*installed(), folder, guarded)
}

fn folder_problem_in(
    calls: &dyn Folder,
    folder: &Value,
    guarded: &[String],
) -> Option<&'static str> {
    let Value::Str(text) = folder else {
        return Some(INVALID);
    };
    let Some(folder) = text.as_str() else {
        return Some(INVALID);
    };
    if folder.is_empty()
        || folder.chars().count() > FOLDER_MOST
        || folder
            .chars()
            .any(|c| (c as u32) < 32 || "<>\"|?*".contains(c))
    {
        return Some(INVALID);
    }
    let (drive, rest) = car_machine::winpath::splitdrive(folder);
    let is_share = share(drive);
    if is_share {
        if !rest.is_empty() && !rest.starts_with(['\\', '/']) {
            return Some(INVALID);
        }
    } else if drive.chars().count() != 2 || !drive.ends_with(':') || !rest.starts_with(['\\', '/'])
    {
        return Some(INVALID);
    }
    for home in guarded {
        if within(&abspath(folder), &abspath(home)) {
            return Some(INSIDE);
        }
    }
    if linked(Path::new(folder)) {
        return Some(LINK);
    }
    // `except OSError: return MISSING` around the looks below
    let Ok(found) = calls.lstat(folder) else {
        return Some(MISSING);
    };
    if !found.is_dir() {
        return Some(INVALID);
    }
    let Ok(real) = calls.realpath(folder) else {
        return Some(MISSING);
    };
    for home in guarded {
        let Ok(home) = calls.realpath(home) else {
            return Some(MISSING);
        };
        if within(&real, &home) {
            return Some(INSIDE);
        }
    }
    if (is_share || real.starts_with("\\\\") || real.starts_with("//"))
        && a_home_holds(calls, &real, guarded)
    {
        return Some(INSIDE);
    }
    None
}

// ---------------------------------------------------------------------------------------------- the files
/// The names a listing gives, as `for count, entry in enumerate(os.scandir(folder))` meets them, at most `most`: the
/// last only counted (read_peers stops there), never looked at. An entry that cannot be read is the listing's OSError
/// wherever it comes - the 1,025th too - since Python's iteration raises it before the count is tested (seat P8).
fn scan_names(
    entries: impl Iterator<Item = std::io::Result<String>>,
    most: usize,
) -> Result<Vec<String>, Access> {
    let mut names = Vec::new();
    for (count, entry) in entries.enumerate() {
        let Ok(name) = entry else {
            return Err(Access::Os);
        };
        if count + 1 >= most {
            names.push(String::new());
            break;
        }
        names.push(name);
    }
    Ok(names)
}

/// Why a read or write of the folder went no further: the file vanished, or any other OSError (held).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    NotFound,
    Os,
    /// A raise that is not an OSError (a time too large to be a float in `ours`).
    Other,
}

fn access(error: &std::io::Error) -> Access {
    if error.kind() == std::io::ErrorKind::NotFound {
        Access::NotFound
    } else {
        Access::Os
    }
}

/// `json.loads(raw.decode("utf-8"))` with `parse_constant` refusing NaN and the infinities.
fn loads_strict(raw: &[u8], refuse_constants: bool) -> Option<Value> {
    let text = std::str::from_utf8(raw).ok()?;
    let value = car_machine::compat::loads(text).ok()?;
    if refuse_constants && has_constant(text) {
        return None;
    }
    Some(value)
}

/// Whether a JSON text that parsed holds `NaN`, `Infinity` or `-Infinity` outside its strings: the only bare `N` or `I`
/// a parsed text can have.
fn has_constant(text: &str) -> bool {
    let mut inside = false;
    let mut escaped = false;
    for c in text.chars() {
        if inside {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                inside = false;
            }
        } else if c == '"' {
            inside = true;
        } else if c == 'N' || c == 'I' {
            return true;
        }
    }
    false
}

fn read_limited(path: &Path, limit: u64) -> Result<(std::fs::File, Vec<u8>), Access> {
    let mut file = std::fs::File::open(path).map_err(|error| access(&error))?;
    let mut raw = Vec::new();
    (&mut file)
        .take(limit + 1)
        .read_to_end(&mut raw)
        .map_err(|error| access(&error))?;
    Ok((file, raw))
}

/// The text written in text mode (CRLF line ends).
fn fleet_text(value: &Value) -> Result<String, &'static str> {
    let cleaned = clean(value, None)?;
    let text = car_machine::json::to_string(&cleaned, &Options::new().indent(2))
        .map_err(|_| "ValueError")?;
    Ok(format!("{text}\n").replace('\n', "\r\n"))
}

/// What `write` came to: OK, NOT_OURS, or a raise (an access error, or `clean`'s refusal).
#[derive(Debug, PartialEq, Eq)]
pub enum Wrote {
    Word(&'static str),
    Access(Access),
    Refused(&'static str),
}

/// `write(folder, alias, value, wrote_before)`: replace `<folder>/<alias>.json` with `value`, whole - or what a test's
/// replacement of `write` answers.
pub fn write(folder: &str, alias: &str, value: &Value, wrote_before: &Value) -> Wrote {
    let calls = installed();
    // A test's replacement is asked with what the last pass wrote, as the reference asks it.
    let kept = match wrote_before {
        Value::Array(kept) => kept.first().cloned().unwrap_or(Value::Null),
        kept => kept.clone(),
    };
    let args = [said(folder), said(alias), value.clone(), kept];
    if let Some(found) = calls.replaced("write", &args) {
        return match &found {
            Ok(Value::Str(found)) => Wrote::Word(word_said(found)),
            Ok(_) => Wrote::Access(Access::Other),
            Err(found) => Wrote::Access(*found),
        };
    }
    write_in(&*calls, folder, alias, value, wrote_before)
}

/// `write(...)` itself, whatever a test replaced it with (the forwarder of the function).
pub fn write_own(folder: &str, alias: &str, value: &Value, wrote_before: &Value) -> Wrote {
    write_in(&*installed(), folder, alias, value, wrote_before)
}

fn write_in(
    calls: &dyn Folder,
    folder: &str,
    alias: &str,
    value: &Value,
    wrote_before: &Value,
) -> Wrote {
    let target = PathBuf::from(car_machine::winpath::join(folder, &format!("{alias}.json")));
    let target_text = path_text(&target);
    let text = match fleet_text(value) {
        Ok(text) => text,
        Err(class) => return Wrote::Refused(class),
    };
    let new = match calls.lstat(&target_text) {
        Err(Access::NotFound) => true,
        Err(found) => return Wrote::Access(found),
        Ok(_) => false,
    };
    let (temporary, written) =
        match calls.temporary(folder, "fleet-", ".tmp", text.as_bytes(), true) {
            Ok(made) => made,
            Err(found) => return Wrote::Access(found),
        };
    if let Err(found) = written {
        let _ = calls.unlink(&temporary);
        return Wrote::Access(found);
    }
    if linked(&target) || (!new && ours(&target, alias, wrote_before) != Ok(true)) {
        let _ = calls.unlink(&temporary);
        return Wrote::Word(NOT_OURS);
    }
    let put = if new {
        calls.publish_new(&temporary, &target_text)
    } else {
        calls.replace(&temporary, &target_text)
    };
    if let Err(found) = put {
        let _ = calls.unlink(&temporary);
        return Wrote::Access(found);
    }
    Wrote::Word(OK)
}

/// `_read_one(path, stem)`: the file as `clean` keeps it, or None where it is to be ignored - or what a test's
/// replacement of `_read_one` answers.
fn read_one(path: &Path, stem: &str) -> Result<Option<Value>, Access> {
    let calls = installed();
    if let Some(found) = calls.replaced("_read_one", &[said(&path_text(path)), said(stem)]) {
        return found.map(|found| (!matches!(found, Value::Null)).then_some(found));
    }
    read_one_in(&*calls, path, stem)
}

/// `_read_one(path, stem)` itself, whatever a test replaced it with (the forwarder of the function).
pub fn read_one_own(path: &str, stem: &str) -> Result<Option<Value>, Access> {
    read_one_in(&*installed(), Path::new(path), stem)
}

fn read_one_in(calls: &dyn Folder, path: &Path, stem: &str) -> Result<Option<Value>, Access> {
    if linked(path) {
        return Ok(None);
    }
    let text = path_text(path);
    let before = calls.lstat(&text)?;
    let Some(size) = before.size else {
        return Err(Access::Other);
    };
    if !before.is_reg() || size > LIMIT {
        return Ok(None);
    }
    // `os.path.samestat(before, os.fstat(stream))`: swapped for a link since it was looked at.
    let Some(raw) = calls.read_checked(&text, LIMIT, &before)? else {
        return Ok(None);
    };
    if raw.len() as u64 > LIMIT {
        return Ok(None);
    }
    let Some(value) = loads_strict(&raw, true) else {
        return Ok(None);
    };
    Ok(clean(&value, Some(stem)).ok())
}

/// `read_peers(folder, own, step)`: (each other PC's file, how many were ignored, how many are held now), `own`
/// skipped, in the aliases' order. `step` is called before each access.
pub fn read_peers(
    folder: &str,
    own: &Value,
    step: &mut dyn FnMut(),
) -> Result<(Vec<Value>, usize, usize), Access> {
    let calls = installed();
    if let Some(found) = calls.replaced("read_peers", &[said(folder), own.clone()]) {
        let found = found?;
        let Value::Array(parts) = &found else {
            return Err(Access::Other);
        };
        let [kept, ignored, held] = parts.as_slice() else {
            return Err(Access::Other);
        };
        let count = |value: &Value| match value {
            Value::Int(number) => number.as_i64().unwrap_or(0).max(0) as usize,
            _ => 0,
        };
        let kept = match kept {
            Value::Array(items) => items.clone(),
            _ => Vec::new(),
        };
        return Ok((kept, count(ignored), count(held)));
    }
    read_peers_in(&*calls, folder, own, step)
}

/// `read_peers(...)` itself, whatever a test replaced it with (the forwarder of the function).
pub fn read_peers_own(
    folder: &str,
    own: &Value,
    step: &mut dyn FnMut(),
) -> Result<(Vec<Value>, usize, usize), Access> {
    read_peers_in(&*installed(), folder, own, step)
}

fn read_peers_in(
    calls: &dyn Folder,
    folder: &str,
    own: &Value,
    step: &mut dyn FnMut(),
) -> Result<(Vec<Value>, usize, usize), Access> {
    let mut names: Vec<String> = Vec::new();
    let (mut ignored, mut held) = (0usize, 0usize);
    step();
    for (count, name) in calls
        .scandir(folder, SCAN_MOST + 1)?
        .into_iter()
        .enumerate()
    {
        if count >= SCAN_MOST {
            ignored += 1;
            break;
        }
        if casefold(&name).ends_with(".json") {
            names.push(name);
        }
    }
    names.sort_by_key(|name| casefold(name));
    let own = match own {
        Value::Str(text) => Some(casefold(text.as_str().unwrap_or_default())),
        _ => None,
    };
    let mut kept = Vec::new();
    let mut looked = 0usize;
    for name in names {
        let stem: String = {
            let chars: Vec<char> = name.chars().collect();
            chars[..chars.len() - 5].iter().collect()
        };
        if Some(casefold(&stem)) == own {
            continue;
        }
        if looked >= MOST {
            ignored += 1;
            continue;
        }
        looked += 1;
        step();
        match read_one(
            &PathBuf::from(car_machine::winpath::join(folder, &name)),
            &stem,
        ) {
            Err(Access::NotFound) => continue,
            // what is no OSError (a test's replacement raising one) goes out of read_peers, as it raises there
            Err(Access::Other) => return Err(Access::Other),
            Err(Access::Os) => held += 1,
            Ok(None) => ignored += 1,
            Ok(Some(found)) => kept.push(found),
        }
    }
    Ok((kept, ignored, held))
}

/// `seen_path(paths)`.
pub fn seen_path(paths: &Paths) -> PathBuf {
    Path::new(&paths.advanced_dir).join(SEEN_NAME)
}

/// `write_seen(paths, now, kept, ignored, held)`: what a pass read, kept whole. A raise (an OSError making the folder
/// or the temporary file, `clean`'s refusal) is the caller's.
pub fn write_seen(
    paths: &Paths,
    now: f64,
    kept: &[Value],
    ignored: usize,
    held: usize,
) -> Result<(), &'static str> {
    let mut value = Map::new();
    value.insert("format".into(), word(SEEN_FORMAT));
    value.insert("read_at".into(), Value::Float(now));
    value.insert("ignored".into(), Value::Int((ignored as i64).into()));
    value.insert("held".into(), Value::Int((held as i64).into()));
    let mut peers = Vec::new();
    for each in kept.iter().take(MOST) {
        peers.push(clean(each, None)?);
    }
    value.insert("peers".into(), Value::Array(peers));
    let target = seen_path(paths);
    let folder = path_text(&target.parent().map(Path::to_path_buf).unwrap_or_default());
    let calls = installed();
    calls.makedirs(&folder).map_err(|_| "OSError")?;
    if linked(&target) {
        return Ok(());
    }
    let text = car_machine::json::to_string(&Value::Object(value), &Options::new())
        .map_err(|_| "ValueError")?;
    let (temporary, written) = calls
        .temporary(
            &folder,
            car_config::names::FLEET_SEEN_PREFIX,
            ".tmp",
            text.as_bytes(),
            false,
        )
        .map_err(|_| "OSError")?;
    if written.is_err() || calls.replace(&temporary, &path_text(&target)).is_err() {
        let _ = calls.unlink(&temporary);
    }
    Ok(())
}

/// `read_seen(paths)`: what the last pass kept, each peer checked again - or None.
pub fn read_seen(paths: &Paths) -> Option<Value> {
    let target = seen_path(paths);
    let calls = installed();
    if linked(&target) || calls.lstat(&path_text(&target)).ok()?.size? > SEEN_LIMIT {
        return None;
    }
    let raw = calls.read(&path_text(&target), SEEN_LIMIT).ok()?;
    let value = loads_strict(&raw, false)?;
    let Value::Object(map) = &value else {
        return None;
    };
    let order: Vec<&str> = map
        .keys()
        .map(|key| key.as_str().unwrap_or_default())
        .collect();
    if order != SEEN_KEYS || *field(&value, "format") != word(SEEN_FORMAT) {
        return None;
    }
    let count = |name: &str| match field(&value, name) {
        Value::Int(number) => number
            .as_i64()
            .filter(|n| (0..=SCAN_MOST as i64).contains(n)),
        _ => None,
    };
    let (ignored, held) = (count("ignored")?, count("held")?);
    if !bounded_time(field(&value, "read_at")).ok()? {
        return None;
    }
    let Value::Array(peers) = field(&value, "peers") else {
        return None;
    };
    let mut checked = Vec::new();
    for each in peers.iter().take(MOST) {
        let stem = match each {
            Value::Object(_) => match field(each, "alias") {
                Value::Str(text) => Some(text.as_str().unwrap_or_default().to_owned()),
                // `clean(each, alias)` with an alias that is not a text: casefold raises (AttributeError).
                Value::Null => None,
                _ => return None,
            },
            _ => None,
        };
        checked.push(clean(each, stem.as_deref()).ok()?);
    }
    let mut found = Map::new();
    found.insert("read_at".into(), field(&value, "read_at").clone());
    found.insert("ignored".into(), Value::Int(ignored.into()));
    found.insert("held".into(), Value::Int(held.into()));
    found.insert("peers".into(), Value::Array(checked));
    Some(Value::Object(found))
}

/// `forget_seen(paths)`.
pub fn forget_seen(paths: &Paths) {
    let target = seen_path(paths);
    if !linked(&target) {
        let _ = installed().unlink(&path_text(&target));
    }
}

// ---------------------------------------------------------------------------------------------- the code
/// `status(now)`: statusfile's document as the watcher's status file would say it now (`_status_now`).
pub type Status = Box<dyn Fn(f64) -> Result<Value, Raised> + Send + Sync>;
/// How a pass is run: `spawn(run)`, the pass's thread (its `is_alive` read through the handle answered).
pub type Spawn = Box<dyn Fn(Box<dyn FnOnce() + Send>) -> Result<Worker, Raised> + Send + Sync>;
/// The clock an access is timed by (`time.monotonic`).
pub type Clock = Box<dyn Fn() -> f64 + Send + Sync>;

/// A pass's thread: whether it still runs.
pub struct Worker(pub Box<dyn Fn() -> bool + Send + Sync>);

/// The product's spawn: a daemon thread named `car-fleet`.
pub fn thread_spawn(run: Box<dyn FnOnce() + Send>) -> Result<Worker, Raised> {
    let handle = car_machine::stack::try_spawn_deep("car-fleet", run)
        .map_err(|_| Raised::new("RuntimeError"))?;
    let handle = Arc::new(handle);
    Ok(Worker(Box::new(move || !handle.is_finished())))
}

#[derive(Default)]
struct Pass {
    came_to: Option<(&'static str, usize)>,
    /// When a write that went through was made, late or not, until it is kept (`own::keep_written`).
    wrote: Option<i64>,
    /// When the watcher before this one began its last pass, until this one has written.
    left: Option<Value>,
    touched: Option<f64>,
    late: bool,
}

#[derive(Default)]
struct Memory {
    word: Option<&'static str>,
    ignored: usize,
    ignored_told: Option<f64>,
}

struct Inner {
    paths: Paths,
    bound: Mutex<Option<Bound>>,
    status: Status,
    spawn: Spawn,
    clock: Clock,
    guarded: Guarded,
    worker: Mutex<Option<Worker>>,
    pass: Mutex<Pass>,
    memory: Mutex<Memory>,
}

/// `FleetView(paths, status=..., spawn=..., clock=...)`: its P8 errand.
#[derive(Clone)]
pub struct FleetView {
    inner: Arc<Inner>,
}

impl FleetView {
    pub fn new(
        paths: Paths,
        status: Status,
        spawn: Spawn,
        clock: Clock,
        guarded: Guarded,
    ) -> FleetView {
        FleetView {
            inner: Arc::new(Inner {
                paths,
                bound: Mutex::new(None),
                status,
                spawn,
                clock,
                guarded,
                worker: Mutex::new(None),
                pass: Mutex::new(Pass::default()),
                memory: Mutex::new(Memory::default()),
            }),
        }
    }

    /// `bind(scoped)` with a harness's own state.
    pub fn bind_to(&self, bound: Bound) {
        *lock(&self.inner.bound) = Some(bound);
    }

    /// P8: what the last pass came to taken up; DEFER while a pass is held; an errand where one is due.
    pub fn ticked(&self) -> Spoke {
        let Some(bound) = lock(&self.inner.bound).clone() else {
            return Ok(Said::Defer);
        };
        let answer = (|| -> Result<Option<(f64, Value, Value)>, Raised> {
            self.take_up(&bound)?;
            let alive = lock(&self.inner.worker)
                .as_ref()
                .is_some_and(|worker| (worker.0)());
            if alive {
                self.give_up_late(&bound)?;
                return Ok(None);
            }
            let now = bound.now()?;
            let last =
                bound.read(|scoped| scoped.stamped(&word(OptionKey::LastFleetWrite.as_str())))?;
            if let Some(last) = crate::control::meter::number(&last)
                && 0.0 <= now - last
                && now - last < EVERY
            {
                return Ok(None);
            }
            let words = bound.read(|scoped| scoped.wordings())?;
            let alias = words
                .get(WordingKey::FleetAlias.as_str())
                .cloned()
                .unwrap_or(Value::Null);
            let folder = words
                .get(WordingKey::FleetFolder.as_str())
                .cloned()
                .unwrap_or(Value::Null);
            if alias_valid(&alias) && car_machine::pyval::truthy(&folder) {
                Ok(Some((now, alias, folder)))
            } else {
                Ok(None)
            }
        })();
        match answer {
            Ok(Some((now, alias, folder))) => Ok(Said::Errand(Box::new(FleetErrand {
                code: self.clone(),
                now,
                alias,
                folder,
            }))),
            _ => Ok(Said::Defer),
        }
    }

    /// `_begin(now, alias, folder)`: the stamp first, then the pass on a thread of its own.
    pub fn begin(&self, now: f64, alias: Value, folder: Value) -> Result<(), Raised> {
        let bound = lock(&self.inner.bound)
            .clone()
            .ok_or_else(|| Raised::new("AttributeError"))?;
        let whole = super::anchor::whole(now).map_err(Raised::new)?;
        self.keep_written(&bound)?;
        let last =
            bound.read(|scoped| scoped.stamped(&word(OptionKey::LastFleetWrite.as_str())))?;
        bound.read(|scoped| {
            scoped.stamp(
                &word(OptionKey::LastFleetWrite.as_str()),
                &Value::Int(whole.max(1).into()),
            )
        })?;
        let wrote_before =
            bound.read(|scoped| scoped.stamped(&word(OptionKey::FleetWroteAt.as_str())))?;
        let wrote_before = {
            let mut pass = lock(&self.inner.pass);
            pass.late = false;
            pass.touched = Some((self.inner.clock)());
            let left = pass.left.get_or_insert(last).clone();
            Value::Array(vec![wrote_before, left])
        };
        let passing = self.clone();
        let worker = (self.inner.spawn)(Box::new(move || {
            passing.run_pass(now, &alias, &folder, &wrote_before)
        }));
        *lock(&self.inner.worker) = worker.ok();
        Ok(())
    }

    fn step(&self) {
        lock(&self.inner.pass).touched = Some((self.inner.clock)());
    }

    /// `_pass(now, alias, folder, wrote_before)`: one pass, off the watcher's tick; never raises.
    pub fn run_pass(&self, now: f64, alias: &Value, folder: &Value, wrote_before: &Value) {
        let (mut word_found, mut ignored) = (HELD, 0usize);
        let outcome = (|| -> Result<(), Access> {
            self.step();
            word_found =
                folder_problem(folder, &(self.inner.guarded)(&self.inner.paths)).unwrap_or(OK);
            if word_found == OK {
                let folder = car_adv_text(folder);
                let alias_text = car_adv_text(alias);
                let status = (self.inner.status)(now).map_err(|_| Access::Other)?;
                let value = document(&status, alias).map_err(|_| Access::Other)?;
                self.step();
                match write(&folder, &alias_text, &value, wrote_before) {
                    Wrote::Word(found) => word_found = found,
                    Wrote::Access(found) => return Err(found),
                    Wrote::Refused(_) => return Err(Access::Other),
                }
                if word_found == OK {
                    let at = crate::control::meter::number(field(&value, "written_at"));
                    lock(&self.inner.pass).wrote = Some((at.unwrap_or(1.0).trunc() as i64).max(1));
                }
                let mut step = || self.step();
                let (kept, found_ignored, held) = read_peers(&folder, alias, &mut step)?;
                ignored = found_ignored;
                if !lock(&self.inner.pass).late {
                    write_seen(&self.inner.paths, now, &kept, ignored, held)
                        .map_err(|_| Access::Other)?;
                }
                if held > 0 && word_found == OK {
                    word_found = HELD;
                }
            }
            Ok(())
        })();
        match outcome {
            Err(Access::NotFound) => word_found = MISSING,
            Err(_) => word_found = HELD,
            Ok(()) => {}
        }
        let mut pass = lock(&self.inner.pass);
        if !pass.late {
            pass.came_to = Some((word_found, ignored));
        }
    }

    /// `_give_up_late()` as a test calls it on the code (between two accesses of a pass, as the watcher's tick would):
    /// with the state this code is bound to; nothing where it is bound to none.
    pub fn give_up_late_now(&self) -> Result<(), Raised> {
        let Some(bound) = lock(&self.inner.bound).clone() else {
            return Ok(());
        };
        self.give_up_late(&bound)
    }

    /// `_give_up_late()`: a pass whose access has run longer than BOUND is given up, once.
    fn give_up_late(&self, bound: &Bound) -> Result<(), Raised> {
        {
            let mut pass = lock(&self.inner.pass);
            let Some(touched) = pass.touched else {
                return Ok(());
            };
            if pass.late || pass.came_to.is_some() || (self.inner.clock)() - touched <= BOUND {
                return Ok(());
            }
            pass.late = true;
            let ignored = lock(&self.inner.memory).ignored;
            pass.came_to = Some((LATE, ignored));
        }
        self.take_up(bound)
    }

    /// `_take_up()`: what the last pass came to, into the stamps and the journal.
    fn take_up(&self, bound: &Bound) -> Result<(), Raised> {
        self.keep_written(bound)?;
        let Some((found, ignored)) = lock(&self.inner.pass).came_to else {
            return Ok(());
        };
        if found == OK {
            bound.read(|scoped| scoped.unstamp(&word(OptionKey::FleetWaiting.as_str())))?;
        } else {
            let index = WAITING_WORDS
                .iter()
                .position(|each| *each == found)
                .unwrap_or(0) as i64
                + 1;
            bound.read(|scoped| {
                scoped.stamp(
                    &word(OptionKey::FleetWaiting.as_str()),
                    &Value::Int(index.into()),
                )
            })?;
        }
        // Both stamps are idempotent. A journal count is not: acknowledge
        // each separately so a later refusal cannot repeat a committed line.
        record_lines(
            &self.inner.memory,
            found,
            ignored,
            || bound.now(),
            |code| bound.read(|scoped| scoped.count(&word(code))).map(|_| ()),
        )?;
        lock(&self.inner.pass).came_to = None;
        Ok(())
    }
}

fn record_lines<E>(
    memory: &Mutex<Memory>,
    found: &'static str,
    ignored: usize,
    now: impl FnOnce() -> Result<f64, E>,
    mut count: impl FnMut(&'static str) -> Result<(), E>,
) -> Result<(), E> {
    if lock(memory).word != Some(found) {
        let code = if found == OK {
            WROTE
        } else if REFUSALS.contains(&found) || found == NOT_OURS {
            REFUSED
        } else {
            WAITING
        };
        count(code)?;
        lock(memory).word = Some(found);
    }
    if ignored > lock(memory).ignored {
        let now = now()?;
        let told = lock(memory).ignored_told;
        if told.is_none_or(|told| !(0.0 <= now - told && now - told < IGNORED_EVERY)) {
            count(IGNORED)?;
            lock(memory).ignored_told = Some(now);
        }
    }
    lock(memory).ignored = ignored;
    Ok(())
}

#[cfg(test)]
mod retry_tests;

struct FleetErrand {
    code: FleetView,
    now: f64,
    alias: Value,
    folder: Value,
}

impl Errand for FleetErrand {
    fn run(&self, _view: &dyn View, _guards: &mut Guards<'_>) -> Result<Value, HookFailed> {
        self.code
            .begin(self.now, self.alias.clone(), self.folder.clone())
            .map(|()| Value::Null)
            .map_err(crate::capabilities::errand_failed)
    }
}

impl Code for FleetView {
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.bind_to(Bound::of(binding));
        Some(Ok(()))
    }

    fn tick(&mut self, _view: &dyn View) -> Spoke {
        self.ticked()
    }
}

/// `_status_now(paths, now)` until the entry points hand it (S6.1/S7.3d: core's store, settings and version through
/// `statusfile.content`): no status, so every pass is HELD.
pub fn no_status(_now: f64) -> Result<Value, Raised> {
    Err(Raised::new("NotImplementedError"))
}

/// `make(paths)`.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    Some(Box::new(FleetView::new(
        paths.clone(),
        Box::new(no_status),
        Box::new(thread_spawn),
        Box::new(super::analytics::monotonic),
        Box::new(guarded_homes),
    )))
}

#[cfg(test)]
mod scan_tests;
