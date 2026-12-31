//! `oncewords.py`: words for this time (v0.6.16-beta.3) - a person's own words added, once, to one waiting
//! interruption's next continuation.
//!
//! Kept in `config/once-words.json`, one small file beside the state: `{"<64-hex interruption id>": {"text": "...",
//! "written_at": 1760000000.0}, ...}`. The text is a Custom message in every way (A27): at most 2000 characters,
//! checked again every time it is read - an entry that fails is treated as not set, and a file that cannot be
//! believed is read as holding nothing. Each write takes one named lock (the one the file's path names), rereads,
//! decides and replaces the file whole. Nothing here sends anything.

use std::io::Write;
use std::path::{Path, PathBuf};

use car_machine::compat::loads;
use car_machine::domain::ids;
use car_machine::json::{Map, Options, Str, Value, to_string};
use car_policy::classify::continuation::validate_custom;

use crate::host::Host;
use crate::seen::temporary;

mod drafts;
pub use drafts::Kept;
use drafts::{Mark, Marks, marked_entries};

pub const FILE_NAME: &str = car_config::names::ONCE;
/// At most this many interruptions hold words at once.
pub const MAX_ENTRIES: usize = 50;
pub const FILE_LIMIT: u64 = 512 * 1024;
pub const LOCK_SECONDS: f64 = 5.0;
const REPLACE_TRIES: usize = 20;
const REPLACE_PAUSE_MS: u64 = 25;

pub const READ_OK: &str = "ok";
pub const READ_MISSING: &str = "missing";
pub const READ_INVALID: &str = "invalid";
pub const READ_UNREADABLE: &str = "unreadable";

/// Every entry that may be believed (interruption id -> (text, written_at)), in the file's order.
pub type Held = Vec<(String, (Str, f64))>;

/// `OnceWordsError(message, code)`.
#[derive(Clone, Debug, PartialEq)]
pub struct OnceWordsError {
    pub message: String,
    pub code: String,
}

/// What `put` raises: its own refusal, what the caller's guard raised, or what reading the file raised (the class:
/// `OverflowError` for a time too large for a float, which `entries` raises and the reference lets through).
#[derive(Clone, Debug, PartialEq)]
pub enum Put<E> {
    Words(OnceWordsError),
    Guard(E),
    Raised(&'static str),
}

/// `entries(document)`: the entries of a document that may be believed, each checked again (A27). `Err` is the
/// Python exception class a number too large for a float raises.
pub fn entries(document: &Value) -> Result<Held, &'static str> {
    marked_entries(document, &mut Marks::new())
}

/// `read_file(path)`: (why, entries).
pub fn read_file(host: &dyn Host, path: &Path) -> Result<(&'static str, Held), &'static str> {
    read_marked(host, path, &mut Marks::new())
}

fn read_marked(
    host: &dyn Host,
    path: &Path,
    marks: &mut Marks,
) -> Result<(&'static str, Held), &'static str> {
    if car_config::paths::is_link(&path.to_string_lossy()) {
        return Ok((READ_INVALID, Vec::new()));
    }
    let info = match std::fs::metadata(path) {
        Ok(info) => info,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((READ_MISSING, Vec::new()));
        }
        Err(_) => return Ok((READ_UNREADABLE, Vec::new())),
    };
    if info.len() > FILE_LIMIT {
        return Ok((READ_INVALID, Vec::new()));
    }
    let bytes = match host.read_file(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((READ_MISSING, Vec::new()));
        }
        Err(_) => return Ok((READ_UNREADABLE, Vec::new())),
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok((READ_INVALID, Vec::new()));
    };
    // `read_text` translates a carriage return to a line feed: the same JSON, or the same refusal.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    match loads(&text) {
        Ok(document @ Value::Object(_)) => Ok((READ_OK, marked_entries(&document, marks)?)),
        Ok(_) | Err(_) => Ok((READ_INVALID, Vec::new())),
    }
}

fn written_bytes(held: &Held, marks: &Marks) -> Option<String> {
    let mut map = Map::new();
    for (key, (text, written)) in held {
        let mut entry = Map::new();
        let field = match marks.get(key) {
            Some(Mark::Kept) => "kept",
            Some(Mark::Home(folder)) => {
                entry.insert("folder".into(), Value::from(folder.as_str()));
                "text"
            }
            None => "text",
        };
        entry.insert(Str::from(field), Value::Str(text.clone()));
        entry.insert(Str::from("written_at"), Value::Float(*written));
        map.insert(Str::from(key.as_str()), Value::Object(entry));
    }
    to_string(&Value::Object(map), &Options::wire().sort_keys(true)).ok()
}

