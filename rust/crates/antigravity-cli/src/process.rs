use crate::job::{self, Tree};
use antigravity_io::{home::resolved, meter::Reading};
use app_antigravity::cli::{MAX_LINE, gate};
use app_antigravity::quota::QuotaReason::{self, *};
use app_contract::ids::Time;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Mutex,
    atomic::AtomicU64,
    mpsc::{self, Receiver},
};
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
    pub(crate) latest_reading: Mutex<Option<(u64, Time, Reading)>>,
    pub(crate) next_reading_seq: AtomicU64,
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
                latest_reading: Mutex::new(None),
                next_reading_seq: AtomicU64::new(0),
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
        let err = drain_discard(child.stderr.take().ok_or(AgyFailed)?).ok_or(AgyFailed)?;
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
        // `agy` writes progress lines to stderr with exit 0; drain with a bound and judge by exit code and stdout only.
        if !matches!(
            err.recv_timeout(limit.saturating_sub(start.elapsed())),
            Ok(true)
        ) {
            return Err(AgyOutputUnreadable);
        }
        out.recv_timeout(limit.saturating_sub(start.elapsed()))
            .ok()
            .flatten()
            .ok_or(AgyOutputUnreadable)
    }

    pub(crate) fn launch(
        &self,
        plan: &app_antigravity::cli::run::Planned,
        settings: &str,
        until: Instant,
        on_start: impl FnOnce(std::sync::Arc<job::Stopper>),
    ) -> Option<(Tree, Vec<u8>)> {
        let mut cmd = self.command(Path::new(plan.folder()))?;
        for arg in plan.arguments(settings) {
            cmd.arg(arg.as_ref());
        }
        let mut tree = job::start(cmd.stdin(Stdio::piped()), false)?;
        on_start(tree.stopper());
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

fn drain_discard(pipe: impl Read + Send + 'static) -> Option<Receiver<bool>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let valid = std::io::copy(&mut pipe.take(262145), &mut std::io::sink())
                .is_ok_and(|n| n <= MAX_LINE as u64);
            let _ = tx.send(valid);
        })
        .ok()?;
    Some(rx)
}
#[derive(Debug, PartialEq)]
pub(crate) enum Submission {
    Empty,
    Complete,
    Unknown,
}

fn write_line(mut input: impl Write, line: &[u8]) -> Submission {
    let Some((first, rest)) = line.split_first() else {
        return Submission::Empty;
    };
    // A large pipe write can fail after the reader consumed a prefix. Ask
    // for exactly one byte first so that no such prefix can go uncounted.
    if !matches!(input.write(std::slice::from_ref(first)), Ok(1)) {
        return Submission::Empty;
    }
    if input.write_all(rest).and_then(|_| input.flush()).is_ok() {
        Submission::Complete
    } else {
        Submission::Unknown
    }
}

pub(crate) fn submit(tree: &mut Tree, line: Vec<u8>, until: Instant) -> Submission {
    let Some(input) = tree.child.stdin.take() else {
        return Submission::Empty;
    };
    let (tx, rx) = mpsc::sync_channel(1);
    let writer = thread::Builder::new().spawn(move || {
        let result = if Instant::now() < until {
            write_line(input, &line)
        } else {
            Submission::Empty
        };
        let _ = tx.send(result);
    });
    if writer.is_err() {
        return Submission::Empty;
    }
    // A writer still running at the deadline might already have sent everything.
    rx.recv_timeout(until.saturating_duration_since(Instant::now()))
        .unwrap_or(Submission::Unknown)
}

#[test]
fn a_single_byte_closes_the_event() {
    let mut one = [0u8; 1];
    assert_eq!(write_line(&mut one[..], b"abc"), Submission::Unknown);
    assert_eq!(one, [b'a']);
    assert_eq!(write_line(&mut [][..], b"abc"), Submission::Empty);
}
