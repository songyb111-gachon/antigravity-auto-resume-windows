//! Python's `tempfile.gettempdir` and `mkdtemp`, as advtemp ported them: the scratch folder's candidates.

use super::*;

/// What the environment says, by name (a seam: tests hand a table, the product hands `std::env::var_os`).
pub type Vars<'a> = &'a dyn Fn(&str) -> Option<std::ffi::OsString>;

/// Python's `TMP_MAX`: how many random names one folder is tried with.
const TMP_MAX: u32 = 10_000;

/// `os.path.expanduser(r"~\AppData\Local\Temp")` on Windows: USERPROFILE (even where empty), else HOMEDRIVE + HOMEPATH,
/// else the text unchanged.
fn profile_temp(var: Vars<'_>) -> std::ffi::OsString {
    let tail = r"\AppData\Local\Temp";
    let home = if let Some(profile) = var("USERPROFILE") {
        profile
    } else if let Some(path) = var("HOMEPATH") {
        let mut whole = var("HOMEDRIVE").unwrap_or_default();
        let sep = |c: char| c == '\\' || c == '/';
        let (drive, rest) = (whole.to_string_lossy().into_owned(), path.to_string_lossy());
        if rest.starts_with(sep) || drive.is_empty() || drive.ends_with(sep) {
            whole.push(&*rest);
        } else {
            whole.push(r"\");
            whole.push(&*rest);
        }
        whole
    } else {
        return std::ffi::OsString::from(format!("~{tail}"));
    };
    let mut whole = home;
    whole.push(tail);
    whole
}

/// The candidates `tempfile.gettempdir()` tries (`_candidate_tempdir_list`, Windows), in its order: TMPDIR, TEMP, TMP
/// (an empty one skipped), the profile's `AppData\Local\Temp`, `%SYSTEMROOT%\Temp` (left as written where unset, as
/// `ntpath.expandvars` does), `c:\temp`, `c:\tmp`, `\temp`, `\tmp`, and the working folder (`.` where there is none).
pub fn tempdir_candidates(var: Vars<'_>, cwd: Option<PathBuf>) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = ["TMPDIR", "TEMP", "TMP"]
        .iter()
        .filter_map(|name| var(name))
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .collect();
    found.push(PathBuf::from(profile_temp(var)));
    found.push(match var("SYSTEMROOT") {
        Some(mut root) => {
            root.push(r"\Temp");
            PathBuf::from(root)
        }
        None => PathBuf::from(r"%SYSTEMROOT%\Temp"),
    });
    found.extend(
        [r"c:\temp", r"c:\tmp", r"\temp", r"\tmp"]
            .iter()
            .map(PathBuf::from),
    );
    found.push(cwd.unwrap_or_else(|| PathBuf::from(".")));
    found
}

/// A folder's probe (`_get_default_tempdir`): a file made new in it, written and removed. A name that is taken, or one
/// Windows refuses for a folder of that name, is tried again with another (up to `TMP_MAX`); any other failure ends the
/// folder.
fn takes_a_file(dir: &Path) -> bool {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for _ in 0..TMP_MAX {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let count = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let path = dir.join(format!("tmp{:x}{:x}{count:x}", std::process::id(), stamp));
        let tried = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| {
                use std::io::Write;
                let wrote = file.write_all(b"blat");
                drop(file);
                let removed = std::fs::remove_file(&path);
                wrote.and(removed)
            });
        match tried {
            Ok(()) => return true,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied && dir.is_dir() => {}
            Err(_) => return false,
        }
    }
    false
}

/// `tempfile.gettempdir()` over `var` and `cwd`, not remembered: the first candidate that takes a file, made absolute
/// (`os.path.abspath`; `.` as it is), else `FileNotFoundError`'s kind.
pub fn gettempdir_in(var: Vars<'_>, cwd: Option<PathBuf>) -> std::io::Result<PathBuf> {
    let listed = tempdir_candidates(var, cwd);
    for each in &listed {
        let dir = if each == Path::new(".") {
            each.clone()
        } else {
            // `ntpath.abspath`: normalised first, so a trailing separator is gone (the root's stays).
            let whole = std::path::absolute(each).unwrap_or_else(|_| each.clone());
            whole.components().collect()
        };
        if takes_a_file(&dir) {
            return Ok(dir);
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("No usable temporary directory found in {listed:?}"),
    ))
}

/// `tempfile.gettempdir()`: the first answer is kept for the process, as Python's module keeps `tempdir` (a failure is
/// not kept: the next call looks again).
pub fn gettempdir() -> std::io::Result<PathBuf> {
    static FOUND: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(found) = FOUND.get() {
        return Ok(found.clone());
    }
    let found = gettempdir_in(&|name| std::env::var_os(name), std::env::current_dir().ok())?;
    Ok(FOUND.get_or_init(|| found).clone())
}

/// `tempfile.mkdtemp(prefix=prefix)`: a new folder in the folder `gettempdir` names.
pub fn mkdtemp(prefix: &str) -> std::io::Result<PathBuf> {
    let root = gettempdir()?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let count = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let name = format!("{prefix}{:x}{:x}{count:x}", std::process::id(), stamp);
        let path = root.join(name);
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}
