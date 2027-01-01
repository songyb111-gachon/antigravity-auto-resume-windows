//! Start a watcher whose parent has already ended (`win/apart.py`).
//!
//! When Antigravity quits, Windows ends the process tree under its language server,
//! taking the plugin's tool server and any direct child of it down too. A process
//! started by a short-lived middle copy of this executable has an exited parent, so
//! it is outside that tree.
use crate::Pin;
use std::{
    ffi::{OsStr, OsString},
    fs::File,
    io::{self, Read, Write},
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// Hidden role name for the middle process.
pub const ROLE: &str = "start-apart";

/// How long the caller waits for the middle process (`control/watcher.py` `APART_TIMEOUT`).
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum stdout bytes captured from the middle process (a decimal PID plus whitespace).
const MAX_OUTPUT: usize = 64;
/// How long a timed-out middle process is waited on after termination.
const KILL_WAIT: Duration = Duration::from_secs(2);

const JOB_SILENT_BREAKAWAY_OK: u32 = 0x1000;
const JOB_KILL_ON_CLOSE: u32 = 0x2000;

/// A watcher started apart from this process tree: its pid and whether it still runs.
///
/// Pid 0 means the middle process could not be followed to a clear answer; `poll()`
/// never reports it as ended so the watcher's own mutex stays authoritative.
pub struct Started {
    pid: u32,
    pin: Option<Pin>,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started").field("pid", &self.pid).finish()
    }
}

impl Started {
    pub fn unknown() -> Self {
        Self { pid: 0, pin: None }
    }

    pub fn from_pid(pid: u32) -> Self {
        if pid == 0 {
            return Self::unknown();
        }
        Self {
            pid,
            pin: Pin::open(pid),
        }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// `None` while the process runs (or when pid is 0); `Some(0)` once it has ended.
    pub fn poll(&self) -> Option<i32> {
        if self.pid == 0 {
            return None;
        }
        match self.pin.as_ref().and_then(Pin::alive) {
            Some(true) => None,
            _ => Some(0),
        }
    }
}

/// Start `program` with `args` in `folder` through a middle copy of the current executable.
pub fn start(program: &Path, args: &[OsString], folder: &Path) -> io::Result<Started> {
    let middle_exe = std::env::current_exe()?;
    start_through(
        &middle_exe,
        OsStr::new(ROLE),
        program,
        args,
        folder,
        TIMEOUT,
    )
}

/// Start `program` via an explicit middle executable, role word, and timeout.
pub fn start_through(
    middle_exe: &Path,
    role: &OsStr,
    program: &Path,
    args: &[OsString],
    folder: &Path,
    timeout: Duration,
) -> io::Result<Started> {
    let mut middle_args = Vec::with_capacity(args.len().saturating_add(3));
    middle_args.push(role.to_os_string());
    middle_args.push(folder.as_os_str().to_os_string());
    middle_args.push(program.as_os_str().to_os_string());
    middle_args.extend(args.iter().cloned());

    let mut line = build_command_line(middle_exe, &middle_args)?;
    let cwd = working_folder(folder)?;
    let (process, reader_pipe) = sys::spawn_middle(&mut line, &cwd)?;

    // Drain stdout on a thread so a middle process that hangs or a target that leaked
    // the pipe never blocks the timeout check.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut pipe = File::from(reader_pipe);
        let mut kept = Vec::new();
        let mut chunk = [0u8; 256];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_OUTPUT.saturating_sub(kept.len());
                    if room > 0 {
                        kept.extend_from_slice(&chunk[..n.min(room)]);
                    }
                }
            }
        }
        let _ = tx.send(kept);
    });

    let started = Instant::now();
    let ended = loop {
        let left = timeout.saturating_sub(started.elapsed());
        if sys::wait_handle(&process, left)? {
            break true;
        }
        if started.elapsed() >= timeout {
            break false;
        }
    };
    if !ended {
        sys::terminate(&process);
        let _ = sys::wait_handle(&process, KILL_WAIT);
        return Ok(Started::unknown());
    }

    let left = timeout.saturating_sub(started.elapsed());
    let Ok(output) = rx.recv_timeout(left) else {
        // The middle process exited, yet its stdout pipe stayed open past the limit.
        return Ok(Started::unknown());
    };
    let code = sys::exit_code(&process)?;
    if code != 0 {
        return Err(io::Error::other("Windows refused to start it"));
    }
    Ok(Started::from_pid(parse_pid(&output)))
}