fn replace(host: &dyn Host, temporary: &Path, path: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..REPLACE_TRIES {
        match host.replace(temporary, path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                last = Some(error);
                if attempt + 1 < REPLACE_TRIES {
                    std::thread::sleep(std::time::Duration::from_millis(REPLACE_PAUSE_MS));
                }
            }
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("replace")))
}

/// `_write(path, held)`: `held` to `path` whole, or the file removed when it holds nothing: false where Windows
/// refused, with nothing left behind.
fn write(host: &dyn Host, path: &Path, held: &Held, marks: &Marks) -> bool {
    if held.is_empty() {
        let present = path.exists() || car_config::paths::is_link(&path.to_string_lossy());
        if !present {
            return true;
        }
        return match std::fs::remove_file(path) {
            Ok(()) => true,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        };
    }
    let folder = path.parent().unwrap_or(Path::new("."));
    let Ok((temp, mut file)) = temporary(host, folder, car_config::names::ONCE_PREFIX, ".tmp")
    else {
        return false;
    };
    let ok = written_bytes(held, marks)
        .map(|text| {
            file.write_all(text.as_bytes())
                .and_then(|_| file.flush())
                .and_then(|_| file.sync_all())
                .is_ok()
        })
        .unwrap_or(false);
    drop(file);
    if ok && replace(host, &temp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&temp);
    false
}

/// The words for this time of one state folder: read by anyone, written under the file's one lock.
pub struct OnceWords<'a> {
    pub path: PathBuf,
    folder: String,
    kept: Option<&'a Kept>,
    host: &'a dyn Host,
}

impl<'a> OnceWords<'a> {
    pub fn of(file: &str, host: &'a dyn Host) -> OnceWords<'a> {
        OnceWords {
            path: PathBuf::from(file),
            folder: String::new(),
            kept: None,
            host,
        }
    }

    /// `held()`: every entry that may be believed now.
    pub fn held(&self) -> Result<Held, &'static str> {
        Ok(read_file(self.host, &self.path)?.1)
    }

