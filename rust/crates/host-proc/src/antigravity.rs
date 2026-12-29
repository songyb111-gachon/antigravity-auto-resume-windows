//! Which desktop is there, for its version and its compatibility. A relay's own two parents are the plugin's to follow.
use super::{
    Snapshot,
    trust::{Trust, Verdict, same},
};
use std::path::{Path, PathBuf};

const GOOGLE: &str = "Google LLC";
const DESKTOP: &str = "Antigravity.exe";

#[derive(PartialEq, Eq, Debug)]
pub enum Installation {
    Running(PathBuf),
    Default(PathBuf),
    Ambiguous,
    Unknown,
}

/// Only a complete scan can promote the installer's location to the answer.
pub fn discover(snapshot: &Snapshot, trust: &Trust, local_appdata: &Path) -> Installation {
    let mut found: Option<PathBuf> = None;
    let mut unknown = false;
    for (i, row) in snapshot.0.values().filter(|row| row.desktop).enumerate() {
        if i >= 128 {
            return Installation::Unknown;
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
                if found.as_ref().is_some_and(|first| !same(first, &path)) {
                    return Installation::Ambiguous;
                }
                found = Some(path);
            }
            Some(None) => {}
            _ => unknown = true,
        }
    }
    if unknown {
        return Installation::Unknown;
    }
    if let Some(path) = found {
        return Installation::Running(path);
    }
    let path = local_appdata
        .join("Programs")
        .join("Antigravity")
        .join(DESKTOP);
    match trust.check(&path, DESKTOP, GOOGLE) {
        Verdict::Trusted => Installation::Default(path),
        _ => Installation::Unknown,
    }
}
