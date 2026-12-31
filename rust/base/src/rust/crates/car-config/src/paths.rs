//! Files owned under one root. A purge requires the provenance marker and
//! rejects links, junctions and locations resolving outside the home.
//! Settings are read and written by car-policy.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use car_machine::compat::{LoadsError, loads};
use car_machine::json::Value;
use car_machine::pyval::Py;

use crate::winpath::{self, Env};
mod which;
pub use which::Which;
pub const ENV_HOME: &str = crate::names::ENV_HOME;
pub const ENV_CODEX_EXE: &str = crate::names::ENV_CODEX_EXE;
/// Provenance marker: uninstall deletes ONLY inside a directory this tool created.
pub use car_machine::pyfile::{OWNER_MARKER, OWNER_TEXT_ON_DISK};
pub const OWNER_TEXT: &str = crate::names::OWNER_TEXT;
const REPARSE_POINT: u32 = 0x400;

/// Static reason only; never includes file contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// What `ensure()` raised: its own refusal (`ConfigError`), or the `OSError` of a `mkdir` - FileExistsError where a file
/// has the folder's name (`config` a file), which stops it before `logs/` is made, as `directory.mkdir(parents=True,
/// exist_ok=True)` does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnsureError {
    Config(ConfigError),
    /// The exception's class (car-machine's `os_error_class`) and its text.
    Os {
        class: &'static str,
        message: String,
    },
}

impl EnsureError {
    /// The class the reference raises.
    pub fn class(&self) -> &'static str {
        match self {
            EnsureError::Config(_) => "ConfigError",
            EnsureError::Os { class, .. } => class,
        }
    }

    /// `str(exc)`, as near as the error says it.
    pub fn message(&self) -> String {
        match self {
            EnsureError::Config(refused) => refused.0.clone(),
            EnsureError::Os { message, .. } => message.clone(),
        }
    }
}

impl From<ConfigError> for EnsureError {
    fn from(refused: ConfigError) -> EnsureError {
        EnsureError::Config(refused)
    }
}

impl std::fmt::Display for EnsureError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for EnsureError {}

/// What the operating system is asked: where relative paths start, and whether a path past 260 characters
/// is taken without its `\\?\` prefix (the registry's LongPathsEnabled, which car-platform reads).
#[derive(Clone, Debug)]
pub struct Os {
    pub cwd: String,
    pub long_paths: bool,
    /// The link probe: `Path.is_symlink()` (see [`Links`]).
    pub links: Arc<dyn Links>,
}

/// The platform distinguishes symbolic links and junctions for the resolved path walk.
pub trait Links: Send + Sync + std::fmt::Debug {
    /// `Path(path).is_symlink()`.
    fn is_symlink(&self, path: &Path) -> bool;
    /// Whether `path` is a symbolic link or a junction (any name-surrogate reparse point): what `ensure()` refuses for
    /// an owned folder, F1 (AUDIT-v0628), where the reference asked only `is_symlink()`. A probe that cannot tell a
    /// junction from a folder answers as `is_symlink` does.
    fn is_name_surrogate(&self, path: &Path) -> bool {
        self.is_symlink(path)
    }
    /// `os.readlink(path)` for `Path.resolve()`'s walk (std reads the reparse data as CPython does).
    fn readlink(&self, path: &str) -> winpath::Readlink {
        winpath::os_readlink(path)
    }
    /// `nt._findfirstfile(path)`: the last component's real name. Only a probe of the platform can ask it; without one
    /// the walk splits the name off as written (the error a FindFirstFileW that fails would give).
    fn find_first_file(&self, path: &str) -> Result<String, i32> {
        let _ = path;
        Err(50)
    }
    /// Whether discovery leaves `path` out, as if it were not installed: this PC's installed Codex where the
    /// real-engine guard is on (car-platform's `realengine::refused`: the switch `CAR_NO_REAL_ENGINE`, or the probe's
    /// own crate's tests). A probe that does not know answers no.
    fn engine_refused(&self, path: &str) -> bool {
        let _ = path;
        false
    }
}

/// Whether discovery leaves `path` out (the probe's [`Links::engine_refused`]).
pub fn engine_refused(os: &Os, path: &str) -> bool {
    os.links.engine_refused(path)
}

/// The questions `Path.resolve()` asks, through this `Os`: the final path by std, links and real names by the probe.
struct Asked<'a>(&'a Os);

