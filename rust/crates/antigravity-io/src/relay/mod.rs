//! The relay's file protocol with real files, both ends of it. The order of the steps, the documents and what an end means are
//! `app_antigravity::relay`'s; here they are done.
//!
//! * [`watcher`] - publish a request, wait for the answer, withdraw.
//! * [`worker`] - the heartbeat, taking a request, its markers, the child, the answer, the clean-up.
//! * [`traces`] - what is left on disk of a request nobody remembers.
//!
//! The names and documents are the published version's, so either end may stand beside the other one's older program.
use crate::files::{self, Fault, Sharing};
use app_antigravity::relay::{
    MAX_RECORD,
    document::{BeatFile, RelayStatus, relay_status},
    name::{FileKind, Folder, file_kind},
};
use std::path::{Path, PathBuf};

pub mod child;
pub mod plugin;
pub mod seen;
pub mod traces;
pub mod watcher;
pub mod worker;

const HEARTBEAT: &str = "heartbeat.json";
const LOG: &str = "relay.jsonl";
/// The most names read from one of the folders. A partial listing cannot prove absence.
pub const MAX_NAMES: usize = 20_000;

/// Each step that leaves something behind or ends something, told right after it was done: for a log, and for the tests that
/// end the program there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    // The watcher's.
    /// The request is written under a name nobody looks for.
    Written,
    Published,
    /// An answer was read and removed.
    AnswerRead,
    /// Removing the request was tried.
    TakenBack,
    /// Making the marker that ends the request was tried.
    Ended,
    // The relay's.
    Taken,
    Marked,
    /// The request was read.
    Read,
    /// The taken file is removed.
    Removed,
    /// The reservation's marker is made, under the store's lock.
    Attempted,
    /// The child was started, under the store's lock.
    Started,
    Unlocked,
    ChildEnded,
    Answered,
}
impl Step {
    pub const ALL: [Self; 14] = [
        Self::Written,
        Self::Published,
        Self::AnswerRead,
        Self::TakenBack,
        Self::Ended,
        Self::Taken,
        Self::Marked,
        Self::Read,
        Self::Removed,
        Self::Attempted,
        Self::Started,
        Self::Unlocked,
        Self::ChildEnded,
        Self::Answered,
    ];
}
/// Who is told of the steps.
pub type Told<'a> = &'a (dyn Fn(Step) + Sync);
/// Nobody.
pub const NOBODY: Told<'static> = &|_| {};

/// The protocol's folders, below the one folder the caller names.
#[derive(Clone, Debug)]
pub struct Folders {
    root: PathBuf,
    requests: PathBuf,
    legacy: PathBuf,
    claims: PathBuf,
    results: PathBuf,
}
impl Folders {
    /// `root` is the product's own `relay` folder. It and the three in it are made where they are missing; the folder above it
    /// has to be there. Each is refused where it is a link. The watcher makes the claims folder too: it ends a request with
    /// a marker in it, also where no relay ever ran.
    pub fn open(root: &Path) -> Result<Self, Fault> {
        let folders = Self {
            root: root.to_owned(),
            requests: root.join(app_antigravity::relay::document::ROUTED),
            legacy: root.join(app_antigravity::relay::document::LEGACY),
            claims: root.join("claims"),
            results: root.join("results"),
        };
        for folder in [
            &folders.root,
            &folders.requests,
            &folders.legacy,
            &folders.claims,
            &folders.results,
        ] {
            files::plain_folder(folder, true)?;
        }
        Ok(folders)
    }

    /// Whether a relay runs, and which (`relay.relay_status`). `now` is asked after the file was read: a heartbeat renewed
    /// between the two would be from the future.
    pub fn status(&self, now: impl FnOnce() -> f64) -> RelayStatus {
        status_in(&self.root, now)
    }
    fn heartbeat(&self) -> Result<Vec<u8>, Fault> {
        heartbeat(&self.root)
    }
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

fn heartbeat(root: &Path) -> Result<Vec<u8>, Fault> {
    // Shared with everybody, or the relay could not renew it meanwhile.
    files::read(&root.join(HEARTBEAT), MAX_RECORD, Sharing::Everyone)
}

/// `Folders::status` for one who only looks: nothing is made where nothing is.
pub fn status_in(root: &Path, now: impl FnOnce() -> f64) -> RelayStatus {
    let read = files::plain_folder(root, false).and_then(|()| heartbeat(root));
    let file = match &read {
        Ok(raw) => BeatFile::Read(raw),
        Err(Fault::NotFound) => BeatFile::Missing,
        Err(_) => BeatFile::Unreadable,
    };
    relay_status(file, now())
}

impl Folders {
    /// Both generations of watcher can be present. Never count a partial directory.
    pub(crate) fn pending_counts(
        &self,
        home: &str,
        conversation: &str,
        marker: &str,
        now: f64,
    ) -> Option<(u64, u64)> {
        use app_antigravity::relay::{Outcome, document::Request};
        let names = || {
            let mut paths = Vec::new();
            for folder in [&self.requests, &self.legacy] {
                files::plain_folder(folder, false).ok()?;
                let (entries, whole) = files::list(folder, MAX_NAMES).ok()?;
                if !whole {
                    return None;
                }
                for entry in entries {
                    // No relay takes a file of another name, so it can hide no message.
                    if file_kind(Folder::Requests, &entry.name) != Some(FileKind::Request) {
                        continue;
                    }
                    if !entry.plain_file {
                        return None;
                    }
                    let id = entry.name.strip_suffix(".json")?.to_owned();
                    paths.push((folder.join(entry.name), id));
                }
            }
            paths.sort();
            Some(paths)
        };
        let paths = names()?;
        let mut ours = 0u64;
        let mut foreign = 0u64;
        for (path, id) in &paths {
            let raw = files::read(path, MAX_RECORD, Sharing::Everyone).ok()?;
            let request = match Request::read(Some(&raw), id, now) {
                Ok(request) => request,
                Err(Outcome::Expired) => continue,
                Err(_) => return None,
            };
            if request.conversation() != conversation {
                continue;
            }
            if request.document().get("target_home_key")?.as_str()? != home {
                return None;
            }
            if std::str::from_utf8(&raw).ok()?.contains(marker) {
                ours = ours.checked_add(1)?;
            } else {
                foreign = foreign.checked_add(1)?;
            }
        }
        (paths == names()?).then_some((ours, foreign))
    }
}
