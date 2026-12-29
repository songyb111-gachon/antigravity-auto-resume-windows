use crate::job::{self, Tree};
use antigravity_io::home::resolved;
use app_antigravity::cli::{MAX_LINE, gate};
use app_antigravity::quota::QuotaReason::{self, *};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

/// Check each ancestor before Windows has a chance to follow it.
pub(crate) fn plain(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.len() > 32767 || app_antigravity::forbidden::is_forbidden(s, true))
        || path.to_str().is_none_or(|s| {
            s.starts_with(['\\', '/']) || s.get(2..).is_none_or(|tail| tail.contains(':'))
        })
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return false;
    }
    let mut parts: Vec<_> = path.ancestors().collect();
    while let Some(part) = parts.pop() {
        match fs::symlink_metadata(part) {
            Ok(m) if m.file_attributes() & 0x400 == 0 => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return false,
        }
    }
    true
}

pub(crate) fn exclusive(path: &Path) -> Option<File> {
    if !plain(path) {
        return None;
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(path)
        .ok()
}

/// The composition supplies trusted install evidence and the user's profile.
/// A PATH entry or a version string alone cannot authenticate an executable.
pub struct Program {
    pub(crate) exe: PathBuf,
    pub(crate) state: PathBuf,
    pub(crate) profile: PathBuf,
    _pin: File,
}
impl Program {
    pub fn locate(
        local: &Path,
        path: &str,
        profile: &Path,
        state: &Path,
        approve: impl FnOnce(&Path, &File) -> bool,
    ) -> Option<Self> {
        if !plain(state)
            || !state.is_dir()
            || !plain(profile)
            || !profile.is_dir()
            || path.len() > 32767
        {
            return None;
        }
        let current = resolved(&std::env::current_dir().ok()?).ok()?;
        let dirs = std::iter::once(local.join("agy/bin")).chain(
            path.split(';')
                .map(|s| PathBuf::from(s.trim().trim_matches('"'))),
        );
        for dir in dirs {
            if !plain(&dir) || !dir.is_dir() {
                continue;
            }
            let dir = resolved(&dir).ok()?;
            if dir.to_str()?.to_lowercase() == current.to_str()?.to_lowercase() {
                continue;
            }
            let exe = dir.join("agy.exe");
            if !plain(&exe) || !exe.is_file() {
                continue;
            }
            let pin = OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&exe)
                .ok()?;
            if !approve(&exe, &pin) {
                return None;
            }
            return Some(Self {
                exe,
                state: resolved(state).ok()?,
                profile: resolved(profile).ok()?,
                _pin: pin,
            });
        }
        None
    }
    pub fn path(&self) -> &Path {
        &self.exe
    }
    fn command(&self, cwd: &Path) -> Option<Command> {
        if !plain(cwd) || !plain(&self.exe) || !plain(&self.profile) {
            return None;
        }
        let mut cmd = Command::new(&self.exe);
        cmd.env_clear()
            .env("USERPROFILE", &self.profile)
            .env("LOCALAPPDATA", self.profile.join("AppData/Local"))
            .env("APPDATA", self.profile.join("AppData/Roaming"))
            .env("TEMP", &self.state)
            .env("TMP", &self.state);
        if let Some(root) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", root);
        }
        cmd.current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Some(cmd)
    }
    pub(crate) fn version(&self) -> Option<gate::Version> {
        gate::parse_version(&self.capture(&["--version"], Duration::from_secs(10)).ok()?)
    }
    pub(crate) fn capture(&self, args: &[&str], limit: Duration) -> Result<Vec<u8>, QuotaReason> {
        let start = Instant::now();
        let mut cmd = self.command(&self.state).ok_or(AgyFailed)?;
        let mut tree = job::start(cmd.args(args).stdin(Stdio::null()), true).ok_or(AgyFailed)?;
        let child = &mut tree.child;
        let out = drain(child.stdout.take().ok_or(AgyFailed)?).ok_or(AgyFailed)?;
        let err = drain(child.stderr.take().ok_or(AgyFailed)?).ok_or(AgyFailed)?;
        loop {
            if start.elapsed() >= limit {
                return Err(AgyTimeout);
            }
            if let Some(exit) = child.try_wait().map_err(|_| AgyFailed)? {
                if !exit.success() {
                    return Err(AgyFailed);
                }
                break;
            }
            thread::sleep(Duration::from_millis(10))
        }
        let get = |rx: Receiver<Option<Vec<u8>>>| {
            rx.recv_timeout(limit.saturating_sub(start.elapsed()))
                .ok()
                .flatten()
                .ok_or(AgyOutputUnreadable)
        };
        if !get(err)?.is_empty() {
            return Err(AgyFailed);
        }
        get(out)
    }

    pub(crate) fn launch(
        &self,
        plan: &app_antigravity::cli::run::Planned,
        settings: &str,
        until: Instant,
    ) -> Option<(Tree, Vec<u8>)> {
        let mut cmd = self.command(Path::new(plan.folder()))?;
        for arg in plan.arguments(settings) {
            cmd.arg(arg.as_ref());
        }
        let mut tree = job::start(cmd.stdin(Stdio::piped()), false)?;
        let mut stdout = BufReader::new(tree.child.stdout.take()?);
        let mut stderr = tree.child.stderr.take()?;
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let mut line = Vec::new();
                let _ = stdout.by_ref().take(262145).read_until(b'\n', &mut line);
                if line.ends_with(b"\n") && line.len() <= MAX_LINE {
                    let _ = tx.send(line);
                }
                drop(tx);
                let _ = std::io::copy(&mut stdout, &mut std::io::sink());
            })
            .ok()?;
        thread::Builder::new()
            .spawn(move || {
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            })
            .ok()?;
        let line = rx
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .ok()?;
        Some((tree, line))
    }
}

fn drain(pipe: impl Read + Send + 'static) -> Option<Receiver<Option<Vec<u8>>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let mut data = Vec::new();
            let valid = pipe.take(262145).read_to_end(&mut data).is_ok() && data.len() <= MAX_LINE;
            let _ = tx.send(valid.then_some(data));
        })
        .ok()?;
    Some(rx)
}
pub(crate) fn submit(tree: &mut Tree, line: Vec<u8>, until: Instant) -> Option<()> {
    let mut input = tree.child.stdin.take()?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            if Instant::now() < until && input.write_all(&line).is_ok() && input.flush().is_ok() {
                drop(input);
                let _ = tx.send(());
            }
        })
        .ok()?;
    rx.recv_timeout(until.saturating_duration_since(Instant::now()))
        .ok()
}
