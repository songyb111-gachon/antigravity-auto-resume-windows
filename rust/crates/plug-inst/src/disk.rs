use super::*;
use std::io::{Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Prefix};

const POINT: u32 = 0x00200000;
pub const LIMIT: usize = 1024 * 1024;
pub const TOTAL: usize = 64 * LIMIT;

pub fn name(part: &str) -> Result<()> {
    component(part, false)
}

fn component(part: &str, short: bool) -> Result<()> {
    let stem = part
        .split('.')
        .next()
        .ok_or_else(|| bad("empty name"))?
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(
        stem.as_str(),
        "NUL" | "CON" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|s| {
            matches!(
                s,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    require(
        !part.is_empty()
            && !device
            && !part.ends_with(['.', ' '])
            && part.encode_utf16().count() <= 255
            && !part
                .chars()
                .any(|c| c < ' ' || "\\/:*?\"<>|".contains(c) || (!short && c == '~')),
        "unsafe component",
    )
}

pub fn relative(path: &str) -> Result<()> {
    require(
        path.len() < 2048 && path.split('/').count() <= 16,
        "path too long",
    )?;
    path.split('/').try_for_each(name)
}

pub fn absolute(p: &Path) -> Result<()> {
    validate(p, false)
}

fn validate(p: &Path, short: bool) -> Result<()> {
    let s = text(p)?;
    require(
        p.is_absolute()
            && s.len() <= 4096
            && !s.contains('/')
            && matches!(p.components().next(), Some(Component::Prefix(x))
        if matches!(x.kind(), Prefix::Disk(_))),
        "expected absolute local path",
    )?;
    let rest = s.get(3..).ok_or_else(|| bad("short path"))?;
    require(rest.split('\\').count() <= 48, "root too deep")?;
    rest.split('\\').try_for_each(|part| component(part, short))
}

pub fn directory(path: &Path) -> Result<File> {
    // Open the component itself and deny delete sharing until children are closed.
    let f = File::options()
        .access_mode(0x80)
        .share_mode(3)
        .custom_flags(POINT | 0x02000000)
        .open(path)?;
    require(
        f.metadata()?.file_attributes() & 0x410 == 0x10,
        "unsafe directory",
    )?;
    Ok(f)
}

pub fn pin(path: &Path) -> Result<Vec<File>> {
    absolute(path)?;
    pin_components(path)
}

pub(super) fn comparison_pins(path: &Path) -> Result<Vec<File>> {
    validate(path, true)?;
    windows::local_drive(path)?;
    pin_components(path)
}

fn pin_components(path: &Path) -> Result<Vec<File>> {
    let mut held = vec![];
    for part in path
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .skip(1)
    {
        held.push(directory(part)?);
    }
    Ok(held)
}

pub fn exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            require(m.file_attributes() & 0x400 == 0, "reparse point")?;
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(crate) fn ordinary(file: &File) -> Result<()> {
    require(
        file.metadata()?.file_attributes() & 0x410 == 0,
        "unsafe file",
    )?;
    windows::single(file)
}

/// A bounded list of plain paths for Restart Manager, without reading any content.
pub fn inventory(root: &Path, limit: usize) -> Result<Vec<PathBuf>> {
    fn visit(dir: &Path, depth: usize, left: &mut usize, paths: &mut Vec<PathBuf>) -> Result<()> {
        require(depth <= 48, "inventory too deep")?;
        let _pin = directory(dir)?;
        for entry in fs::read_dir(dir)? {
            *left = left.checked_sub(1).ok_or_else(|| bad("inventory limit"))?;
            let entry = entry?;
            let path = entry.path();
            text(&path)?;
            require(exists(&path)?, "entry vanished")?;
            if entry.file_type()?.is_dir() {
                visit(&path, depth.saturating_add(1), left, paths)?;
            } else {
                paths.push(path);
            }
        }
        Ok(())
    }
    absolute(root)?;
    windows::local_drive(root)?;
    let _pins = match pin(root) {
        Ok(held) => held,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut files = Vec::new();
    visit(root, 0, &mut limit.min(65536), &mut files)?;
    Ok(files)
}

pub fn lock(path: &Path) -> Result<File> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(POINT)
        .open(path)
        .map_err(|e| match e.raw_os_error() {
            Some(32) => fault(Cause::Busy, "another setup is at work".into()),
            _ => e,
        })?;
    ordinary(&file)?;
    require(file.metadata()?.len() == 0, "foreign lock")?;
    Ok(file)
}

pub fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let f = File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(POINT)
        .open(path)?;
    ordinary(&f)?;
    let mut bytes = Vec::new();
    f.take((max as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    require(bytes.len() <= max, "file too large")?;
    Ok(bytes)
}

pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut f = File::options()
        .create_new(true)
        .write(true)
        .share_mode(0)
        .custom_flags(POINT)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

pub fn put(base: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    relative(rel)?;
    let mut path = base.to_owned();
    let mut held = vec![];
    let mut parts = rel.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        if parts.peek().is_none() {
            return write(&path, bytes);
        }
        if !exists(&path)? {
            fs::create_dir(&path)?;
        }
        held.push(directory(&path)?);
    }
    Err(bad("empty file name"))
}