    /// `words(key)`: this interruption's words, checked again as they are read, or None.
    pub fn words(&self, key: &str) -> Result<Option<Str>, &'static str> {
        Ok(self
            .held()?
            .into_iter()
            .find(|(each, _)| each == key)
            .map(|(_, (text, _))| text))
    }

    /// `count()`.
    pub fn count(&self) -> Result<usize, &'static str> {
        Ok(self.held()?.len())
    }

    /// `_change(change)`: take the lock, reread, `change` the entries (which returns the answer), and write them
    /// back if they moved. `(answer, written)`: written is false where the lock or Windows refused.
    /// `Err` is the class reading the file raised under the lock (as `_change` lets it through).
    fn change<T>(
        &self,
        change: impl FnOnce(&mut Held) -> T,
    ) -> Result<(Option<T>, bool), &'static str> {
        self.marked(|held, _| change(held))
    }

    fn marked<T>(
        &self,
        change: impl FnOnce(&mut Held, &mut Marks) -> T,
    ) -> Result<(Option<T>, bool), &'static str> {
        match self.change_or(|held, marks| Ok::<T, ()>(change(held, marks))) {
            Ok(done) => Ok(done),
            Err(Put::Raised(class)) => Err(class),
            Err(_) => Ok((None, false)),
        }
    }

    /// `_change(change)` where `change` may raise: what it raises leaves the file exactly as it was, and is raised
    /// on, after the lock is let go.
    fn change_or<T, E>(
        &self,
        change: impl FnOnce(&mut Held, &mut Marks) -> Result<T, E>,
    ) -> Result<(Option<T>, bool), Put<E>> {
        if !self.path.parent().is_some_and(Path::is_dir) {
            return Ok((None, false));
        }
        let Ok(lock) = self.host.lock(&self.path.to_string_lossy(), LOCK_SECONDS) else {
            return Ok((None, false));
        };
        let outcome = (|| {
            let mut marks = Marks::new();
            let (why, mut held) =
                read_marked(self.host, &self.path, &mut marks).map_err(Put::Raised)?;
            if why == READ_UNREADABLE {
                return Ok((None, false));
            }
            let before = held.clone();
            let old_marks = marks.clone();
            let answer = change(&mut held, &mut marks).map_err(Put::Guard)?;
            if held == before && old_marks == marks && why != READ_INVALID {
                return Ok((Some(answer), true));
            }
            let written = write(self.host, &self.path, &held, &marks);
            Ok((Some(answer), written))
        })();
        drop(lock);
        outcome
    }

    /// `put(key, text, now=None, guard=None)`: words for interruption `key`, replacing any it had (in its place, as
    /// a dict's key keeps its place). What `guard` raises, under the lock, leaves the file as it was and is raised on
    /// as [`Put::Guard`].
    pub fn put<E>(
        &self,
        key: &str,
        text: &Value,
        now: Option<f64>,
        guard: impl FnOnce() -> Result<(), E>,
    ) -> Result<bool, Put<E>> {
        if ids::read_interruption_id(key).as_deref() != Some(key) {
            return Err(Put::Words(OnceWordsError {
                message: "invalid interruption id".into(),
                code: "invalid_id".into(),
            }));
        }
        let text = validate_custom(text).map_err(|refused| {
            Put::Words(OnceWordsError {
                message: refused.message,
                code: "request_failed".into(),
            })
        })?;
        let moment = now.unwrap_or_else(|| self.host.now());
        let (answer, written) = self.change_or(|held, marks| {
            guard()?;
            self.bind(marks, key);
            let entry = (Str::from(text.as_str()), moment);
            if let Some(at) = held.iter().position(|(each, _)| each == key) {
                held[at].1 = entry;
                return Ok("set");
            }
            if held.len() >= MAX_ENTRIES {
                return Ok("too_many");
            }
            held.push((key.to_owned(), entry));
            Ok("set")
        })?;
        let fail = |message: String, code: &str| {
            Err(Put::Words(OnceWordsError {
                message,
                code: code.into(),
            }))
        };
        if answer == Some("too_many") {
            return fail(
                format!("at most {MAX_ENTRIES} waiting recoveries can have words for this time"),
                "too_many_messages",
            );
        }
        if !written {
            return fail("the state is busy".into(), "state_busy");
        }
        Ok(true)
    }

    /// Where a send may already have taken the words, refuse to confirm a
    /// deletion that its restore could undo. Check under the same lock; either way
    /// a launch that fails puts nothing back.
    pub fn clear<E>(
        &self,
        key: &str,
        absent: impl FnOnce() -> Result<(), E>,
    ) -> Result<bool, Put<E>> {
        let mut free = false;
        let (_, written) = self.change_or(|held, _| {
            free = self.forget(key);
            if !free {
                return Ok(());
            }
            if !held.iter().any(|(each, _)| each == key) {
                absent()?;
            }
            held.retain(|(each, _)| each != key);
            Ok(())
        })?;
        Ok(free && written)
    }

    /// `remove(key)`: true when it holds none afterwards; `Err`, what reading the file raised.
    pub fn remove(&self, key: &str) -> Result<bool, &'static str> {
        let (cleared, written) = self.change(|held| {
            // A clear between consumption and a failed launch revokes restoration too.
            if !self.forget(key) {
                return false;
            }
            held.retain(|(each, _)| each != key);
            true
        })?;
        Ok(cleared == Some(true) && written)
    }

    // This stays empty unless a proven non-launch could not put its words back.
    // Clearing the ticket revokes restoration, including after a watcher restart.
    fn ticket(&self, key: &str) -> Option<PathBuf> {
        (ids::read_interruption_id(key).as_deref() == Some(key))
            .then(|| self.path.with_file_name(format!("once-words-{key}.spent")))
    }

    /// Never create a ticket here. A concurrent Clear that removed it wins.
    fn defer(&self, ticket: &Path, key: &str, text: &str, now: f64) {
        use std::os::windows::fs::OpenOptionsExt;
        if car_config::paths::is_link(&ticket.to_string_lossy()) {
            return;
        }
        const OPEN_REPARSE_POINT: u32 = 0x00200000;
        let Ok(mut file) = std::fs::OpenOptions::new()
            .append(true)
            .custom_flags(OPEN_REPARSE_POINT)
            .open(ticket)
        else {
            return;
        };
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() == 0) {
            return;
        }
        let mut marks = Marks::new();
        self.bind(&mut marks, key);
        if let Some(body) = written_bytes(&vec![(key.to_owned(), (Str::from(text), now))], &marks) {
            let _ = file
                .write_all(body.as_bytes())
                .and_then(|_| file.sync_all());
        }
    }

    pub fn sweep_tickets(&self) {
        self.sweep(|_| None);
    }

    /// At startup and daily, restore proven non-launches in one locked change.
    /// Old, empty tickets prove nothing and expire as before.
    pub fn sweep(&self, mut keep: impl FnMut(&str) -> Option<bool>) {
        let mut pending = Vec::new();
        const OVER: std::time::Duration = std::time::Duration::from_secs(86400);
        let listed = self
            .path
            .parent()
            .and_then(|folder| std::fs::read_dir(folder).ok());
        for entry in listed.into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(key) = name
                .to_str()
                .and_then(|n| n.strip_prefix("once-words-"))
                .and_then(|n| n.strip_suffix(".spent"))
            else {
                continue;
            };
            let Some(ticket) = self.ticket(key) else {
                continue;
            };
            let Ok(info) = entry.metadata() else { continue };
            if info.len() > 0 {
                match keep(key) {
                    Some(true) if pending.len() < MAX_ENTRIES => {
                        pending.push((key.to_owned(), ticket))
                    }
                    Some(false) => {
                        self.forget(key);
                    }
                    _ => {}
                }
            } else if info
                .modified()
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > OVER)
            {
                self.forget(key);
            }
        }
        self.recover(&pending);
    }

    pub fn recover_one(&self, key: &str) {
        if let Some(ticket) = self.ticket(key)
            && ticket.metadata().is_ok_and(|info| info.len() > 0)
        {
            self.recover(&[(key.to_owned(), ticket)]);
        }
    }

    fn recover(&self, pending: &[(String, PathBuf)]) {
        if pending.is_empty() {
            return;
        }
        let mut restored = Vec::new();
        let written = self.marked(|held, marks| {
            for (key, ticket) in pending {
                let mut saved = Marks::new();
                let Ok((READ_OK, mut words)) = read_marked(self.host, ticket, &mut saved) else {
                    continue;
                };
                let Some(entry) = words.pop().filter(|entry| &entry.0 == key) else {
                    continue;
                };
                if !held.iter().any(|(id, _)| id == key) {
                    if held.len() == MAX_ENTRIES {
                        continue;
                    }
                    if let Some(mark) = saved.remove(key) {
                        marks.insert(key.clone(), mark);
                    }
                    held.push(entry);
                }
                restored.push(key);
            }
        });
        if matches!(written, Ok((_, true))) {
            for key in restored {
                self.forget(key);
            }
        }
    }

    pub fn forget(&self, key: &str) -> bool {
        self.ticket(key)
            .is_some_and(|path| match std::fs::remove_file(path) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            })
    }

    pub fn spend(&self, key: &str, seen: &Str) -> Result<bool, &'static str> {
        let Some(ticket) = self.ticket(key) else {
            return Ok(false);
        };
        let (spent, written) = self.marked(|held, marks| {
            if !self.matches_home(marks.get(key)) {
                return false;
            }
            let Some(index) = held
                .iter()
                .position(|(each, (text, _))| each == key && text == seen)
            else {
                return false;
            };
            self.sweep_tickets();
            if !self.forget(key) || std::fs::File::create_new(&ticket).is_err() {
                return false;
            }
            held.remove(index);
            true
        })?;
        if !written && spent == Some(true) {
            self.forget(key);
        }
        Ok(spent == Some(true) && written)
    }

    /// Words that were spent on a send that never started, put back - unless they were cleared since, or others written:
    /// then there is nothing to put back. False where the file could not be written: the ticket stands, to try again.
    pub fn restore_spent(&self, key: &str, words: &Value) -> Result<bool, &'static str> {
        let Some(ticket) = self.ticket(key) else {
            return Ok(true);
        };
        let Ok(text) = validate_custom(words) else {
            return Ok(self.forget(key));
        };
        let now = self.host.now();
        let result = self.marked(|held, marks| {
            if !ticket.exists() || held.iter().any(|(each, _)| each == key) {
                return true;
            }
            if held.len() == MAX_ENTRIES {
                return false;
            }
            self.bind(marks, key);
            held.push((key.to_owned(), (Str::from(text.as_str()), now)));
            true
        });
        if !matches!(result, Ok((Some(true), true))) {
            self.defer(&ticket, key, &text, now);
            return result.map(|_| false);
        }
        Ok(self.forget(key))
    }

    /// `unchanged(key, seen)`: whether this interruption's words are still `seen`, read under the file's lock.
    pub fn unchanged(&self, key: &str, seen: Option<&Str>) -> Result<Option<bool>, &'static str> {
        let (answer, written) = self.marked(|held, marks| {
            if self.kept_locally(held, marks, key) {
                return seen.is_none();
            }
            if !self.matches_home(marks.get(key)) {
                return seen.is_none() && marks.get(key) == Some(&Mark::Kept);
            }
            let found = held
                .iter()
                .find(|(each, _)| each == key)
                .map(|(_, (text, _))| text);
            found == seen
        })?;
        Ok(if written { answer } else { None })
    }

    /// `restore(key, text, now=None)`: words put back for `key` only if it holds none now.
    pub fn restore(&self, key: &str, text: &Value, now: Option<f64>) -> Result<bool, &'static str> {
        let Ok(text) = validate_custom(text) else {
            return Ok(false);
        };
        let moment = now.unwrap_or_else(|| self.host.now());
        let (answer, written) = self.change(|held| {
            if held.iter().any(|(each, _)| each == key) || held.len() >= MAX_ENTRIES {
                return false;
            }
            held.push((key.to_owned(), (Str::from(text.as_str()), moment)));
            true
        })?;
        Ok(answer == Some(true) && written)
    }

    /// `prune(keep)`: every entry whose interruption `keep` no longer keeps taken away; how many.
    pub fn prune(&self, keep: impl Fn(&str) -> bool) -> Result<usize, &'static str> {
        let mut marks = Marks::new();
        let (why, held) = read_marked(self.host, &self.path, &mut marks)?;
        if why == READ_MISSING
            || (why == READ_OK
                && held
                    .iter()
                    .all(|(key, _)| marks.get(key) == Some(&Mark::Kept) || keep(key)))
        {
            return Ok(0);
        }
        let (answer, written) = self.marked(|held, marks| {
            let before = held.len();
            // Persist a missed mark when pruning would otherwise remove it.
            self.apply_kept(held, marks);
            held.retain(|(key, _)| marks.get(key) == Some(&Mark::Kept) || keep(key));
            before - held.len()
        })?;
        Ok(if written { answer.unwrap_or(0) } else { 0 })
    }
}

