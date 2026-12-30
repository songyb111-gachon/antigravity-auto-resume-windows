//! Check the path each time, but ask the trust provider only on a new file stamp.
use super::{local, win};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    sync::Mutex,
};

pub fn same(a: &Path, b: &Path) -> bool {
    matches!((a.to_str(),b.to_str()),(Some(x),Some(y)) if local(x) && local(y) &&
        x.replace('/',"\\").eq_ignore_ascii_case(&y.replace('/',"\\")))
}

pub(crate) fn named(path: &Path, name: &str) -> bool {
    path.file_name()
        .is_some_and(|file| file.eq_ignore_ascii_case(name))
}

pub struct Held {
    _parents: Vec<File>,
    file: File,
    pub(crate) stamp: win::Stamp,
}

// An open ancestor without delete sharing prevents a rename while its child is checked.
fn open(path: &Path, folder: bool) -> Option<File> {
    const OPEN_REPARSE: u32 = 0x00200000;
    const BACKUP_SEMANTICS: u32 = 0x02000000;
    let mut options = OpenOptions::new();
    if folder {
        options.access_mode(0x80).share_mode(3);
    } else {
        options.read(true).share_mode(1);
    }
    let file = options
        .custom_flags(OPEN_REPARSE | BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    (plain(meta.file_attributes()) && meta.is_dir() == folder).then_some(file)
}

pub(crate) fn plain(attributes: u32) -> bool {
    attributes & 0x400 == 0
}

fn parents(path: &Path) -> Option<Vec<File>> {
    let text = path.to_str()?;
    if !local(text) || !win::fixed(text.get(..3)?)? {
        return None;
    }
    let components: Vec<_> = path.ancestors().skip(1).collect();
    components
        .iter()
        .rev()
        .skip(1)
        .map(|p| open(p, true))
        .collect()
}

/// Which file a checked program was, to be asked again later without keeping it open. When a file was last changed is not
/// part of it: Windows moves that time under a running program too (seen 2026-12-29 on one of 91, hours after its start).
#[derive(Clone, PartialEq, Eq)]
pub struct Print(u64, [u8; 16], u64, i64);

impl Print {
    /// `None` where the file cannot be read just now.
    pub fn still(&self, path: &Path) -> Option<bool> {
        Some(Held::read(path)?.print() == *self)
    }
}

impl Held {
    pub fn print(&self) -> Print {
        Print(self.stamp.0, self.stamp.1, self.stamp.2, self.stamp.3)
    }
    /// This exact local image, held in place with its ancestors for as long as the answer is kept.
    pub fn running(path: &Path, id: super::Id) -> Option<Self> {
        let held = Self::read(path)?;
        held.predates(id).then_some(held)
    }
    /// The later of the two times: a replacement can carry the old write time and birth, and only the time of the last
    /// change shows it. Windows can move that one under a running program as well (see `Print`). The program is refused
    /// then until it starts again, since no stamp tells the two apart.
    pub(crate) fn predates(&self, id: super::Id) -> bool {
        u64::try_from(self.stamp.3.max(self.stamp.4)).is_ok_and(|t| t != 0 && t <= id.created)
    }
    fn read(path: &Path) -> Option<Self> {
        let _parents = parents(path)?;
        let file = open(path, false)?;
        let stamp = win::stamp(&file)?;
        Some(Self {
            _parents,
            file,
            stamp,
        })
    }
}

type Signed = Option<(String, String)>;
type Inspect = fn(&Path, &File) -> Option<Signed>;
fn inspect(path: &Path, file: &File) -> Option<Signed> {
    match win::signature(path, file)? {
        None => Some(None),
        Some(signer) => Some(Some((signer, win::original(path)?))),
    }
}

pub struct Trust {
    cache: Mutex<HashMap<win::Stamp, Signed>>,
    inspect: Inspect,
}
impl Default for Trust {
    fn default() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            inspect,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Trusted,
    Refused,
    Unknown,
}

impl Trust {
    /// A path can already name an update that replaced the running image.
    pub fn running(&self, path: &Path, name: &str, signer: &str, id: super::Id) -> Option<Held> {
        let held = self.verify(path, name, signer)??;
        held.predates(id).then_some(held)
    }

    /// Both the expected on-disk name and the signed OriginalFilename must agree.
    pub fn check(&self, path: &Path, expected_name: &str, signer: &str) -> Verdict {
        match self.verify(path, expected_name, signer) {
            Some(Some(_)) => Verdict::Trusted,
            Some(None) => Verdict::Refused,
            None => Verdict::Unknown,
        }
    }
    pub(crate) fn verify(&self, path: &Path, name: &str, signer: &str) -> Option<Option<Held>> {
        if signer.is_empty() || !named(path, name) || !name.to_ascii_lowercase().ends_with(".exe") {
            return Some(None);
        }
        let held = Held::read(path)?;
        let mut cache = self.cache.lock().ok()?;
        let signed = if let Some(result) = cache.get(&held.stamp) {
            result.clone()
        } else {
            let result = (self.inspect)(path, &held.file)?;
            if win::stamp(&held.file)? != held.stamp {
                return None;
            }
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(held.stamp.clone(), result.clone());
            result
        };
        let good = signed
            .is_some_and(|(cn, original)| cn == signer && original.eq_ignore_ascii_case(name));
        Some(good.then_some(held))
    }
    #[cfg(test)]
    pub(crate) fn fixture(inspect: Inspect) -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
            inspect,
        }
    }
}
