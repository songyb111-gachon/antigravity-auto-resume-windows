//! Antigravity's own files, read and never written: where they are below the one folder the caller names, and the guard asked
//! before each is opened.
//!
//! * [`db`] - one read-only connection, and its faults.
//! * [`summaries`] - the list of conversations.
//! * [`steps`] - one conversation's steps.
//! * [`kept`] - the used-up limits of all of them.
//! * [`transcript`] - its transcript.
//! * [`picture`] - the three together, and whether they are of one moment.
use crate::files::Fault;
use crate::home::resolved;
use app_antigravity::forbidden::is_forbidden;
use app_contract::ids::ConversationId;
use std::path::{Path, PathBuf};

pub mod db;
pub mod git;
pub mod json;
pub mod kept;
pub mod picture;
pub mod settings;
pub mod steps;
pub mod summaries;
pub mod transcript;

/// The desktop's data folder.
#[derive(Clone, Debug)]
pub struct Home {
    root: PathBuf,
    inspecting: bool,
}
impl Home {
    /// A folder that is there, on a drive of this PC: a database with a write-ahead log cannot be shared over a network.
    pub fn open(folder: &Path) -> Result<Self, Fault> {
        if folder
            .to_str()
            .is_none_or(|text| text.starts_with(['\\', '/']))
        {
            return Err(Fault::Refused);
        }
        let root = allowed(folder)?;
        if root.to_str().is_none_or(|text| text.starts_with('\\')) {
            return Err(Fault::Refused);
        }
        crate::files::plain_folder(&root, false)?;
        Ok(Self {
            root,
            inspecting: false,
        })
    }
    /// A measurement may leave no SQLite side files, even on a closed WAL database.
    pub fn inspection(folder: &Path) -> Result<Self, Fault> {
        let mut home = Self::open(folder)?;
        home.inspecting = true;
        Ok(home)
    }
    fn database(&self, path: &Path) -> Result<db::Db, Fault> {
        if self.inspecting {
            db::Db::inspect(path)
        } else {
            db::Db::open(path)
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub(crate) fn summaries(&self) -> PathBuf {
        self.root.join("conversation_summaries.db")
    }
    pub(crate) fn conversations(&self) -> PathBuf {
        self.root.join("conversations")
    }
    pub(crate) fn brain(&self) -> PathBuf {
        self.root.join("brain")
    }
    /// An ID is checked where it is made, so it cannot lead out of the folder.
    pub(crate) fn steps(&self, id: &ConversationId) -> PathBuf {
        self.conversations().join(format!("{id}.db"))
    }
    pub(crate) fn transcript(&self, id: &ConversationId) -> PathBuf {
        self.root
            .join("brain")
            .join(id.as_str())
            .join(".system_generated")
            .join("logs")
            .join("transcript_full.jsonl")
    }
}

/// Ask the guard about `path` and then about the path Windows resolves it to, and give that one to be opened: a link or an
/// 8.3 name hides the name that is judged. A folder that cannot be spelled as text is refused.
pub fn allowed(path: &Path) -> Result<PathBuf, Fault> {
    let judge = |path: &Path| match path.to_str() {
        Some(text) if !is_forbidden(text, false) => Ok(()),
        _ => Err(Fault::Forbidden),
    };
    judge(path)?;
    let real = resolved(path)?;
    judge(&real)?;
    Ok(real)
}

// The index can be absent before the first conversation. A missing
// index beside existing databases cannot stand for an empty history.
impl Home {
    pub fn index_written(&self) -> Result<Option<f64>, Fault> {
        use crate::files::{self, Stamp};
        match Stamp::read(&self.summaries()) {
            Ok(stamp) => Ok(Some(stamp.changed_ns() as f64 / 1e9)),
            Err(Fault::NotFound) => {
                let dir = self.conversations();
                match files::plain_folder(&dir, false) {
                    Err(Fault::NotFound) => return Ok(None),
                    check => check?,
                }
                // One file suffices. A directory entry with no readable
                // name cannot prove there are no conversations.
                for entry in std::fs::read_dir(dir)?
                    .take(summaries::MAX_CONVERSATIONS.saturating_add(1))
                    .enumerate()
                {
                    let (i, entry) = entry;
                    let name = entry?.file_name();
                    if i == summaries::MAX_CONVERSATIONS
                        || name.to_str().is_none_or(|s| s.ends_with(".db"))
                    {
                        return Err(Fault::Malformed);
                    }
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}