#[test]
fn hunt_clear_wins_before_spending_and_before_a_failed_launch_returns() {
    let dir = std::env::temp_dir().join(format!("car-words-hunt-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let host = crate::host::SystemHost::new("");
    let file = dir.join(FILE_NAME);
    let held = OnceWords::of(file.to_str().unwrap(), &host);
    let key = "a".repeat(64);
    let words = Value::from("first");
    let seen = Str::from("first");
    let put = || {
        held.put(&key, &words, Some(1.), || Ok::<_, ()>(()))
            .unwrap()
    };
    assert!(put());
    assert_eq!(held.unchanged(&key, Some(&seen)), Ok(Some(true)));
    assert!(held.remove(&key).unwrap());
    let spent_after_clear = held.spend(&key, &seen).unwrap();
    assert!(put());
    assert!(held.spend(&key, &seen).unwrap());
    assert!(held.remove(&key).unwrap());
    // Settled: there is nothing to put back, and nothing is.
    assert!(held.restore_spent(&key, &words).unwrap());
    let restored_after_clear = held.words(&key).unwrap().is_some();
    assert!(put());
    assert!(held.spend(&key, &seen).unwrap());
    assert!(held.restore_spent(&key, &words).unwrap());
    assert!(!held.spend(&key, &Str::from("an older draft")).unwrap());
    assert_eq!(held.words(&key), Ok(Some(seen.clone())));
    assert!(held.remove(&key).unwrap());
    // A file that cannot be written keeps the ticket: the words are put back at the next try.
    assert!(put());
    assert!(held.spend(&key, &seen).unwrap());
    std::fs::create_dir(&file).unwrap();
    assert!(!held.restore_spent(&key, &words).unwrap());
    std::fs::remove_dir(&file).unwrap();
    assert!(held.restore_spent(&key, &words).unwrap());
    assert_eq!(held.words(&key), Ok(Some(Str::from("first"))));
    // A ticket a watcher left behind goes with a later send, one of a send under way does not.
    let ticket = |key: &str, hours: u64| {
        let path = held.ticket(key).unwrap();
        let made = std::fs::File::create(&path).unwrap();
        let age = std::time::Duration::from_secs(hours * 3600);
        made.set_modified(std::time::SystemTime::now() - age)
            .unwrap();
        path
    };
    let (old, young) = (ticket(&"b".repeat(64), 30), ticket(&"c".repeat(64), 1));
    assert!(held.spend(&key, &seen).unwrap());
    assert_eq!((old.exists(), young.exists()), (false, true));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!((spent_after_clear, restored_after_clear), (false, false));
}