impl winpath::NtOs for Asked<'_> {
    fn final_path(&self, path: &str) -> Result<String, i32> {
        winpath::os_final_path(path)
    }
    fn readlink(&self, path: &str) -> winpath::Readlink {
        self.0.links.readlink(path)
    }
    fn is_symlink(&self, path: &str) -> bool {
        self.0.links.is_symlink(Path::new(path))
    }
    fn find_first_file(&self, path: &str) -> Result<String, i32> {
        self.0.links.find_first_file(path)
    }
    fn long_paths(&self) -> bool {
        self.0.long_paths
    }
}

impl Os {
    /// This process's working directory, and long paths and the link probe as the caller says.
    pub fn here(long_paths: bool, links: Arc<dyn Links>) -> Os {
        Os {
            cwd: std::env::current_dir()
                .map(|found| found.to_string_lossy().into_owned())
                .unwrap_or_default(),
            long_paths,
            links,
        }
    }

    /// `Path(p).resolve()`: the path made absolute and real as far as it exists; `Err` is the Windows error number.
    pub fn resolve(&self, path: &str) -> Result<String, i32> {
        let normal = winpath::path_str(path);
        winpath::realpath_os(&normal, &self.cwd, &Asked(self))
    }
}

/// `is_link(path)`: whether `path` is a symbolic link or any other reparse point - an NTFS junction above all.
pub fn is_link(path: &str) -> bool {
    link_attributes(Path::new(path))
}

#[cfg(windows)]
fn link_attributes(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    fs::symlink_metadata(path).is_ok_and(|found| found.file_attributes() & REPARSE_POINT != 0)
}

#[cfg(not(windows))]
fn link_attributes(path: &Path) -> bool {
    let _ = REPARSE_POINT;
    fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
}

fn is_dir(path: &str) -> bool {
    Path::new(path).is_dir()
}

fn is_file(path: &str) -> bool {
    Path::new(path).is_file()
}

/// `a / b` as pathlib writes it.
fn child(parent: &str, name: &str) -> String {
    winpath::path_str(&winpath::join(parent, name))
}

/// The key `sorted()` orders paths by: their components, lower-cased.
fn order_key(path: &str) -> Vec<String> {
    let (drive, root, tail) = winpath::parse(path);
    let mut key = vec![format!("{drive}{root}").to_lowercase()];
    key.extend(tail.iter().map(|part| part.to_lowercase()));
    key
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort_by_key(|path| order_key(path));
    paths
}

// The two store writers and Restore defaults use YYYYMMDDTHHMMSSZ in UTC.
fn utc_stamp(stamp: &str) -> bool {
    if stamp.len() != 16
        || !stamp.bytes().enumerate().all(|(i, b)| match i {
            8 => b == b'T',
            15 => b == b'Z',
            _ => b.is_ascii_digit(),
        })
    {
        return false;
    }
    let year = stamp[..4].parse::<u32>().unwrap();
    let days = match &stamp[4..6] {
        "02" if year.is_multiple_of(400)
            || (year.is_multiple_of(4) && !year.is_multiple_of(100)) =>
        {
            "29"
        }
        "02" => "28",
        "04" | "06" | "09" | "11" => "30",
        "01" | "03" | "05" | "07" | "08" | "10" | "12" => "31",
        _ => return false,
    };
    year != 0
        && &stamp[6..8] >= "01"
        && &stamp[6..8] <= days
        && &stamp[9..11] < "24"
        && &stamp[11..13] < "60"
        && &stamp[13..15] < "60"
}

fn backup(name: &str) -> bool {
    let Some((version, stamp)) = name
        .strip_prefix("state.v")
        .and_then(|s| s.strip_suffix(".sqlite"))
        .and_then(|s| s.split_once("-backup-"))
    else {
        return false;
    };
    // car-store session migrates 1..5, downgrade also copies the folder writer's 6.
    matches!(version, "1" | "2" | "3" | "4" | "5" | "6") && utc_stamp(stamp)
}

fn pid(s: &str) -> bool {
    !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok()
}

pub fn settings_backup(part: &str) -> bool {
    match part.split_once('-') {
        Some((stamp, n)) => utc_stamp(stamp) && n.len() <= 2 && pid(n),
        None => utc_stamp(part),
    }
}

mod extra;

