//! Windows plugin publication. Supply local, existing, non-overlapping roots.
//! The caller supplies the complete, rendered and trusted release and any consent.
//! Keep the same private state directory across versions. No app is launched.
mod disk;
pub use disk::inventory;
pub use package::version;
pub use transaction::setup::{Review, plain_file, same_directory};
mod package;
mod settings;
mod transaction;
mod windows;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Result},
    path::{Path, PathBuf},
};
pub use windows::creation_time;

/// Keep every directory and the one plain executable in place through CreateProcess.
pub fn pin_program(path: &Path) -> Result<Vec<File>> {
    use std::os::windows::fs::OpenOptionsExt;
    disk::absolute(path)?;
    windows::local_drive(path)?;
    let mut held = disk::pin(path.parent().ok_or_else(|| bad("missing parent"))?)?;
    let file = File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)?;
    disk::ordinary(&file)?;
    held.push(file);
    Ok(held)
}

/// Remove `target` only when it is an empty plain directory and none of `parents` or `target`
/// is a reparse point. Returns `Ok(true)` if removed, `Ok(false)` if any path was missing.
pub fn remove_empty_dir(parents: &[&Path], target: &Path) -> Result<bool> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let mut pinned = Vec::with_capacity(parents.len());
    for parent in parents {
        match disk::directory(parent) {
            Ok(dir) => pinned.push(dir),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        }
    }
    let file = match File::options()
        .access_mode(0x10080) // DELETE | FILE_READ_ATTRIBUTES
        .share_mode(3)
        .custom_flags(0x02200000) // OPEN_REPARSE_POINT | BACKUP_SEMANTICS
        .open(target)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    require(
        file.metadata()?.file_attributes() & 0x410 == 0x10,
        "unsafe directory",
    )?;
    windows::discard(file)?;
    drop(pinned);
    Ok(true)
}

#[derive(Clone, Copy, Debug)]
pub enum Product {
    Antigravity,
    #[cfg(not(aar_standard_release))]
    Claude,
    #[cfg(not(aar_standard_release))]
    Codex,
}

struct Spec {
    folder: &'static str,
    id: &'static str,
    descriptor: &'static str,
    required: &'static [&'static str],
    #[cfg(not(aar_standard_release))]
    market: Option<(&'static str, &'static str)>,
    setting: Option<&'static str>,
    helper: &'static str,
}

impl Product {
    fn spec(self) -> Spec {
        match self {
            Self::Antigravity => Spec {
                folder: "antigravity-auto-resume",
                id: "antigravity-auto-resume",
                descriptor: "plugin.json",
                #[cfg(not(aar_standard_release))]
                market: None,
                setting: None,
                required: &[
                    "hooks.json",
                    "scripts/on_stop.exe",
                    "sidecars/relay/sidecar.json",
                    "sidecars/relay/relay.exe",
                    "mcp_config.json",
                    "mcp/run_mcp.exe",
                    "skills/antigravity-auto-resume/SKILL.md",
                ],
                helper: "antigravity-auto-resume.exe",
            },
            #[cfg(not(aar_standard_release))]
            Self::Claude => Spec {
                folder: "claude-plugin",
                id: "auto-resume-relay",
                descriptor: "plugins/auto-resume-relay/.claude-plugin/plugin.json",
                market: Some((".claude-plugin/marketplace.json", "auto-resume")),
                required: &[
                    "plugins/auto-resume-relay/hooks/hooks.json",
                    "plugins/auto-resume-relay/hooks/register.js",
                ],
                setting: Some("auto-resume-relay@auto-resume"),
                helper: "claude-auto-resume.exe",
            },
            #[cfg(not(aar_standard_release))]
            Self::Codex => Spec {
                folder: "codex-auto-resume",
                id: "codex-auto-resume",
                descriptor: ".codex-plugin/plugin.json",
                market: Some((
                    ".agents/plugins/marketplace.json",
                    "codex-auto-resume-windows",
                )),
                required: &["scripts/bootstrap.ps1"],
                setting: None,
                helper: "codex-auto-resume.exe",
            },
        }
    }
}

pub type Payload = BTreeMap<String, Vec<u8>>;

/// Relative file names and lowercase SHA-256 of one published Python plugin,
/// with its commands rendered for this installation and edition.
pub type Original = BTreeMap<String, String>;

pub enum Action<'a> {
    Install { files: &'a Payload, force: bool },
    Uninstall,
}

/// An identity from a trusted launch record. Only the product's own unchanged
/// helper inside its published tree is eligible.
#[derive(Clone, Copy)]
pub struct Helper {
    pub pid: u32,
    pub created: u64,
}

pub struct Site {
    pub product: Product,
    /// Antigravity config\plugins, Claude product app, or local Codex marketplace parent.
    pub parent: PathBuf,
    /// Dedicated private directory. Antigravity can publish across drives.
    pub state: PathBuf,
    /// Explicit user settings.json for Claude only.
    pub settings: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// An unfinished step of an earlier run that this one found, where it is now.
    pub recovered: Option<PathBuf>,
    /// The finished step, with the replaced or removed plugin in it.
    pub archive: Option<PathBuf>,
    /// The person's changed files that this run, or the unfinished one before it, took away with the old plugin.
    /// A dot denotes the whole tree when the original index is unavailable.
    pub changed: Vec<String>,
    pub settings_copy: Option<PathBuf>,
    /// Copies left in the state folder that somebody should know of: an unfinished step that no longer fitted and was
    /// set aside, one with a person's changed file, one that a program holds.
    pub kept: Vec<PathBuf>,
}

impl Site {
    pub fn target(&self) -> PathBuf {
        self.parent.join(self.product.spec().folder)
    }

    pub fn apply(&self, action: Action<'_>, helper: Option<Helper>) -> Result<Outcome> {
        self.observe(action, helper, |_| {})
    }

    /// Like apply, accepting exact copies of the supplied Antigravity releases.
    pub fn with_originals(
        &self,
        action: Action<'_>,
        helper: Option<Helper>,
        originals: &[Original],
    ) -> Result<Outcome> {
        transaction::run(self, action, helper, originals, |_| {})
    }

    /// Notifications follow persisted steps. The callback must not mutate the site.
    pub fn observe(
        &self,
        action: Action<'_>,
        helper: Option<Helper>,
        event: impl Fn(&str),
    ) -> Result<Outcome> {
        transaction::run(self, action, helper, &[], event)
    }
}

/// What a failure means for the person who reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The plugin's place holds something that is not this program's unchanged plugin. It was left there.
    Foreign,
    /// Windows refuses a file or folder that a program has open.
    Held,
    /// Another setup of this plugin is at work.
    Busy,
    Other,
}

#[derive(Debug)]
struct Fault {
    cause: Cause,
    text: String,
}
impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::error::Error for Fault {}

pub fn cause(error: &io::Error) -> Cause {
    if let Some(fault) = error.get_ref().and_then(|e| e.downcast_ref::<Fault>()) {
        fault.cause
    } else if matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
        Cause::Held
    } else {
        Cause::Other
    }
}
fn fault(cause: Cause, text: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, Fault { cause, text })
}
/// Not what was expected there, as against a file Windows would not give.
fn misfit(error: &io::Error) -> bool {
    error.raw_os_error().is_none()
        || matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::AlreadyExists
        )
}

fn text(p: &Path) -> Result<&str> {
    p.to_str().ok_or_else(|| bad("non-Unicode path"))
}
fn bad(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_owned())
}
fn require(ok: bool, s: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(bad(s)) }
}
fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(io::Error::other)
}
fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(io::Error::other)
}

#[cfg(test)]
mod tests;
