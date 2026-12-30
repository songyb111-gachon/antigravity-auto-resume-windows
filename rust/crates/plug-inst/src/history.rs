//! Retention runs with the state directory pinned and the publisher lock held.
//! A directory name alone never proves that the installer made a backup.
use super::*;
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

pub(super) fn prune(site: &Site, newest: Option<&Path>, kept: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(&site.state) else {
        kept.push(site.state.clone());
        return;
    };
    let mut copies = Vec::new();
    for item in entries {
        let Ok(entry) = item else {
            kept.push(site.state.clone());
            return;
        };
        let path = entry.path();
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|v| v.strip_prefix("done-")) else {
            continue;
        };
        if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let inspect = || -> Result<_> {
            let _pin = directory(&path)?;
            let plan = read_plan(site, &path)?;
            require(plan.id == id, "another journal")?;
            // The directory was born as a unique draft under the same lock.
            // Reading or editing a copy must not make it younger.
            Ok((_pin.metadata()?.created()?, plan))
        };
        match inspect() {
            Ok((born, plan)) => copies.push((Some(path.as_path()) == newest, born, path, plan)),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => continue,
            Err(_) => kept.push(path),
        }
    }
    copies.sort_by_key(|(current, born, ..)| std::cmp::Reverse((*current, *born)));
    let mut remaining = 2usize;
    for (current, _, path, plan) in copies {
        if remaining > 0 || current {
            // A first install records a commit but has no prior plugin to keep.
            if plan.old.is_some() {
                remaining = remaining.saturating_sub(1);
            }
            continue;
        }
        if remove(&path, &plan).is_err() && !kept.contains(&path) {
            kept.push(path);
        }
    }
}

// Open every component itself and reserve delete access before removing even
// one file. A held file or junction anywhere leaves the whole copy in place.
fn reserve(path: &Path, dir: bool) -> Result<File> {
    let file = File::options()
        .access_mode(0x10081) // DELETE, read attributes and read data/list
        .share_mode(if dir { 3 } else { 1 })
        .custom_flags(0x02200000) // open reparse point itself, allow directories
        .open(path)?;
    let meta = file.metadata()?;
    require(
        meta.file_attributes() & 0x401 == 0 && meta.is_dir() == dir,
        "unsafe archive member",
    )?;
    if !dir {
        windows::single(&file)?;
    }
    Ok(file)
}

fn collect(path: &Path, depth: usize, held: &mut Vec<File>) -> Result<()> {
    require(depth <= 16, "archive too deep")?;
    for entry in fs::read_dir(path)? {
        require(held.len() < 4098, "archive too large")?;
        let entry = entry?;
        disk::name(text(Path::new(&entry.file_name()))?)?;
        let dir = entry.file_type()?.is_dir();
        held.push(reserve(&entry.path(), dir)?);
        if dir {
            collect(&entry.path(), depth.saturating_add(1), held)?;
        }
    }
    Ok(())
}

fn remove(path: &Path, plan: &Plan) -> Result<()> {
    let root = reserve(path, true)?;
    let proof = reserve(&path.join("plan.json"), false)?;
    let mut bytes = Vec::new();
    (&proof)
        .take(16 * LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    require(bytes == encode(plan)?, "archive changed")?;
    let mut held = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        match entry.file_name().to_str() {
            Some("plan.json") => (),
            Some("previous") if plan.old.is_some() => {
                held.push(reserve(&entry.path(), true)?);
                collect(&entry.path(), 1, &mut held)?;
            }
            Some("settings.before") if plan.edit => held.push(reserve(&entry.path(), false)?),
            _ => return Err(bad("unexpected archive contents")),
        }
    }
    // Children before parents. Keep the plan until the last member is gone.
    while let Some(file) = held.pop() {
        windows::discard(file)?;
    }
    windows::discard(proof)?;
    windows::discard(root)
}
