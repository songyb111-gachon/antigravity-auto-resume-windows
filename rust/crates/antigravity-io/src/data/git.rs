//! Local-file-only `.git/HEAD` reader for the task-changed guard (`history.workspace_head_digest`).
//! Never starts `git`, never follows links, and caps every read at `MAX_HEAD_BYTES`.
use crate::files::{self, Fault, Sharing};
use app_antigravity::task::{
    HEAD_NONE, HEAD_UNREADABLE, MAX_HEAD_BYTES, gitdir_from_file, head_digest,
    local_workspace_folder,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Return `"none"`, `"unreadable"`, or the SHA-256 hex digest of the workspace's `.git/HEAD` bytes.
pub fn workspace_head_digest(workspace_path: &str) -> String {
    let Some(folder) = local_workspace_folder(workspace_path) else {
        return HEAD_UNREADABLE.to_owned();
    };
    let folder_path = Path::new(&folder);
    match fs::symlink_metadata(folder_path) {
        Ok(meta) if meta.is_dir() && !files::is_link(&meta) => {}
        _ => return HEAD_UNREADABLE.to_owned(),
    }
    let marker = folder_path.join(".git");
    let holder: PathBuf = match fs::symlink_metadata(&marker) {
        Err(error) if Fault::of(&error) == Fault::NotFound => return HEAD_NONE.to_owned(),
        Err(_) => return HEAD_UNREADABLE.to_owned(),
        Ok(meta) if files::is_link(&meta) => return HEAD_UNREADABLE.to_owned(),
        Ok(meta) if meta.is_dir() => marker,
        Ok(meta) if meta.is_file() => {
            let Ok(raw) = files::read(&marker, MAX_HEAD_BYTES, Sharing::Everyone) else {
                return HEAD_UNREADABLE.to_owned();
            };
            let Some(target) = gitdir_from_file(&folder, &raw) else {
                return HEAD_UNREADABLE.to_owned();
            };
            PathBuf::from(target)
        }
        Ok(_) => return HEAD_UNREADABLE.to_owned(),
    };
    let head = holder.join("HEAD");
    match files::read(&head, MAX_HEAD_BYTES, Sharing::Everyone) {
        Ok(raw) => head_digest(Some(&raw)),
        Err(_) => HEAD_UNREADABLE.to_owned(),
    }
}