fn temporary_or_aside(name: &str, prefix: &str, suffix: &str) -> bool {
    let part = name
        .strip_prefix(prefix)
        .and_then(|s| s.strip_suffix(suffix));
    let Some(part) = part else { return false };
    // Python mkstemp and its Rust equivalents use eight characters from this alphabet.
    let random = |s: &str| {
        s.len() == 8
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    match prefix {
        crate::names::ASIDE => settings_backup(part),
        crate::names::EDITION_LEFT_PREFIX
        | crate::names::SPLIT_CHAINS_PREFIX
        | crate::names::LAYOUT_PREFIX => pid(part),
        crate::names::POWER_ACTION_PREFIX if pid(part) => true, // as every purge since v0.6.12 took it
        crate::names::FAILURE_SEEN_PREFIX
        | crate::names::POWER_ACTION_PREFIX
        | crate::names::ONCE_PREFIX => random(part),
        _ => part.strip_suffix(".json").is_some_and(|stem| {
            if random(stem) {
                return true;
            }
            // car-codex compat/files.rs concatenates process id and decimal u64 counter.
            matches!(
                prefix,
                crate::names::COMPATIBILITY_PREFIX
                    | crate::names::CACHE_PREFIX
                    | crate::names::SELF_CHECK_PREFIX
            ) && stem.len() <= 30
                && stem.bytes().all(|b| b.is_ascii_digit())
                && (1..stem.len().min(11)).any(|i| {
                    let (process, counter) = stem.split_at(i);
                    pid(process)
                        && (counter == "0" || !counter.starts_with('0'))
                        && counter.parse::<u64>().is_ok()
                })
        }),
    }
}

fn base_name(path: &str) -> String {
    winpath::parse(path).2.last().cloned().unwrap_or_default()
}

/// The entries of a directory, as full paths (unsorted); `Err` where it cannot be listed.
fn entries(directory: &str) -> Result<Vec<String>, std::io::Error> {
    let mut found = Vec::new();
    for each in fs::read_dir(directory)? {
        found.push(child(directory, &each?.file_name().to_string_lossy()));
    }
    Ok(found)
}
/// All files this tool owns live under one root (default: the project directory).
#[derive(Clone, Debug)]
pub struct Paths {
    pub home: String,
    pub state_dir: String,
    pub logs_dir: String,
    pub settings_file: String,
    /// The Compatibility Registry's two files, both content-free.
    pub compat_report_file: String,
    pub compat_cache_file: String,
    pub failure_seen_file: String,
    pub status_file: String,
    pub self_check_file: String,
    pub split_chains_file: String,
    pub codex_layout_file: String,
    pub power_action_file: String,
    pub once_words_file: String,
    pub edition_left_file: String,
    /// The advanced edition's own state, named here only so a purge can take it.
    pub advanced_dir: String,
    pub accounts_dir: String,
    pub log_file: String,
    pub error_log: String,
    pub codex_start_log: String,
    pub entry_script: String,
    pub icon_file: String,
    os: Os,
}
impl Paths {
    /// The installation these paths were made for (the folder that holds `src`).
    pub fn project_root(&self) -> Option<&std::path::Path> {
        std::path::Path::new(&self.entry_script).parent()?.parent()
    }

    /// `Paths(home)`: `home`, else `CODEX_AUTO_RESUME_HOME`, else the project root; expanded and resolved. `Err` names
    /// the exception the Python raises (`RuntimeError` for a home it cannot expand, `OSError` for a path the system
    /// refuses to resolve).
    pub fn new(
        home: Option<&str>,
        project_root: &str,
        env: Env,
        os: Os,
    ) -> Result<Paths, &'static str> {
        let root = home
            .filter(|each| !each.is_empty())
            .map(str::to_owned)
            .or_else(|| env(ENV_HOME).filter(|each| !each.is_empty()))
            .unwrap_or_else(|| project_root.to_owned());
        let expanded = winpath::expanduser(&root, env)?;
        let home = os.resolve(&expanded).map_err(|_| "OSError")?;
        let home = winpath::path_str(&home);
        let under = |folder: &str, name: &str| child(folder, name);
        let state_dir = under(&home, crate::names::STATE_DIR);
        let logs_dir = under(&home, crate::names::LOGS_DIR);
        Ok(Paths {
            settings_file: under(&state_dir, crate::names::SETTINGS_FILE),
            compat_report_file: under(&state_dir, crate::names::COMPATIBILITY),
            compat_cache_file: under(&state_dir, crate::names::CACHE),
            failure_seen_file: under(&state_dir, crate::names::FAILURE_SEEN),
            status_file: under(&state_dir, crate::names::STATUS),
            self_check_file: under(&state_dir, crate::names::SELF_CHECK),
            split_chains_file: under(&state_dir, crate::names::SPLIT_CHAINS),
            codex_layout_file: under(&state_dir, crate::names::LAYOUT_FILE),
            power_action_file: under(&state_dir, crate::names::POWER_ACTION),
            once_words_file: under(&state_dir, crate::names::ONCE),
            edition_left_file: under(&state_dir, crate::names::EDITION_LEFT),
            advanced_dir: under(&state_dir, crate::names::ADVANCED_DIR),
            accounts_dir: under(&home, crate::names::ACCOUNTS_DIR),
            log_file: under(&logs_dir, crate::names::LOG),
            error_log: under(&logs_dir, crate::names::ERRORS),
            codex_start_log: under(&logs_dir, crate::names::START_LOG),
            entry_script: child(&child(project_root, "src"), crate::names::ENTRY),
            icon_file: under(&home, crate::names::ICON),
            state_dir,
            logs_dir,
            home,
            os,
        })
    }

    /// `Path(path).is_symlink()`.
    fn is_symlink(&self, path: &str) -> bool {
        self.os.links.is_symlink(Path::new(path))
    }

    /// A symbolic link or a junction ([`Links::is_name_surrogate`]).
    pub fn is_name_surrogate(&self, path: &str) -> bool {
        self.os.links.is_name_surrogate(Path::new(path))
    }

    fn resolved(&self, path: &str) -> Result<String, i32> {
        self.os.resolve(path)
    }

    /// A file itself, not a link to one, in home.
    pub fn plain(&self, path: &str) -> bool {
        is_file(path) && !self.is_name_surrogate(path) && self.confined(path)
    }

    /// `confined(path)`: true only if, after resolving ALL reparse points, the path stays in home.
    pub fn confined(&self, path: &str) -> bool {
        match self.resolved(path) {
            Ok(found) => {
                winpath::same_path(&found, &self.home)
                    || winpath::is_relative_to(&found, &self.home)
            }
            Err(_) => false,
        }
    }

    /// Mark config before creating logs. A settings edit needs only the first step.
    pub fn ensure(&self) -> Result<(), EnsureError> {
        self.ensure_state()?;
        self.ensure_directory(&self.logs_dir)
    }

    pub fn ensure_state(&self) -> Result<(), EnsureError> {
        self.ensure_directory(&self.state_dir)
    }

    fn ensure_directory(&self, directory: &str) -> Result<(), EnsureError> {
        if self.is_name_surrogate(directory)
            || self.is_name_surrogate(&self.home)
            || !self.confined(directory)
        {
            return Err(ConfigError(
                "Owned directory is a link/junction escaping the home; refusing".into(),
            )
            .into());
        }
        if let Err(error) = fs::create_dir_all(directory) {
            return Err(EnsureError::Os {
                class: car_machine::pyfile::os_error_class(&error),
                message: error.to_string(),
            });
        }
        if !self.confined(directory) {
            return Err(ConfigError(
                "Owned directory escapes the configured home; refusing".into(),
            )
            .into());
        }
        car_machine::pyfile::mark(Path::new(directory)).map_err(|error| EnsureError::Os {
            class: car_machine::pyfile::os_error_class(&error),
            message: error.to_string(),
        })?;
        Ok(())
    }

    /// `owns(directory)`: uninstall may only delete inside a directory carrying our provenance marker; never one
    /// that is a link or a junction.
    pub fn owns(&self, directory: &str) -> bool {
        let marker = child(directory, OWNER_MARKER);
        is_dir(directory)
            && !self.is_name_surrogate(directory)
            && self.confined(directory)
            && self.plain(&marker)
    }

    /// `claim_home()`: mark the installation root as ours. Called when the program files are put there.
    pub fn claim_home(&self) -> bool {
        if self.is_name_surrogate(&self.home) || !self.confined(&self.home) {
            return false;
        }
        if fs::create_dir_all(&self.home).is_err() {
            return false;
        }
        car_machine::pyfile::mark(Path::new(&self.home)).is_ok()
    }

    /// `owns_home()`: whether this installation root is one we created: its marker, `config/`'s marker, or a
    /// `runtime.json` that names this very home. `Err("RecursionError")` where `runtime.json` is nested past what
    /// `json.loads` reads: the reference's `except (OSError, ValueError, AttributeError)` does not take it, so it
    /// leaves `owns_home` (portfixc, AUDIT-v0628 88).
    pub fn owns_home(&self) -> Py<bool> {
        if self.is_symlink(&self.home) || !is_dir(&self.home) || !self.confined(&self.home) {
            return Ok(false);
        }
        if self.owns(&self.home) || self.owns(&self.state_dir) {
            return Ok(true);
        }
        let record = child(&self.home, crate::names::RUNTIME);
        if !is_file(&record) || self.is_symlink(&record) || !self.confined(&record) {
            return Ok(false);
        }
        let Ok(raw) = car_machine::pyfile::read(&record) else {
            return Ok(false);
        };
        let Ok(text) = String::from_utf8(raw) else {
            return Ok(false);
        };
        // json.loads, which takes NaN, Infinity, a lone surrogate escape and deep nesting (review 4, S1).
        let parsed = loads(&text.replace("\r\n", "\n"));
        let document = match &parsed {
            Ok(Value::Object(document)) => document,
            Err(LoadsError::Recursion) => return Err("RecursionError"),
            _ => return Ok(false),
        };
        let Some(Value::Str(declared)) = document.get("home") else {
            return Ok(false);
        };
        let Some(declared) = declared.as_str().filter(|each| !each.is_empty()) else {
            return Ok(false);
        };
        let env = |_: &str| -> Option<String> { None };
        Ok(winpath::expanduser(declared, &env).is_ok_and(|expanded| {
            self.resolved(&expanded)
                .is_ok_and(|found| winpath::same_path(&found, &self.home))
        }))
    }

    /// `owned_state_files()`: owned files that uninstall may remove.
    pub fn owned_state_files(&self) -> Vec<String> {
        if !self.owns(&self.state_dir) {
            return Vec::new();
        }
        let names = [
            crate::names::DATABASE,
            crate::names::DB_JOURNAL,
            crate::names::DB_WAL,
            crate::names::DB_SHM,
            crate::names::SETTINGS_FILE,
            crate::names::COMPATIBILITY,
            crate::names::CACHE,
            crate::names::FAILURE_SEEN,
            crate::names::STATUS,
            crate::names::POWER_ACTION,
            crate::names::SPLIT_CHAINS,
            crate::names::ONCE,
            crate::names::EDITION_LEFT,
            crate::names::LAYOUT_FILE,
            crate::names::SELF_CHECK,
        ];
        let mut files = Vec::from(names.map(|name| child(&self.state_dir, name)));
        let listing = entries(&self.state_dir).unwrap_or_default();
        for (prefix, suffix) in [
            (crate::names::SETTINGS_FILE_PREFIX, ".tmp"),
            (crate::names::COMPATIBILITY_PREFIX, ".tmp"),
            (crate::names::CACHE_PREFIX, ".tmp"),
            (crate::names::FAILURE_SEEN_PREFIX, ".tmp"),
            (crate::names::STATUS_PREFIX, ".tmp"),
            (crate::names::POWER_ACTION_PREFIX, ".tmp"),
            (crate::names::SPLIT_CHAINS_PREFIX, ".tmp"),
            (crate::names::ONCE_PREFIX, ".tmp"),
            (crate::names::EDITION_LEFT_PREFIX, ".tmp"),
            (crate::names::LAYOUT_PREFIX, ".tmp"),
            (crate::names::SELF_CHECK_PREFIX, ".tmp"),
            (crate::names::ASIDE, ".json"),
        ] {
            let matching = listing
                .iter()
                .filter(|path| {
                    temporary_or_aside(&base_name(path), prefix, suffix) && self.plain(path)
                })
                .cloned()
                .collect();
            files.extend(sorted(matching));
        }
        let extra = listing
            .into_iter()
            .filter(|path| {
                let name = base_name(path);
                let pid_file = [
                    (crate::names::REOPEN, ".txt"),
                    (crate::names::UNSAVED, ".txt"),
                    (crate::names::STRINGS_CACHE_PREFIX, ".tmp"),
                    (crate::names::WORDS_CACHE_PREFIX, ".tmp"),
                ]
                .iter()
                .any(|(prefix, suffix)| extra::with_pid(&name, prefix, suffix));
                (matches!(
                    name.as_str(),
                    crate::names::COMPAT_ADV
                        | crate::names::COMPAT_DOWNLOAD
                        | crate::names::SIGN_IN_LEFT
                        | crate::names::DASHBOARD_PLACE
                        | crate::names::DASHBOARD_PLACE_TEMP
                        | crate::names::STRINGS_CACHE
                        | crate::names::WORDS_CACHE
                ) || (name == "compatibility.json.unavailable"
                    && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0))
                    || backup(&name)
                    || pid_file
                    || extra::owned(&name))
                    && self.plain(path)
            })
            .collect();
        files.extend(sorted(extra));
        files.extend(self.owned_advanced_files());
        files.push(child(&self.state_dir, OWNER_MARKER));
        files
    }

    /// `owned_advanced_files()`: what a purge takes from `advanced_dir`: every file directly in it, its marker last,
    /// and only while that marker is there.
    pub fn owned_advanced_files(&self) -> Vec<String> {
        let directory = &self.advanced_dir;
        if is_link(directory) || !self.owns(directory) {
            return Vec::new();
        }
        let Ok(listing) = entries(directory) else {
            return Vec::new();
        };
        let mut found: Vec<String> = sorted(listing)
            .into_iter()
            .filter(|path| base_name(path) != OWNER_MARKER && self.plain(path))
            .collect();
        found.push(child(directory, OWNER_MARKER));
        found
    }

    /// `owned_account_files()`: what a purge takes from `accounts_dir`: every file in it and in the folders below it, its
    /// marker last, and only while that marker is there. Nothing that is a link or resolves outside the home.
    pub fn owned_account_files(&self) -> Vec<String> {
        let directory = &self.accounts_dir;
        if is_link(directory) || !self.owns(directory) {
            return Vec::new();
        }
        let mut found = Vec::new();
        self.walk(directory, directory, 0, &mut found);
        found.push(child(directory, OWNER_MARKER));
        found
    }

    fn walk(&self, root: &str, folder: &str, depth: usize, found: &mut Vec<String>) {
        let Ok(listing) = entries(folder) else {
            return;
        };
        for path in sorted(listing) {
            if is_link(&path)
                || !self.confined(&path)
                || (base_name(&path) == OWNER_MARKER && winpath::same_path(folder, root))
            {
                continue;
            }
            if is_dir(&path) && depth < 8 {
                self.walk(root, &path, depth + 1, found);
            } else if is_file(&path) {
                found.push(path);
            }
        }
    }

    /// `owned_account_dirs()`: the folders a purge empties under `accounts_dir`, deepest first and that folder last. The
    /// order among folders of one depth is the Python's set order, which is not defined; here it is sorted.
    pub fn owned_account_dirs(&self) -> Vec<String> {
        let files = self.owned_account_files();
        if files.is_empty() {
            return Vec::new();
        }
        let parents: BTreeSet<String> = files
            .iter()
            .map(|file| winpath::split(file).0)
            .map(|parent| winpath::path_str(&parent))
            .collect();
        let mut folders: Vec<String> = parents.into_iter().collect();
        folders.sort_by_key(|folder| std::cmp::Reverse(winpath::parse(folder).2.len() + 2));
        let mut kept: Vec<String> = folders
            .into_iter()
            .filter(|folder| !winpath::same_path(folder, &self.accounts_dir))
            .collect();
        kept.push(self.accounts_dir.clone());
        kept
    }

    /// `owned_log_files()`: the log files and their rotations, the logs folder's marker last.
    pub fn owned_log_files(&self) -> Vec<String> {
        if !self.owns(&self.logs_dir) {
            return Vec::new();
        }
        let mut found = Vec::new();
        let listing = entries(&self.logs_dir).unwrap_or_default();
        for path in sorted(listing) {
            if log_name(&base_name(&path)) && self.plain(&path) {
                found.push(path);
            }
        }
        found.push(child(&self.logs_dir, OWNER_MARKER));
        found
    }
}

/// `(auto-resume|errors)\.log(\.\d+)?` (v0.6.28: `numbers` too) fullmatched, `\d` being any script's decimal digit.
fn log_name(name: &str) -> bool {
    for stem in [
        crate::names::LOG,
        crate::names::ERRORS,
        crate::names::NUMBERS,
    ] {
        if let Some(rest) = name.strip_prefix(stem) {
            if rest.is_empty() {
                return true;
            }
            if let Some(digits) = rest.strip_prefix('.') {
                return !digits.is_empty() && digits.chars().all(car_machine::pytext::is_digit);
            }
        }
    }
    false
}

/// `installed_home()`: the runtime home of an installed copy: the directory above `app/`, or none for a checkout.
pub fn installed_home(project_root: &str) -> Option<String> {
    let (head, name) = winpath::split(project_root);
    (name == crate::names::APP_DIR).then(|| winpath::path_str(&head))
}

#[cfg(test)]
mod tests;