/// Hidden role entry point: `[folder, program, arg...]`.
/// Starts `program` detached with no console window and no inherited pipes, prints its pid, exits.
pub fn middle<S: AsRef<OsStr>>(args: &[S]) -> i32 {
    let Some((folder, rest)) = args.split_first() else {
        return 1;
    };
    let Some((program, target_args)) = rest.split_first() else {
        return 1;
    };
    let target_args: Vec<OsString> = target_args
        .iter()
        .map(|arg| arg.as_ref().to_os_string())
        .collect();
    let Ok(mut line) = build_command_line(Path::new(program.as_ref()), &target_args) else {
        return 1;
    };
    let Ok(cwd) = working_folder(Path::new(folder.as_ref())) else {
        return 1;
    };
    let Ok(pid) = sys::spawn_detached(&mut line, &cwd) else {
        return 1;
    };
    let mut out = io::stdout().lock();
    if write!(out, "{pid}").is_err() || out.flush().is_err() {
        return 1;
    }
    0
}

/// Whether a process started from this process ends when this process's job closes.
/// `Some(true)` if the immediate job kills on close without silent breakaway, `Some(false)`
/// if outside a job or unaffected, `None` when Windows did not answer.
pub fn ends_with_job() -> Option<bool> {
    let (in_job, limits) = sys::job_facts();
    decide_ends_with_job(in_job, limits)
}

fn decide_ends_with_job(in_job: Option<bool>, limit_flags: Option<u32>) -> Option<bool> {
    match in_job? {
        false => Some(false),
        true => {
            let flags = limit_flags?;
            if flags & JOB_SILENT_BREAKAWAY_OK != 0 {
                return Some(false);
            }
            Some(flags & JOB_KILL_ON_CLOSE != 0)
        }
    }
}

fn parse_pid(bytes: &[u8]) -> u32 {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return 0;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    trimmed.parse::<u32>().unwrap_or(0)
}

/// Quote `program` and `args` into a NUL-terminated UTF-16 command line for `CommandLineToArgvW`.
fn build_command_line(program: &Path, args: &[OsString]) -> io::Result<Vec<u16>> {
    let mut out = Vec::new();
    push_program(&mut out, program.as_os_str())?;
    for arg in args {
        out.push(b' ' as u16);
        push_quoted(&mut out, arg.as_os_str())?;
    }
    out.push(0);
    Ok(out)
}

fn push_program(out: &mut Vec<u16>, program: &OsStr) -> io::Result<()> {
    if program.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty program"));
    }
    out.push(b'"' as u16);
    for unit in program.encode_wide() {
        if unit == 0 || unit == b'"' as u16 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid character in program path",
            ));
        }
        out.push(unit);
    }
    out.push(b'"' as u16);
    Ok(())
}

fn push_quoted(out: &mut Vec<u16>, arg: &OsStr) -> io::Result<()> {
    out.push(b'"' as u16);
    let mut slashes = 0usize;
    for unit in arg.encode_wide() {
        if unit == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "nul unit in argument",
            ));
        }
        if unit == b'\\' as u16 {
            slashes += 1;
            continue;
        }
        if unit == b'"' as u16 {
            for _ in 0..(slashes * 2 + 1) {
                out.push(b'\\' as u16);
            }
            out.push(b'"' as u16);
        } else {
            for _ in 0..slashes {
                out.push(b'\\' as u16);
            }
            out.push(unit);
        }
        slashes = 0;
    }
    for _ in 0..(slashes * 2) {
        out.push(b'\\' as u16);
    }
    out.push(b'"' as u16);
    Ok(())
}

