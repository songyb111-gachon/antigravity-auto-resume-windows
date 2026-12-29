//! Which commit a workspace stands at, for the guard that notices a changed task (`history.workspace_head_digest`). `git` is
//! never started, and at most `MAX_HEAD_BYTES` of a file are read.
use crate::files::{Fault, is_local_folder};
use app_antigravity::task::{
    HEAD_NONE, HEAD_UNREADABLE, MAX_HEAD_BYTES, gitdir_from_file, head_digest,
    local_workspace_folder,
};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// `none`, `unreadable`, or the SHA-256 of the bytes of the workspace's `.git/HEAD`.
pub fn workspace_head_digest(workspace: &str) -> String {
    match local_workspace_folder(workspace).map(|folder| holder(&folder)) {
        Some(Holder::None) => HEAD_NONE.to_owned(),
        Some(Holder::At(folder)) => head_digest(small_file(&folder.join("HEAD")).as_deref()),
        Some(Holder::Unreadable) | None => HEAD_UNREADABLE.to_owned(),
    }
}

enum Holder {
    None,
    Unreadable,
    At(PathBuf),
}

/// The folder with this checkout's HEAD: `.git` itself, or the one the `.git` file of a worktree names.
fn holder(folder: &str) -> Holder {
    let is_folder = |path: &Path| fs::symlink_metadata(path).map(|is| is_local_folder(path, &is));
    if !is_folder(Path::new(folder)).unwrap_or(false) {
        return Holder::Unreadable;
    }
    let marker = Path::new(folder).join(".git");
    match is_folder(&marker) {
        Ok(true) => Holder::At(marker),
        Ok(false) => small_file(&marker)
            .and_then(|raw| gitdir_from_file(folder, &raw))
            .map_or(Holder::Unreadable, |target| Holder::At(target.into())),
        Err(error) if Fault::of(&error) == Fault::NotFound => Holder::None,
        Err(_) => Holder::Unreadable,
    }
}

/// `history._small_regular_file`. A file a cloud folder keeps elsewhere is a file here as well; a symbolic link is none.
fn small_file(path: &Path) -> Option<Vec<u8>> {
    let small = |length: u64| length <= MAX_HEAD_BYTES as u64;
    let found = fs::symlink_metadata(path).ok()?;
    if !found.is_file() || !small(found.len()) {
        return None;
    }
    let mut raw = Vec::new();
    let most = MAX_HEAD_BYTES as u64 + 1;
    File::open(path)
        .ok()?
        .take(most)
        .read_to_end(&mut raw)
        .ok()?;
    small(raw.len() as u64).then_some(raw)
}
