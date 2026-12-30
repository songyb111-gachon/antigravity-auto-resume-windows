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

/// File identity of `agy.exe` (`CliBackend.app_identity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    /// Counts the places it was found at: a file of the same size and time elsewhere is another one.
    pub(crate) place: u64,
    pub(crate) size: u64,
    pub(crate) modified: u64,
}

/// Verified executable identity paired with a supported version (`>= MIN_VERSION`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub(crate) stamp: Stamp,
    pub(crate) version: gate::Version,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Verified {
    stamp: Stamp,
    version: Option<gate::Version>,
    version_checked: bool,
}

type ApproveFn = Box<dyn Fn(&Path, &File) -> bool + Send + Sync>;

fn stat_plain(path: &Path, place: u64) -> Option<Stamp> {
    if !plain(path) {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_attributes() & 0x400 != 0 || !meta.is_file() {
        return None;
    }
    Some(Stamp {
        place,
        size: meta.file_size(),
        modified: meta.last_write_time(),
    })
}

/// Read the file's facts and have it approved under one handle that lets nobody change it.
fn approved(exe: &Path, place: u64, approve: impl Fn(&Path, &File) -> bool) -> Option<Stamp> {
    let file = OpenOptions::new().read(true).share_mode(1).open(exe).ok()?;
    let meta = file.metadata().ok()?;
    let stamp = Stamp {
        place,
        size: meta.file_size(),
        modified: meta.last_write_time(),
    };
    (meta.file_attributes() & 0x400 == 0 && meta.is_file() && approve(exe, &file)).then_some(stamp)
}

/// Where `agy.exe` is looked for, anew before each use (`quota.agy_path`).
enum Find {
    /// The one a person or a command named (`--agy-exe`, `product_names`' `ENV_CODEX_EXE`): alone, and never another.
    Named(PathBuf),
    /// Its official place, then the absolute folders of PATH, never the current one.
    Search { local: PathBuf, path: String },
}
impl Find {
    fn exe(&self) -> Option<PathBuf> {
        let (local, path) = match self {
            Self::Named(exe) => return stat_plain(exe, 0).map(|_| exe.clone()),
            Self::Search { local, path } => (local, path),
        };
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
            if stat_plain(&exe, 0).is_some() {
                return Some(exe);
            }
        }
        None
    }
}

