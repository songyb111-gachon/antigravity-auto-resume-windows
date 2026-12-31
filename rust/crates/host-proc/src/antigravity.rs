//! Which desktop is there, for its version and its compatibility. A relay's own two parents are the plugin's to follow.
use super::{
    Snapshot,
    trust::{Held, Trust, same},
};
use std::path::{Path, PathBuf};

const GOOGLE: &str = "Google LLC";
const DESKTOP: &str = "Antigravity.exe";

/// Inspect only the caller's candidate, without enumerating running desktops.
pub fn installed_version(path: &Path) -> Option<String> {
    let _held = Trust::default().verify(path, DESKTOP, GOOGLE)??;
    super::win::file_version(path)
}

#[derive(PartialEq, Eq, Debug)]
pub enum Installation {
    Running(PathBuf),
    Default(PathBuf),
    Ambiguous,
    Unknown,
}

/// Only a complete scan can promote the installer's location to the answer.
pub fn discover(snapshot: &Snapshot, trust: &Trust, local_appdata: &Path) -> Installation {
    discover_held(snapshot, trust, local_appdata).installation
}

/// The handles stay with the choice until the caller has read its version.
/// The path alone could refer to a replacement by the time a reader reopens it.
pub struct Choice {
    installation: Installation,
    held: Option<Held>,
}
impl Choice {
    fn missing(installation: Installation) -> Self {
        Self {
            installation,
            held: None,
        }
    }
    pub fn installation(&self) -> &Installation {
        &self.installation
    }
    pub fn file_version(&self) -> Option<String> {
        let _held = self.held.as_ref()?;
        match &self.installation {
            Installation::Default(path) | Installation::Running(path) => {
                super::win::file_version(path)
            }
            _ => None,
        }
    }
}

pub fn discover_held(snapshot: &Snapshot, trust: &Trust, local_appdata: &Path) -> Choice {
    let mut found: Option<(PathBuf, Held)> = None;
    let mut unknown = false;
    for (i, row) in snapshot.0.values().filter(|row| row.desktop).enumerate() {
        if i >= 128 {
            return Choice::missing(Installation::Unknown);
        }
        let Some(process) = super::win::Process::open(*row) else {
            unknown = true;
            continue;
        };
        let Some(path) = process.image().map(PathBuf::from) else {
            unknown = true;
            continue;
        };
        match trust.verify(&path, DESKTOP, GOOGLE) {
            Some(Some(held)) if held.predates(row.id) && process.live() => {
                if found.as_ref().is_some_and(|(first, _)| !same(first, &path)) {
                    return Choice::missing(Installation::Ambiguous);
                }
                found = Some((path, held));
            }
            Some(None) => {}
            _ => unknown = true,
        }
    }
    if unknown {
        return Choice::missing(Installation::Unknown);
    }
    if let Some((path, held)) = found {
        return Choice {
            installation: Installation::Running(path),
            held: Some(held),
        };
    }
    let path = local_appdata
        .join("Programs")
        .join("Antigravity")
        .join(DESKTOP);
    match trust.verify(&path, DESKTOP, GOOGLE) {
        Some(Some(held)) => Choice {
            installation: Installation::Default(path),
            held: Some(held),
        },
        _ => Choice::missing(Installation::Unknown),
    }
}

/// Activity counts processes by image name (source.py:153-158). This is
/// never evidence of a trusted installation or a reason to send.
pub fn desktop_starts(snapshot: &Snapshot) -> Vec<Option<u64>> {
    snapshot
        .0
        .values()
        .filter(|row| row.desktop)
        .map(|row| (row.id.created != 0).then_some(row.id.created))
        .collect()
}

#[cfg(test)]
mod activity {
    use super::*;
    use crate::{Id, Row};

    #[test]
    fn keep_an_unknown_start_and_exclude_other_images() {
        let row = |pid, created, desktop| {
            (
                pid,
                Row {
                    id: Id { pid, created },
                    parent: 0,
                    session: 1,
                    desktop,
                },
            )
        };
        let snapshot = Snapshot([row(1, 12, true), row(2, 0, true), row(3, 18, false)].into());
        let mut starts = desktop_starts(&snapshot);
        starts.sort();
        assert_eq!(starts, [None, Some(12)]);
    }
}
