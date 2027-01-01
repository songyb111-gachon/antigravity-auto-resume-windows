//! Windows observations for the two desktop adapters. No lookup opens every process.
//! Take one inventory per pass. Hold on to Id, never just a pid, between passes.
#![deny(unsafe_code)]
pub mod antigravity;
pub mod apart;
#[allow(unsafe_code)]
pub mod rm;
#[cfg(test)]
mod tests;
pub mod trust;
#[allow(unsafe_code)]
mod win;
use std::{collections::HashMap, path::PathBuf};
pub use win::Pin;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Id {
    pub pid: u32,
    /// Windows FILETIME, in 100 ns ticks.
    pub created: u64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Row {
    id: Id,
    parent: u32,
    session: u32,
    desktop: bool,
}

pub struct Snapshot(HashMap<u32, Row>);

/// Only for setup's filename matches. A native path can rule out a match,
/// but it cannot identify a program for handover.
pub enum SetupImage {
    Readable(PathBuf),
    Gone,
    Foreign,
    Unreadable(Option<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status<T> {
    Found(T),
    Gone,
    Unknown,
}

/// Deliberately has no Debug. Arguments can contain private data.
pub struct Details {
    pub id: Id,
    pub parent_pid: u32,
    pub session: u32,
    pub image: PathBuf,
    pub command: String,
    pub arguments: Vec<String>,
}
impl Details {
    /// A missing flag and a flag that cannot be interpreted have different answers.
    pub fn data_dir(&self, flag: &str) -> Status<PathBuf> {
        directory(&self.arguments, flag)
    }
}
fn directory(args: &[String], flag: &str) -> Status<PathBuf> {
    let mut result = Status::Gone;
    let mut args = args.iter().skip(1);
    while let Some(word) = args.next() {
        let (key, value) = match word.split_once('=') {
            Some((k, v)) => (k, Some(v)),
            None => (word.as_str(), None),
        };
        let tail = flag.trim_start_matches('-');
        if !key
            .trim_start_matches(['-', '/'])
            .eq_ignore_ascii_case(tail)
        {
            continue;
        }
        if key != flag || result != Status::Gone {
            return Status::Unknown;
        }
        let Some(value) = value.or_else(|| args.next().map(String::as_str)) else {
            return Status::Unknown;
        };
        if !local(value) {
            return Status::Unknown;
        }
        result = Status::Found(PathBuf::from(value));
    }
    result
}

fn local(path: &str) -> bool {
    let Some((root, rest)) = path.split_at_checked(3) else {
        return false;
    };
    if !root.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || !(root.ends_with(":\\") || root.ends_with(":/"))
        || path.len() > 32767
    {
        return false;
    }
    let mut parts = rest.split(['\\', '/']);
    parts.clone().take(65).count() <= 64
        && parts.all(|p| {
            !p.is_empty()
                && !p.ends_with(['.', ' '])
                && !p.contains([':', '\0', '*', '?', '"', '<', '>', '|'])
                && !p.chars().any(char::is_control)
        })
}

impl Snapshot {
    /// None means the inventory itself was incomplete. It is never an empty listing.
    pub fn take() -> Option<Self> {
        Self::matching(&Default::default()).map(|(snapshot, _)| snapshot)
    }

    /// Only image names found in the two supplied trees warrant further queries.
    pub fn matching(names: &std::collections::HashSet<String>) -> Option<(Self, Vec<Id>)> {
        let mut map = HashMap::new();
        let mut matches = Vec::new();
        for row in win::rows(|id, bytes| {
            if names.is_empty() {
                return;
            }
            let units: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect();
            if let Ok(name) = String::from_utf16(&units)
                && names.contains(&name.to_uppercase())
            {
                matches.push(id);
            }
        })? {
            if map.insert(row.id.pid, row).is_some() {
                return None;
            }
        }
        Some((Self(map), matches))
    }

    pub fn image(&self, id: Id) -> Option<PathBuf> {
        let process = win::Process::open(self.row(id)?)?;
        let image = process.image()?;
        process.live().then(|| image.into())
    }

    pub fn setup_image(&self, id: Id) -> SetupImage {
        self.setup_probe(id, win::Process::image)
    }

    fn setup_probe(
        &self,
        id: Id,
        image: impl FnOnce(&win::Process) -> Option<String>,
    ) -> SetupImage {
        use win::Access;
        let Some(row) = self.row(id) else {
            return SetupImage::Unreadable(None);
        };
        if self
            .0
            .get(&std::process::id())
            .is_some_and(|ours| ours.session != row.session)
        {
            return SetupImage::Foreign;
        }
        match win::Process::inspect(id.pid) {
            Some(Access::Foreign) => return SetupImage::Foreign,
            Some(Access::Gone) => return SetupImage::Gone,
            Some(Access::Ours(process, found, session)) => {
                if found != id {
                    return SetupImage::Gone;
                }
                // Even a successful read can belong to a child that just exited.
                match (image(&process), process.alive()) {
                    (_, Some(false)) => return SetupImage::Gone,
                    (Some(path), Some(true)) if session == row.session => {
                        return SetupImage::Readable(path.into());
                    }
                    _ => {}
                }
            }
            None => {}
        }
        // A restricted inventory can omit even a live process after its ACL changes.
        // If the pid has been reused the original is already gone. This path can
        // only exclude a candidate, never grant ownership to its replacement.
        let name = win::native_image(id.pid);
        if name.is_none() && win::missing(id.pid) {
            SetupImage::Gone
        } else {
            SetupImage::Unreadable(name)
        }
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }

    pub fn identity(&self, pid: u32) -> Status<Id> {
        let Some(row) = self.0.get(&pid) else {
            // A restricted inventory can omit a process, or one can start after capture.
            return if win::missing(pid) {
                Status::Gone
            } else {
                Status::Unknown
            };
        };
        match win::Process::open(*row) {
            Some(process) if process.live() => Status::Found(row.id),
            _ => Status::Unknown,
        }
    }
    fn row(&self, id: Id) -> Option<Row> {
        self.0.get(&id.pid).copied().filter(|row| row.id == id)
    }
    pub fn parent(&self, child: Id) -> Option<Id> {
        let row = self.row(child)?;
        let parent = self.0.get(&row.parent)?;
        (parent.session == row.session && parent.id.created < child.created).then_some(parent.id)
    }
    /// A missing parent may have exited. Do not splice its replacement into the chain.
    pub fn chain(&self, start: Id, ancestors: usize) -> Option<Vec<Details>> {
        if ancestors > 16 {
            return None;
        }
        let mut next = start;
        let mut found = Vec::new();
        for depth in 0..=ancestors {
            if depth != 0 {
                next = self.parent(next)?;
            }
            found.push(self.details(next)?);
        }
        self.still(found.iter().map(|d| d.id)).then_some(found)
    }
    pub fn details(&self, id: Id) -> Option<Details> {
        let row = self.row(id)?;
        let process = win::Process::open(row)?;
        let image = PathBuf::from(process.image()?);
        let command = process.command()?;
        let arguments = win::arguments(&command)?;
        if !process.live() || arguments.first()?.is_empty() {
            return None;
        }
        Some(Details {
            id,
            parent_pid: row.parent,
            session: row.session,
            image,
            command,
            arguments,
        })
    }
    fn still(&self, mut ids: impl Iterator<Item = Id>) -> bool {
        ids.all(|id| self.identity(id.pid) == Status::Found(id))
    }
}