/// The composition supplies trusted install evidence and the user's profile.
/// A PATH entry or a version string alone cannot authenticate an executable.
pub struct Program {
    find: Find,
    /// The one approved last, and how many places there were before it.
    exe: Mutex<(PathBuf, u64)>,
    pub(crate) state: PathBuf,
    pub(crate) profile: PathBuf,
    pub(crate) latest_reading: Mutex<Option<(u64, Time, Reading)>>,
    pub(crate) next_reading_seq: AtomicU64,
    approve: ApproveFn,
    identity: Mutex<Option<Verified>>,
    verify_lock: Mutex<()>,
}
impl Program {
    pub fn locate(
        local: &Path,
        path: &str,
        profile: &Path,
        state: &Path,
        approve: impl Fn(&Path, &File) -> bool + Send + Sync + 'static,
    ) -> Option<Self> {
        if path.len() > 32767 {
            return None;
        }
        let find = Find::Search {
            local: local.to_owned(),
            path: path.to_owned(),
        };
        Self::found(find, profile, state, approve)
    }
    /// The one `agy.exe` that was named. Where it is not there, none is.
    pub fn named(
        exe: &Path,
        profile: &Path,
        state: &Path,
        approve: impl Fn(&Path, &File) -> bool + Send + Sync + 'static,
    ) -> Option<Self> {
        Self::found(Find::Named(exe.to_owned()), profile, state, approve)
    }
    fn found(
        find: Find,
        profile: &Path,
        state: &Path,
        approve: impl Fn(&Path, &File) -> bool + Send + Sync + 'static,
    ) -> Option<Self> {
        if !plain(state) || !state.is_dir() || !plain(profile) || !profile.is_dir() {
            return None;
        }
        let exe = find.exe()?;
        let stamp = approved(&exe, 0, &approve)?;
        Some(Self {
            find,
            exe: Mutex::new((exe, 0)),
            state: resolved(state).ok()?,
            profile: resolved(profile).ok()?,
            latest_reading: Mutex::new(None),
            next_reading_seq: AtomicU64::new(0),
            approve: Box::new(approve),
            identity: Mutex::new(Some(Verified {
                stamp,
                version: None,
                version_checked: false,
            })),
            verify_lock: Mutex::new(()),
        })
    }
    fn place(&self) -> (PathBuf, u64) {
        self.exe.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn path(&self) -> PathBuf {
        self.place().0
    }
    fn command(&self, cwd: &Path) -> Option<Command> {
        let exe = self.path();
        if !plain(cwd) || !plain(&exe) || !plain(&self.profile) {
            return None;
        }
        let mut cmd = Command::new(&exe);
        // Everything else is this program's own environment, unchanged: a continued turn finds its tools and MCP servers by
        // it, and `agy` a proxy. Never log it.
        cmd.env("USERPROFILE", &self.profile);
        cmd.current_dir(cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Some(cmd)
    }
    /// Re-check `agy.exe`'s path, size and write time before each use (`CliBackend.app_identity`).
    /// It is looked for again each time, since a person can install another. When the file changed, both signature approval
    /// and `--version` are read anew.
    fn verify(&self, need_version: bool) -> Option<(Stamp, Option<gate::Version>)> {
        let _guard = self.verify_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (old, count) = self.place();
        let found = self.find.exe();
        let place = count + u64::from(found.as_ref().is_some_and(|exe| *exe != old));
        let Some((exe, now_stamp)) =
            found.and_then(|exe| stat_plain(&exe, place).map(|stamp| (exe, stamp)))
        else {
            *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return None;
        };
        let cached = *self.identity.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = cached
            && v.stamp == now_stamp
        {
            if !need_version || v.version_checked {
                return Some((v.stamp, v.version));
            }
            let version = self
                .capture_raw(&["--version"], Duration::from_secs(10))
                .ok()
                .and_then(|out| gate::parse_version(&out));
            if stat_plain(&exe, place) != Some(now_stamp) {
                *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = None;
                return None;
            }
            *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = Some(Verified {
                stamp: now_stamp,
                version,
                version_checked: version.is_some(),
            });
            return Some((now_stamp, version));
        }
        *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let open_stamp = approved(&exe, place, &self.approve).filter(|open| *open == now_stamp)?;
        *self.exe.lock().unwrap_or_else(|e| e.into_inner()) = (exe.clone(), place);
        let version = self
            .capture_raw(&["--version"], Duration::from_secs(10))
            .ok()
            .and_then(|out| gate::parse_version(&out));
        if stat_plain(&exe, place) != Some(open_stamp) {
            return None;
        }
        let version = version?;
        *self.identity.lock().unwrap_or_else(|e| e.into_inner()) = Some(Verified {
            stamp: open_stamp,
            version: Some(version),
            version_checked: true,
        });
        Some((open_stamp, Some(version)))
    }
    pub(crate) fn checked_identity(&self) -> Option<Identity> {
        let (stamp, version) = self.verify(true)?;
        let version = version?;
        (version >= gate::MIN_VERSION).then_some(Identity { stamp, version })
    }
    pub(crate) fn version(&self) -> Option<gate::Version> {
        self.verify(true).and_then(|(_, v)| v)
    }
    pub(crate) fn capture(&self, args: &[&str], limit: Duration) -> Result<Vec<u8>, QuotaReason> {
        if self.verify(false).is_none() {
            return Err(self.find.exe().map_or(AgyMissing, |_| AgyFailed));
        }
        self.capture_raw(args, limit)
    }
    fn capture_raw(&self, args: &[&str], limit: Duration) -> Result<Vec<u8>, QuotaReason> {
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