fn working_folder(folder: &Path) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = folder.as_os_str().encode_wide().collect();
    if units.is_empty() || units.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid working folder",
        ));
    }
    // Strip a simple verbatim prefix `\\?\` because CreateProcessW rejects it on normal paths.
    let verbatim = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    let unc = [
        b'\\' as u16,
        b'\\' as u16,
        b'?' as u16,
        b'\\' as u16,
        b'U' as u16,
        b'N' as u16,
        b'C' as u16,
        b'\\' as u16,
    ];
    if units.starts_with(&verbatim) && !units.starts_with(&unc) && units.len() > 4 {
        units.drain(..4);
    }
    units.push(0);
    Ok(units)
}

#[allow(unsafe_code)]
mod sys;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_pid_accepts_only_positive_decimal_u32() {
        assert_eq!(parse_pid(b"42"), 42);
        assert_eq!(parse_pid(b"  12345\r\n"), 12345);
        for bad in [
            &b""[..],
            b"   \n",
            b"0",
            b"-1",
            b"+42",
            b"abc",
            b"12 34",
            b"4294967296",
            b"9999999999999999999999",
            b"\xff\xfe",
        ] {
            assert_eq!(parse_pid(bad), 0, "{bad:?}");
        }
    }

    #[test]
    fn unknown_started_is_never_reported_as_ended() {
        let unknown = Started::unknown();
        assert_eq!(unknown.pid(), 0);
        assert_eq!(unknown.poll(), None);
        let zero = Started::from_pid(0);
        assert_eq!(zero.pid(), 0);
        assert_eq!(zero.poll(), None);
    }

    #[test]
    fn job_limit_decision_matches_reference_rules() {
        assert_eq!(decide_ends_with_job(None, None), None);
        assert_eq!(decide_ends_with_job(None, Some(JOB_KILL_ON_CLOSE)), None);
        assert_eq!(decide_ends_with_job(Some(false), None), Some(false));
        assert_eq!(decide_ends_with_job(Some(true), None), None);
        assert_eq!(decide_ends_with_job(Some(true), Some(0)), Some(false));
        assert_eq!(
            decide_ends_with_job(Some(true), Some(JOB_KILL_ON_CLOSE)),
            Some(true)
        );
        assert_eq!(
            decide_ends_with_job(Some(true), Some(JOB_KILL_ON_CLOSE | 0x0800)),
            Some(true)
        );
        assert_eq!(
            decide_ends_with_job(
                Some(true),
                Some(JOB_KILL_ON_CLOSE | JOB_SILENT_BREAKAWAY_OK)
            ),
            Some(false)
        );
    }

    #[test]
    fn quoting_round_trips_through_windows() {
        let program = Path::new(r"D:\Program Files\한글 폴더\watcher.exe");
        let args: Vec<OsString> = [
            "",
            "plain",
            "two words",
            r#"say "hello""#,
            r#"slash\"quote"#,
            r"trailing\",
            r"two\\",
            r"한글 경로\끝\",
            r#"mixed "한글" \path\"#,
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let mut wide = build_command_line(program, &args).unwrap();
        assert_eq!(wide.pop(), Some(0));
        let text = String::from_utf16(&wide).unwrap();
        let parsed = crate::win::arguments(&text).unwrap();
        assert_eq!(parsed[0], program.to_string_lossy());
        let expected: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(&parsed[1..], expected.as_slice());
        assert!(build_command_line(Path::new(""), &[]).is_err());
        assert!(build_command_line(Path::new(r#"D:\bad"name.exe"#), &[]).is_err());
        assert!(build_command_line(program, &[OsString::from("bad\0arg")]).is_err());
    }
}
