//! Retention runs with the state directory pinned and the publisher lock held.
//! A directory name alone never proves that the installer made a backup.
use super::*;
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

const KINDS: [&str; 3] = ["done-", "reverted-", "draft-"];

struct Copy {
    current: bool,
    born: std::time::SystemTime,
    path: PathBuf,
    kind: &'static str,
    /// Only a draft can be without one: the plan is the last file of a draft.
    plan: Option<Plan>,
}

/// Keep the two newest of each kind. An unfinished step with a person's changed file, or with the old plugin itself, is
/// never removed and is named each time. Check finished Antigravity copies too.
pub(super) fn prune(site: &Site, newest: Option<&Path>, kept: &mut Vec<PathBuf>) {
    let mut name = |path: PathBuf| {
        if !kept.contains(&path) {
            kept.push(path);
        }
    };
    let Ok(entries) = fs::read_dir(&site.state) else {
        name(site.state.clone());
        return;
    };
    let mut copies = Vec::new();
    for item in entries {
        let Ok(entry) = item else {
            name(site.state.clone());
            return;
        };
        let path = entry.path();
        let file = entry.file_name();
        let Some((kind, id)) = file
            .to_str()
            .and_then(|v| KINDS.iter().find_map(|k| Some((*k, v.strip_prefix(k)?))))
        else {
            continue;
        };
        if id.len() != 64 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let inspect = || -> Result<_> {
            let _pin = directory(&path)?;
            let plan = if kind == "draft-" && !exists(&path.join("plan.json"))? {
                None
            } else {
                Some(read_plan(site, &path)?)
            };
            require(
                plan.as_ref().is_none_or(|plan| plan.id == id),
                "another journal",
            )?;
            // The last read at the live name precedes the rename. Check
            // the actual saved bytes, including after cross-drive recovery.
            if kind == "done-"
                && matches!(site.product, Product::Antigravity)
                && let Some(plan) = &plan
                && let Some(expected) = plan.old.as_deref()
                && (!plan.changed.is_empty()
                    || !matches!(
                        inspect_old(site, &path.join("previous"), &[], Some(expected)),
                        Ok(Some(v)) if v.mark == expected && v.changed.is_empty()
                    ))
            {
                return Ok(None);
            }
            if kind != "done-" && personal(site, &path, kind)? {
                return Ok(None);
            }
            // The directory was born as a unique draft under the same lock.
            // Reading or editing a copy must not make it younger.
            Ok(Some((_pin.metadata()?.created()?, plan)))
        };
        match inspect() {
            Ok(Some((born, plan))) => copies.push(Copy {
                current: Some(path.as_path()) == newest,
                born,
                path,
                kind,
                plan,
            }),
            Ok(None) => name(path),
            Err(e) if e.kind() == io::ErrorKind::InvalidData => continue,
            Err(_) => name(path),
        }
    }
    copies.sort_by_key(|copy| std::cmp::Reverse((copy.current, copy.born)));
    for kind in KINDS {
        let mut remaining = 2usize;
        for copy in copies.iter().filter(|copy| copy.kind == kind) {
            if remaining > 0 || copy.current {
                // A first install records a commit but has no prior plugin to keep.
                if kind != "done-" || copy.plan.as_ref().is_some_and(|plan| plan.old.is_some()) {
                    remaining = remaining.saturating_sub(1);
                }
                continue;
            }
            if remove(copy).is_err() {
                name(copy.path.clone());
            }
        }
    }
}

/// Whether an unfinished step holds more than this program's own unchanged files: the old plugin, or a new one that was
/// changed at its place before it was taken back.
fn personal(site: &Site, path: &Path, kind: &str) -> Result<bool> {
    if exists(&path.join("previous"))? {
        return Ok(true);
    }
    let next = path.join("next");
    // The mark comes last. A draft cut before it never left this folder.
    if !exists(&next)? || (kind == "draft-" && !exists(&next.join(package::MARK))?) {
        return Ok(false);
    }
    match inspect(site, &next) {
        Ok(found) => Ok(found.is_none_or(|v| !v.changed.is_empty())),
        Err(e) if misfit(&e) => Ok(true),
        Err(e) => Err(e),
    }
}

// Open every component itself and reserve delete access before removing even
// one file. A held file or junction anywhere leaves the whole copy in place.
pub(super) fn reserve(path: &Path, dir: bool) -> Result<File> {
    let file = File::options()
        .access_mode(0x10081) // DELETE, read attributes and read data/list
        .share_mode(if dir { 3 } else { 1 })
        .custom_flags(0x02200000) // open reparse point itself, allow directories
        .open(path)?;
    let meta = file.metadata()?;
    require(
        meta.file_attributes() & 0x400 == 0 && meta.is_dir() == dir,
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

fn remove(copy: &Copy) -> Result<()> {
    let (path, finished) = (&copy.path, copy.kind == "done-");
    let root = reserve(path, true)?;
    let proof = match &copy.plan {
        Some(plan) => {
            let proof = reserve(&path.join("plan.json"), false)?;
            let mut bytes = Vec::new();
            (&proof)
                .take(16 * LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            require(bytes == encode(plan)?, "archive changed")?;
            Some(proof)
        }
        None => None,
    };
    let plan = copy.plan.as_ref();
    let mut held = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        match entry.file_name().to_str() {
            Some("plan.json") if proof.is_some() => (),
            Some(name)
                if (finished && name == "previous" && plan.is_some_and(|p| p.old.is_some()))
                    || (!finished && name == "next") =>
            {
                held.push(reserve(&entry.path(), true)?);
                collect(&entry.path(), 1, &mut held)?;
            }
            Some("created" | "ready" | "saved" | "undone" | "aside")
                if plan.is_some_and(|p| p.beside) =>
            {
                held.push(reserve(&entry.path(), true)?);
            }
            Some("settings.before") if plan.is_none_or(|p| p.edit) => {
                held.push(reserve(&entry.path(), false)?);
            }
            Some("replacement") if !finished => held.push(reserve(&entry.path(), false)?),
            _ => return Err(bad("unexpected archive contents")),
        }
    }
    // Children before parents. Keep the plan until the last member is gone.
    while let Some(file) = held.pop() {
        windows::discard(file)?;
    }
    if let Some(proof) = proof {
        windows::discard(proof)?;
    }
    windows::discard(root)
}
