//! Keep the journal on the private drive. Only next and previous have to
//! travel to the plugin drive, since publication itself must be a rename.
use super::*;
use std::io::{Read, Seek, Write};
use std::os::windows::fs::OpenOptionsExt;

pub(super) fn place(site: &Site, plan: &Plan) -> PathBuf {
    if plan.beside {
        site.parent
            .join(format!(".antigravity-auto-resume-{}", plan.id))
    } else {
        site.state.join("active")
    }
}

pub(super) fn prepare(
    site: &Site,
    plan: &Plan,
    incoming: Option<&(&Payload, Manifest)>,
    event: &impl Fn(&str),
) -> Result<()> {
    let work = place(site, plan);
    fs::create_dir(&work)?;
    let _pin = directory(&work)?;
    event("beside");
    let active = site.state.join("active");
    let _held = directory(&active)?;
    fs::create_dir(active.join("created"))?;
    event("created");
    if let Some((files, manifest)) = incoming {
        stage(site, &work, files, manifest, event)?;
    }
    // Before ready, even a missing next can only mean an incomplete draft.
    fs::create_dir(active.join("ready"))?;
    event("ready");
    Ok(())
}

const RESULTS: [(&str, bool, bool); 3] = [
    ("saved", true, false),
    ("undone", false, false),
    ("aside", false, true),
];

/// Decide once before deleting anything. In particular, removing previous
/// during cleanup must never turn a committed uninstall into a rollback.
pub(super) fn settle(
    site: &Site,
    plan: &Plan,
    wait: &mut SwapWait,
    event: &impl Fn(&str),
) -> Result<(bool, bool)> {
    let active = site.state.join("active");
    let _pin = directory(&active)?;
    let work = place(site, plan);
    let mut receipt = None;
    for (name, done, aside) in RESULTS {
        if exists(&active.join(name))? {
            let _mark = directory(&active.join(name))?;
            require(
                receipt.replace((done, aside)).is_none(),
                "conflicting receipts",
            )?;
        }
    }
    let ready = exists(&active.join("ready"))?;
    if !exists(&work)? {
        require(!ready || receipt.is_some(), "missing plugin step")?;
        return Ok(receipt.unwrap_or_default());
    }
    let status = if let Some(result) = receipt {
        result
    } else if ready {
        let _work = directory(&work)?;
        let _ready = directory(&active.join("ready"))?;
        if committed(&work, &site.target(), plan)? {
            (true, false)
        } else {
            match wait.retry(|| roll_back(site, &work, plan, event)) {
                Ok(()) => (false, false),
                Err(e) if misfit(&e) => (false, true),
                Err(e) => return Err(e),
            }
        }
    } else {
        (false, false)
    };
    let root = history::reserve(&work, true)?;
    let mut copies = Copies::default();
    if exists(&active.join("created"))? {
        let _created = directory(&active.join("created"))?;
        copies.save(&work, &active, 0, receipt.is_some(), event)?;
    } else {
        require(fs::read_dir(&work)?.next().is_none(), "unclaimed work")?;
    }
    if receipt.is_none() {
        let name = match status {
            (true, _) => "saved",
            (_, true) => "aside",
            _ => "undone",
        };
        fs::create_dir(active.join(name))?;
        event("verified");
    }
    // All the copies are pinned through the last deletion. On interruption
    // recheck each remaining source against its copy before continuing.
    while let Some(file) = copies.sources.pop() {
        windows::discard(file)?;
        event("discarded");
    }
    windows::discard(root)?;
    event("cleared");
    Ok(status)
}

struct Copies {
    sources: Vec<File>,
    kept: Vec<File>,
    left: usize,
}

impl Default for Copies {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            kept: Vec::new(),
            left: disk::TOTAL
                .saturating_add(LIMIT)
                .saturating_mul(2)
                .saturating_add(512),
        }
    }
}

impl Copies {
    fn save(
        &mut self,
        from: &Path,
        to: &Path,
        depth: usize,
        sealed: bool,
        event: &impl Fn(&str),
    ) -> Result<()> {
        require(depth <= 17, "step too deep")?;
        for item in fs::read_dir(from)? {
            require(self.sources.len() < 8194, "step too large")?;
            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| bad("file name"))?;
            disk::name(&name)?;
            let dest = to.join(&name);
            let dir = item.file_type()?.is_dir();
            require(
                depth != 0 || dir && matches!(name.as_str(), "previous" | "next"),
                "foreign work",
            )?;
            let source = history::reserve(&item.path(), dir)?;
            if dir {
                if !exists(&dest)? && !sealed {
                    fs::create_dir(&dest)?;
                    event("copy-folder");
                }
                self.kept.push(directory(&dest)?);
                self.sources.push(source);
                self.save(&item.path(), &dest, depth.saturating_add(1), sealed, event)?;
            } else {
                let mut data = Vec::new();
                (&source)
                    .take((self.left as u64).saturating_add(1))
                    .read_to_end(&mut data)?;
                self.left = self
                    .left
                    .checked_sub(data.len())
                    .ok_or_else(|| bad("step size"))?;
                self.kept.push(checked_copy(&dest, &data, sealed, event)?);
                self.sources.push(source);
            }
        }
        Ok(())
    }
}

/// A cut while writing can leave a prefix, and a power cut its length with zeros where nothing was written yet. Go on
/// only from there, never truncate an unexpected file or follow a reparse point.
fn checked_copy(to: &Path, data: &[u8], sealed: bool, event: &impl Fn(&str)) -> Result<File> {
    let mut file = File::options()
        .read(true)
        .write(!sealed)
        .create(!sealed)
        .truncate(false)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(to)?;
    disk::ordinary(&file)?;
    let mut bytes = Vec::new();
    let limit = (data.len() as u64).saturating_add(1);
    (&file).take(limit).read_to_end(&mut bytes)?;
    if !sealed {
        let same = data.iter().zip(&bytes).take_while(|(a, b)| a == b).count();
        let (written, blank) = bytes.split_at(same);
        require(
            bytes.len() <= data.len() && blank.iter().all(|byte| *byte == 0),
            "copy changed",
        )?;
        file.seek(io::SeekFrom::Start(written.len() as u64))?;
        file.write_all(&data[written.len()..])?;
        file.sync_all()?;
        event("copied-file");
        file.rewind()?;
        bytes.clear();
        (&file).take(limit).read_to_end(&mut bytes)?;
    }
    require(bytes == data, "backup verification failed")?;
    Ok(file)
}
