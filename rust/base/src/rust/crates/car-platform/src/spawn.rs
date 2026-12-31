//! The one place the Rust core starts a process (PLAN 6.7).
//!
//! Every console program our code starts gets `CREATE_NO_WINDOW` (brief rule 12), so no window of any kind
//! can show: a child started from a GUI-subsystem host or a watcher with no console must not open one. A
//! `Spawn` is the whole request - argument list, environment, standard streams, creation flags - and
//! `SystemStarter` is the only code with a `CreateProcessW` (and the core has no `Command::new`: std's `Command`
//! hands a child every inheritable handle, where v0.6.26's `Popen(close_fds=True)` hands only its streams - seat
//! spawnfix); `tests` (and `tests/rustdiff/platform_live_diffs.py`) read the source for any other. The flags are
//! always ORed with `CREATE_NO_WINDOW`: a caller can add one (`CREATE_BREAKAWAY_FROM_JOB`, `DETACHED_PROCESS`) but
//! never take it away.
//!
//! The command line a child sees is the whole list as `list2cmdline` writes it (`crate::cmdline`), as Python's
//! `subprocess` writes it - or, for a start that replaces a C# launcher's, the program always quoted as .NET's
//! `Process.Start` writes it ([`Spawn::with_program_quoted`]) - and no start names its program to `CreateProcessW`:
//! Windows finds it from the command line, as it does for `Popen` and `Process.Start` (seat spawnfix2).

use std::ffi::OsString;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crate::cmdline::list2cmdline;

/// `CREATE_NO_WINDOW` (`subprocess.CREATE_NO_WINDOW`, `win/kernel.NO_WINDOW`).
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// `CREATE_BREAKAWAY_FROM_JOB` (`win/kernel.CREATE_BREAKAWAY_FROM_JOB`).
pub const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
pub const DETACHED_PROCESS: u32 = 0x0000_0008;
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// Where a child's standard stream goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// NUL (`subprocess.DEVNULL`): one NUL opened for reading and writing per start, each stream that asks for it an
    /// inheritable copy of that one handle (`Popen._get_devnull`, `_make_inheritable`).
    Null,
    /// This process's own, as `subprocess.Popen` hands a stream it is not given (`stdin=None` beside a stream that is):
    /// an inheritable copy of `GetStdHandle`'s handle, and where this process has none (a windowless parent), one end
    /// of a new pipe whose other end is closed at once - the child reads its input's end at once, and cannot write.
    Inherit,
    /// This process's own where it has one, and no handle where it has none: for a start that stands in for a script
    /// the replaced program ran in its own process (car-legacy), whose streams were that process's own.
    Own,
    /// A pipe the caller reads or writes.
    Piped,
}

/// What can go wrong starting a program and waiting for it.
#[derive(Debug)]
pub enum SpawnError {
    /// Windows refused (the program is not there, access denied, ...).
    Os(std::io::Error),
    /// The program ran longer than it was given and was killed (`subprocess.TimeoutExpired`).
    Timeout,
}

impl std::fmt::Display for SpawnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpawnError::Os(error) => write!(f, "the program could not be started: {error}"),
            SpawnError::Timeout => f.write_str("the program ran out of time"),
        }
    }
}

impl std::error::Error for SpawnError {}

/// A process to start: the whole of the request, and nothing started yet.
#[derive(Debug, Clone)]
pub struct Spawn {
    batch_line: Option<String>,
    argv: Vec<String>,
    env: Option<Vec<(OsString, OsString)>>,
    extra_flags: u32,
    pub stdin: Stream,
    pub stdout: Stream,
    pub stderr: Stream,
    cwd: Option<std::path::PathBuf>,
    program_quoted: bool,
    every_handle: bool,
}

mod install;
pub mod place;

impl Spawn {
    /// A program and its arguments (`argv[0]` is the program), standard streams to NUL, this process's environment.
    pub fn new<S: Into<String>>(argv: impl IntoIterator<Item = S>) -> Self {
        Spawn {
            batch_line: None,
            argv: argv.into_iter().map(Into::into).collect(),
            env: None,
            extra_flags: 0,
            stdin: Stream::Null,
            stdout: Stream::Null,
            stderr: Stream::Null,
            cwd: None,
            program_quoted: false,
            every_handle: false,
        }
    }

    /// The command line .NET Framework's `Process.Start` writes (`ProcessStartInfo` with `UseShellExecute` false), for
    /// a start that replaces a C# launcher's: the program trimmed and always in quotes (left as it is where it is quoted
    /// already), then the argument tail; `list2cmdline` quotes it only where it must.
    pub fn with_program_quoted(mut self) -> Self {
        self.program_quoted = true;
        self
    }

    /// .NET Framework's `Process.Start` hands its child every inheritable handle of this process (`CreateProcess` with
    /// `bInheritHandles` TRUE and no handle list), for a start that replaces a C# launcher's (gui/McpLauncher.cs,
    /// gui/HookLauncher.cs at v0.6.26): the core it starts holds what the launcher was handed, Codex's pipes among
    /// them, as the reference's did (an odd reference behaviour kept, seat spawnfix2).
    pub fn with_every_handle_inherited(mut self) -> Self {
        self.every_handle = true;
        self
    }

    /// Whether the child is handed every inheritable handle ([`Spawn::with_every_handle_inherited`]).
    pub fn every_handle_inherited(&self) -> bool {
        self.every_handle
    }

    /// Replace the child's whole environment (`env=` of `subprocess.run`).
    pub fn with_env(mut self, env: Vec<(OsString, OsString)>) -> Self {
        self.env = Some(env);
        self
    }

    /// Add a creation flag. `CREATE_NO_WINDOW` stays whatever is added.
    pub fn with_flags(mut self, flags: u32) -> Self {
        self.extra_flags |= flags;
        self
    }

    pub fn with_streams(mut self, stdin: Stream, stdout: Stream, stderr: Stream) -> Self {
        self.stdin = stdin;
        self.stdout = stdout;
        self.stderr = stderr;
        self
    }

    pub fn with_cwd(mut self, cwd: impl Into<std::path::PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn argv(&self) -> &[String] {
        &self.argv
    }

    pub fn env(&self) -> Option<&[(OsString, OsString)]> {
        self.env.as_deref()
    }

    /// The creation flags the process is started with: always including `CREATE_NO_WINDOW`.
    pub fn flags(&self) -> u32 {
        self.extra_flags | CREATE_NO_WINDOW
    }
}

/// The flags of the process most recently started by `SystemStarter`, for the test that reads them (0 before any).
static LAST_FLAGS: AtomicU32 = AtomicU32::new(0);

/// The creation flags `SystemStarter` applied to the last process it started.
pub fn last_started_flags() -> u32 {
    LAST_FLAGS.load(Ordering::SeqCst)
}

/// The flags the last listed `CreateProcessW` was handed (with `CREATE_UNICODE_ENVIRONMENT` and
/// `EXTENDED_STARTUPINFO_PRESENT` where they were added), for the test that reads what Windows was given, not only what
/// the request asked (0 before any).
static CREATED_FLAGS: AtomicU32 = AtomicU32::new(0);

/// The creation flags the last listed or detached start handed `CreateProcessW` itself.
pub fn last_created_flags() -> u32 {
    CREATED_FLAGS.load(Ordering::SeqCst)
}

/// Something that starts a request and waits for it: the system, or a test's stand-in.
pub trait Starter {
    /// Start `spawn`, wait up to `timeout` for it and answer its exit code (`subprocess.run(...).returncode`).
    fn run(&self, spawn: &Spawn, timeout: Duration) -> Result<i32, SpawnError>;
}

/// Windows itself.
pub struct SystemStarter;

impl SystemStarter {
    /// [`SystemStarter::start_listed`] for a program a person sees that the caller does not wait for (car-surface's
    /// `SystemLaunch`: a card's link handed to explorer.exe): after the real-engine guard, refused and recorded where
    /// `CAR_NO_REAL_LAUNCH` is set (`realworld`), as a test's `subprocess.Popen` stand-in would have kept it from
    /// starting. `start_listed` itself is not under the launch guard: the MCP and hook launchers' relays, the setup's
    /// installer, car-legacy's start and the test double start through it and must start in a Rust-lane test.
    pub fn launch(&self, spawn: &Spawn) -> Result<Child, SpawnError> {
        let on = cfg!(test) || crate::realengine::switched();
        if crate::realengine::start_refused(on, &spawn.argv) {
            return Err(SpawnError::Os(std::io::Error::from_raw_os_error(2)));
        }
        launch_guard(&spawn.argv)?;
        self.start_listed(spawn)
    }

    /// `subprocess.Popen(argv, cwd=..., close_fds=True, creationflags=...)` with no standard stream given, as the
    /// reference starts the Dashboard (`ui/tray/dashboard.py`): `CreateProcessW` with no application name, the whole
    /// list as `list2cmdline` writes it for its command line, **no handle inherited** (`bInheritHandles` FALSE, where
    /// std's `Command` always inherits every inheritable handle) and no `STARTF_USESTDHANDLES` (the request's streams
    /// are not used), this process's environment (a request with its own is refused: no caller gives one), the
    /// request's flags (with `CREATE_NO_WINDOW`) and working folder. Nothing is waited for: both handles are closed and
    /// the child's pid answered. The real-engine guard is [`SystemStarter::start_listed_guarded`]'s.
    pub fn start_inheriting_nothing(&self, spawn: &Spawn, test: bool) -> Result<u32, SpawnError> {
        use windows::Win32::System::Threading::{
            CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
        };
        use windows::core::{PCWSTR, PWSTR};
        if spawn.argv.is_empty() {
            return Err(SpawnError::Os(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "no program",
            )));
        }
        if spawn.env.is_some() {
            return Err(SpawnError::Os(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "an environment of its own is not passed this way",
            )));
        }
        let on = test || cfg!(test) || crate::realengine::switched();
        if crate::realengine::start_refused(on, &spawn.argv) {
            return Err(SpawnError::Os(std::io::Error::from_raw_os_error(2)));
        }
        // The Rust lane's guard (seat coreport2): nothing is started where `CAR_NO_REAL_LAUNCH` is set; recorded, and
        // answered as a started program (pid 0), as a test's `subprocess.Popen` stand-in answers.
        if crate::realworld::launch_refused(&spawn.argv) {
            return Ok(0);
        }
        let mut line: Vec<u16> = list2cmdline(&spawn.argv).encode_utf16().collect();
        line.push(0);
        let folder: Option<Vec<u16>> = spawn.cwd.as_ref().map(|cwd| {
            use std::os::windows::ffi::OsStrExt;
            cwd.as_os_str().encode_wide().chain([0]).collect()
        });
        let flags = spawn.flags();
        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut started = PROCESS_INFORMATION::default();
        LAST_FLAGS.store(flags, Ordering::SeqCst);
        // SAFETY: every buffer handed over lives across the call and is NUL-terminated; `line` is writable, as
        // CreateProcessW asks of its command line; `started` is written by the call and its handles closed below.
        let made = unsafe {
            CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(flags),
                None,
                folder
                    .as_ref()
                    .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
                &startup,
                &mut started,
            )
        };
        if let Err(error) = made {
            return Err(SpawnError::Os(os_refusal(&error)));
        }
        // The two handles CreateProcessW gave, closed once each (thread, then process); nothing waits on the child.
        drop(crate::win::Handle::new(started.hThread));
        drop(crate::win::Handle::new(started.hProcess));
        Ok(started.dwProcessId)
    }

    /// `subprocess.Popen(argv, cwd=..., env=..., close_fds=True, creationflags=..., stdin=DEVNULL, stdout=DEVNULL,
    /// stderr=DEVNULL)`, as the reference starts every process that outlives its caller (the watcher from setup, the
    /// Dashboard's Start and the start with Codex; the launcher's child and its relaunch): `CreateProcessW` with no
    /// application name and the whole list as `list2cmdline` writes it, `STARTF_USESTDHANDLES` with the three
    /// streams on NUL - three inheritable duplicates of one NUL handle, as `Popen._make_inheritable` makes them - and
    /// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming only those three, so the child inherits **nothing else** this
    /// process holds: not the pipes its own caller handed it (review install2 B1: an installer reading this
    /// process's output would otherwise wait until the child ends). The request's environment where it has one
    /// (sorted without regard to case, as Windows asks), else this process's; its flags (with `CREATE_NO_WINDOW`)
    /// and working folder. A request whose streams are not all NUL is refused: a stream this process reads is not a
    /// detached start. The real-engine guard is [`SystemStarter::start_listed_guarded`]'s.
    pub fn start_detached(&self, spawn: &Spawn, test: bool) -> Result<Detached, SpawnError> {
        use windows::Win32::Foundation::{
            CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, GENERIC_READ, GENERIC_WRITE,
            HANDLE,
        };
        use windows::Win32::Security::SECURITY_ATTRIBUTES;
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        use windows::Win32::System::Threading::{
            CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
        };
        use windows::core::w;
        if spawn.argv.is_empty() {
            return Err(SpawnError::Os(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "no program",
            )));
        }
        if [spawn.stdin, spawn.stdout, spawn.stderr] != [Stream::Null; 3] {
            return Err(SpawnError::Os(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a detached start has its three streams on NUL",
            )));
        }
        let on = test || cfg!(test) || crate::realengine::switched();
        if crate::realengine::start_refused(on, &spawn.argv) {
            return Err(SpawnError::Os(std::io::Error::from_raw_os_error(2)));
        }
        // The Rust lane's launch guard (seat guardfix, REVIEW-gate2 FIX 1): every start that outlives its caller is a
        // program of ours - the watcher (car-control's `SystemHost::launch`: `start-watcher`, the Dashboard's Start,
        // setup's watcher start), the Dashboard after setup, the launcher's child and relaunch, the link handler's
        // core, MW's helper - none started where `CAR_NO_REAL_LAUNCH` is set; refused and recorded.
        launch_guard(&spawn.argv)?;
        let mut line: Vec<u16> = list2cmdline(&spawn.argv).encode_utf16().collect();
        line.push(0);
        let folder: Option<Vec<u16>> = spawn.cwd.as_ref().map(|cwd| {
            use std::os::windows::ffi::OsStrExt;
            cwd.as_os_str().encode_wide().chain([0]).collect()
        });
        let block = spawn.env.as_deref().map(environment_block);
        let mut flags = spawn.flags() | EXTENDED_STARTUPINFO_PRESENT.0;
        if block.is_some() {
            flags |= CREATE_UNICODE_ENVIRONMENT.0;
        }
        // NUL, opened once (`os.open(os.devnull, os.O_RDWR)`) and handed down as three inheritable duplicates.
        let plain = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: false.into(),
        };
        // SAFETY: a NUL-terminated name and attributes that live across the call; the handle is closed below.
        let nul = unsafe {
            CreateFileW(
                w!("NUL"),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                Some(&plain),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .map_err(|error| SpawnError::Os(os_refusal(&error)))?;
        let mut streams = [HANDLE::default(); 3];
        let mut duplicated = Ok(());
        for slot in &mut streams {
            // SAFETY: this process's own NUL handle duplicated into this process; each copy is closed below.
            duplicated = unsafe {
                DuplicateHandle(
                    GetCurrentProcess(),
                    nul,
                    GetCurrentProcess(),
                    slot,
                    0,
                    true,
                    DUPLICATE_SAME_ACCESS,
                )
            };
            if duplicated.is_err() {
                break;
            }
        }
        let close_streams = |streams: &[HANDLE; 3]| {
            // SAFETY: handles this function opened, each closed once; an empty slot is skipped.
            unsafe {
                for each in streams.iter().filter(|each| !each.is_invalid()) {
                    let _ = CloseHandle(*each);
                }
                let _ = CloseHandle(nul);
            }
        };
        if let Err(error) = duplicated {
            close_streams(&streams);
            return Err(SpawnError::Os(os_refusal(&error)));
        }
        LAST_FLAGS.store(flags, Ordering::SeqCst);
        // The one CreateProcessW of the listed starts (`create_listed`): the three NUL duplicates in
        // STARTF_USESTDHANDLES and in the handle list, nothing else inherited.
        let made = create_listed(Creation {
            line: &mut line,
            flags,
            environment: block.as_deref(),
            folder: folder.as_deref(),
            streams,
            listed: &streams,
            every_handle: false,
        });
        close_streams(&streams);
        let started = made.map_err(|error| SpawnError::Os(os_refusal(&error)))?;
        // SAFETY: the thread handle CreateProcessW gave, closed once; the process handle is owned from here on.
        let process = unsafe {
            use std::os::windows::io::FromRawHandle;
            let _ = CloseHandle(started.hThread);
            std::os::windows::io::OwnedHandle::from_raw_handle(started.hProcess.0)
        };
        Ok(Detached {
            process,
            pid: started.dwProcessId,
        })
    }
}

/// The launch guard (`realworld::launch_refused`) for a start that answers a process: where `CAR_NO_REAL_LAUNCH` is set,
/// nothing is started, one `start` line is recorded and the start is refused as an `OSError` saying why (no process can
/// be answered in its place).
fn launch_guard(argv: &[String]) -> Result<(), SpawnError> {
    if crate::realworld::launch_refused(argv) {
        return Err(SpawnError::Os(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            crate::realworld::LAUNCH_REFUSED,
        )));
    }
    Ok(())
}

/// Waits for `child` to end, up to `timeout`, on its process handle - no polling, no wake-up before it ends or the
/// time is up (seat R2, RUSTIFY-DESIGN 1.6): whether it ended. The time is rounded up to whole milliseconds; one
/// past what a wait can take waits without end.
pub fn wait_child(child: &Child, timeout: Duration) -> std::io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    let millis = u32::try_from(timeout.as_nanos().div_ceil(1_000_000))
        .ok()
        .filter(|millis| *millis < u32::MAX)
        .unwrap_or(u32::MAX);
    match crate::win::wait(
        windows::Win32::Foundation::HANDLE(child.as_raw_handle()),
        millis,
    ) {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// `os.environ.pop(name)`: the variable's value, and the variable gone from this process's environment, so no child
/// this process starts from now on - through std's `Command` or either `CreateProcessW` start, which hand on this
/// process's environment where a request gives none, or a request whose environment was read from it - sees it, as
/// none of the reference's did (the launcher's AFTER_STOP mark; seat R2 moved it here from car-watcher, the one place
/// the core removes a variable).
pub fn take_from_environment(name: &str) -> Option<String> {
    let found = std::env::var(name).ok();
    // SAFETY: on Windows the environment is the process's own block, which SetEnvironmentVariableW (std's remove)
    // changes under the system's lock and std's own; the launcher calls this on its thread before any watcher runs.
    unsafe { std::env::remove_var(name) };
    found
}

/// What Windows refused, as an `OSError` carries it: a Win32 error's own code, else the text.
fn os_refusal(error: &windows::core::Error) -> std::io::Error {
    let code = error.code().0 as u32;
    if code & 0xFFFF_0000 == 0x8007_0000 {
        std::io::Error::from_raw_os_error((code & 0xFFFF) as i32)
    } else {
        std::io::Error::other(error.message())
    }
}

/// Two names as `_winapi.CreateProcess` compares them (3.14.10's `normalize_environment`): `CompareStringOrdinal`
/// with `bIgnoreCase` TRUE, which folds by Windows' own upper-case table - every letter it has a capital for, not
/// only a-z (a-z alone was the fold before seat spawnfix2, REVIEW-int15a n2).
fn name_order(left: &[u16], right: &[u16]) -> std::cmp::Ordering {
    use windows::Win32::Globalization::{CSTR_EQUAL, CSTR_LESS_THAN, CompareStringOrdinal};
    // SAFETY: two slices read for the call only.
    let answer = unsafe { CompareStringOrdinal(left, right, true) };
    if answer == CSTR_LESS_THAN {
        std::cmp::Ordering::Less
    } else if answer == CSTR_EQUAL {
        std::cmp::Ordering::Equal
    } else {
        std::cmp::Ordering::Greater
    }
}

/// A Unicode environment block: `NAME=value` each ended by a NUL, sorted by name without regard to case (as Windows
/// asks, and as `_winapi.CreateProcess` writes it: `name_order`); the block ended by one more NUL. The list is read as
/// the reference's `env` dict: a name given twice in the same spelling keeps its first place and its last value; then,
/// sorted (stably), a name that is the same as the one before it without regard to case replaces it (its spelling and
/// value) - `normalize_environment`'s merge.
pub fn environment_block(env: &[(OsString, OsString)]) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut given: Vec<(Vec<u16>, &OsString, &OsString)> = Vec::new();
    for (name, value) in env {
        let key: Vec<u16> = name.encode_wide().collect();
        match given.iter_mut().find(|(each, _, _)| *each == key) {
            Some(found) => found.2 = value,
            None => given.push((key, name, value)),
        }
    }
    given.sort_by(|left, right| name_order(&left.0, &right.0));
    let mut kept: Vec<(Vec<u16>, &OsString, &OsString)> = Vec::new();
    for each in given {
        match kept.last_mut() {
            Some(last) if name_order(&last.0, &each.0).is_eq() => *last = each,
            _ => kept.push(each),
        }
    }
    let mut block = Vec::new();
    for (_, name, value) in kept {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

/// A process [`SystemStarter::start_detached`] started, with no stream of it held: what `subprocess.Popen` gives its
/// caller of such a child - its id, whether it has ended (`poll`), a wait and a kill.
#[derive(Debug)]
pub struct Detached {
    process: std::os::windows::io::OwnedHandle,
    pid: u32,
}

impl Detached {
    /// `Popen.pid`.
    pub fn id(&self) -> u32 {
        self.pid
    }

    fn raw(&self) -> windows::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        windows::Win32::Foundation::HANDLE(self.process.as_raw_handle())
    }

    fn code(&self) -> std::io::Result<i32> {
        let mut code = 0u32;
        // SAFETY: the process handle this value owns; `code` is written by the call.
        unsafe { windows::Win32::System::Threading::GetExitCodeProcess(self.raw(), &mut code) }
            .map_err(|error| os_refusal(&error))?;
        Ok(code as i32)
    }

    /// `Popen.poll()`: the exit code once it has ended, None while it runs.
    pub fn try_wait(&mut self) -> std::io::Result<Option<i32>> {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        if crate::win::wait(self.raw(), 0) == WAIT_OBJECT_0 {
            return self.code().map(Some);
        }
        Ok(None)
    }

    /// `Popen.wait()`: its exit code, once it has ended.
    pub fn wait(&mut self) -> std::io::Result<i32> {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        if crate::win::wait(self.raw(), u32::MAX) != WAIT_OBJECT_0 {
            return Err(std::io::Error::last_os_error());
        }
        self.code()
    }

    /// `Popen.kill()`.
    pub fn kill(&mut self) -> std::io::Result<()> {
        crate::win::terminate(self.raw(), 1).map_err(|error| os_refusal(&error))
    }
}

impl std::os::windows::io::AsRawHandle for Detached {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        self.process.as_raw_handle()
    }
}

impl Starter for SystemStarter {
    fn run(&self, spawn: &Spawn, timeout: Duration) -> Result<i32, SpawnError> {
        self.start_listed(spawn)?.ended_within(timeout)
    }
}

impl Child {
    /// Seat R2: the child's own handle is waited on until it ends or the time is up - no 10 ms polling: its code once it
    /// ended (a code that cannot be read is -1, as `status.code()`'s None was), an error where the handle cannot be
    /// waited on, and past the timeout a kill, a wait for the end and a timeout.
    pub fn ended_within(mut self, timeout: Duration) -> Result<i32, SpawnError> {
        // A Windows wait may end up to one timer tick early: whatever is left is waited for again.
        let started = std::time::Instant::now();
        while !wait_child(&self, timeout.saturating_sub(started.elapsed()))
            .map_err(SpawnError::Os)?
        {
            if started.elapsed() >= timeout {
                let _ = self.kill();
                let _ = self.wait();
                return Err(SpawnError::Timeout);
            }
        }
        match self.try_wait() {
            Ok(Some(status)) => Ok(status.code().unwrap_or(-1)),
            Ok(None) => Err(SpawnError::Os(std::io::Error::other(
                "the child had not ended",
            ))),
            Err(error) => Err(SpawnError::Os(error)),
        }
    }
}

// ------------------------------------------------------------------------------------------------ the listed start
//
// Seat spawnfix (AUDIT-v0628 :419, AUDIT-CLASSIFY-2 P6): every v0.6.26 `subprocess.Popen` on Windows (close_fds=True,
// 3.14.10's default) hands its child a PROC_THREAD_ATTRIBUTE_HANDLE_LIST naming only the three standard streams, so no
// other inheritable handle of the parent reaches it. std's `Command` inherits every inheritable handle
// (`bInheritHandles` TRUE, no list), and its `Child` cannot be made from a handle, so the start below is std's own -
// the program found where std finds it, the command line std writes, the streams std makes, `CREATE_UNICODE_
// ENVIRONMENT` as std adds it - with the one difference: the handle list.

/// A child [`SystemStarter::start_listed`] started: what std's `Child` gives its caller - the three ends of the
/// pipes the request asked for (`stdin`, `stdout`, `stderr`, std's own pipe types made from the handles), the id, a
/// wait with and without a time limit, `try_wait` and a kill of this child only.
#[derive(Debug)]
pub struct Child {
    process: std::os::windows::io::OwnedHandle,
    _thread: std::os::windows::io::OwnedHandle,
    pid: u32,
    /// The write end of the child's standard input, where the request piped it.
    pub stdin: Option<std::process::ChildStdin>,
    /// The read end of the child's standard output, where the request piped it.
    pub stdout: Option<std::process::ChildStdout>,
    /// The read end of the child's standard error, where the request piped it.
    pub stderr: Option<std::process::ChildStderr>,
}

impl Child {
    fn raw(&self) -> windows::Win32::Foundation::HANDLE {
        use std::os::windows::io::AsRawHandle;
        windows::Win32::Foundation::HANDLE(self.process.as_raw_handle())
    }

    /// `Child::id`: the process id.
    pub fn id(&self) -> u32 {
        self.pid
    }

    fn status(&self) -> std::io::Result<std::process::ExitStatus> {
        use std::os::windows::process::ExitStatusExt;
        let mut code = 0u32;
        // SAFETY: the process handle this value owns; `code` is written by the call.
        unsafe { windows::Win32::System::Threading::GetExitCodeProcess(self.raw(), &mut code) }
            .map_err(|error| os_refusal(&error))?;
        Ok(std::process::ExitStatus::from_raw(code))
    }

    /// `Child::try_wait`: the exit status once it has ended, None while it runs.
    pub fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        self.wait_timeout(Duration::ZERO)
    }

    /// The exit status once it has ended within `limit`, None if it still runs then (`Popen.wait(timeout)` without
    /// the raise). Standard input is left as it is.
    pub fn wait_timeout(
        &mut self,
        limit: Duration,
    ) -> std::io::Result<Option<std::process::ExitStatus>> {
        use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
        // A limit past u32::MAX - 1 milliseconds is as long as Windows can wait short of INFINITE.
        let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1);
        let answer = crate::win::wait(self.raw(), millis);
        if answer == WAIT_OBJECT_0 {
            return self.status().map(Some);
        }
        if answer == WAIT_TIMEOUT {
            return Ok(None);
        }
        Err(std::io::Error::last_os_error())
    }

    /// `Child::wait`: standard input closed first (as std closes it, so a child reading it to its end can end),
    /// then the exit status once it has ended.
    pub fn wait(&mut self) -> std::io::Result<std::process::ExitStatus> {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        drop(self.stdin.take());
        if crate::win::wait(self.raw(), windows::Win32::System::Threading::INFINITE)
            != WAIT_OBJECT_0
        {
            return Err(std::io::Error::last_os_error());
        }
        self.status()
    }

    /// `Child::kill`: TerminateProcess with exit code 1; a child already ended (Windows answers access denied then)
    /// is not an error, as std has it.
    pub fn kill(&mut self) -> std::io::Result<()> {
        match crate::win::terminate(self.raw(), 1) {
            Ok(()) => Ok(()),
            Err(error) => {
                let refused = os_refusal(&error);
                if refused.raw_os_error() != Some(5) || self.try_wait().is_err() {
                    return Err(refused);
                }
                Ok(())
            }
        }
    }

    /// `Child::wait_with_output`: standard input closed, standard output and error read to their ends (together,
    /// where both are piped), then the exit status.
    pub fn wait_with_output(mut self) -> std::io::Result<std::process::Output> {
        use std::io::Read;
        drop(self.stdin.take());
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        match (self.stdout.take(), self.stderr.take()) {
            (None, None) => {}
            (Some(mut out), None) => {
                out.read_to_end(&mut stdout)?;
            }
            (None, Some(mut err)) => {
                err.read_to_end(&mut stderr)?;
            }
            (Some(mut out), Some(mut err)) => {
                let errors = std::thread::spawn(move || {
                    let mut read = Vec::new();
                    err.read_to_end(&mut read).map(|_| read)
                });
                let printed = out.read_to_end(&mut stdout);
                stderr = errors.join().map_err(|_| {
                    std::io::Error::other("the reader of standard error panicked")
                })??;
                printed?;
            }
        }
        let status = self.wait()?;
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }
}

impl std::os::windows::io::AsRawHandle for Child {
    fn as_raw_handle(&self) -> std::os::windows::io::RawHandle {
        self.process.as_raw_handle()
    }
}

/// std's refusal of a NUL in what it hands Windows (`ensure_no_nuls`).
fn no_nuls(text: &std::ffi::OsStr) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    if text.encode_wide().any(|unit| unit == 0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "nul byte found in provided data",
        ));
    }
    Ok(())
}

/// std's `fill_utf16_buf`: a call that writes a wide string into the buffer it is handed and answers its length,
/// asked again with a larger buffer while the answer does not fit; the string without its NUL.
fn fill_wide(mut call: impl FnMut(&mut [u16]) -> u32) -> std::io::Result<Vec<u16>> {
    use windows::Win32::Foundation::{GetLastError, SetLastError, WIN32_ERROR};
    let mut size = 512usize;
    loop {
        let mut buffer = vec![0u16; size];
        // SAFETY: only this thread's last error is set.
        unsafe { SetLastError(WIN32_ERROR(0)) };
        let written = call(&mut buffer) as usize;
        if written == 0 {
            // SAFETY: only this thread's last error is read.
            let last = unsafe { GetLastError() };
            if last.0 != 0 {
                return Err(std::io::Error::from_raw_os_error(last.0 as i32));
            }
            return Ok(Vec::new());
        }
        if written >= size {
            // Too small: the answer is the size it needs (with its NUL), or the buffer was filled to its end.
            size = if written == size {
                size.saturating_mul(2)
            } else {
                written
            };
            continue;
        }
        buffer.truncate(written);
        return Ok(buffer);
    }
}

/// `GetFullPathNameW` of a NUL-ended wide path, without its NUL.
fn full_path(path: &[u16]) -> std::io::Result<Vec<u16>> {
    // SAFETY: `path` is NUL-terminated and lives across the call; the buffer is the call's to fill.
    fill_wide(|buffer| unsafe {
        windows::Win32::Storage::FileSystem::GetFullPathNameW(
            windows::core::PCWSTR(path.as_ptr()),
            Some(buffer),
            None,
        )
    })
}

const SEP: u16 = b'\\' as u16;
const QUERY: u16 = b'?' as u16;
const VERBATIM: [u16; 4] = [SEP, SEP, QUERY, SEP];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// The command line `CreateProcessW` is handed, NUL-ended: [`Spawn::command_line`], with no application name - so
/// Windows finds the program as it does for `Popen` and `Process.Start`: a name with no folder in the folder of this
/// program, the current folder (unless `NoDefaultCurrentDirectoryInExePath` is set), the system folders and this
/// process's PATH - never the child's - with `.exe` added only where the name has no extension; a path with a folder
/// as it is (a relative one searched for as Windows searches); a `.bat`/`.cmd` run by `cmd.exe /c` as Windows runs it.
/// A NUL in any argument is refused, as std refused it.
fn launch_line(spawn: &Spawn) -> std::io::Result<Vec<u16>> {
    for each in &spawn.argv {
        no_nuls(std::ffi::OsStr::new(each))?;
    }
    let mut line = wide(&spawn.command_line());
    line.push(0);
    Ok(line)
}

/// std's `make_dirp`: the working folder as a NUL-ended wide string, a verbatim prefix taken off where the folder is
/// the same without it (a process's current folder takes no verbatim path).
fn working_folder(cwd: &std::path::Path) -> std::io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    no_nuls(cwd.as_os_str())?;
    let mut folder: Vec<u16> = cwd.as_os_str().encode_wide().chain([0]).collect();
    let exact = |path: &[u16]| full_path(path).is_ok_and(|full| full == path[..path.len() - 1]);
    if folder.starts_with(&wide(r"\\?\UNC")) {
        let start = r"\\?\UN".len();
        folder[start] = SEP;
        if exact(&folder[start..]) {
            return Ok(folder[start..].to_vec());
        }
        folder[start] = u16::from(b'C');
        return Ok(folder);
    }
    if folder.starts_with(&VERBATIM) && exact(&folder[4..]) {
        return Ok(folder[4..].to_vec());
    }
    Ok(folder)
}

/// The NT calls an unnamed pipe is made with (ntdll, as std 1.100's `child_pipe` makes its pipes): the `windows`
/// crate's typed NtCreateNamedPipeFile is not in its Win32 namespaces, so the three are declared here.
mod nt {
    use windows::Win32::Foundation::{HANDLE, NTSTATUS, UNICODE_STRING};
    use windows::Win32::System::IO::IO_STATUS_BLOCK;

    #[repr(C)]
    pub struct ObjectAttributes {
        pub length: u32,
        pub root_directory: HANDLE,
        pub object_name: *const UNICODE_STRING,
        pub attributes: u32,
        pub security_descriptor: *const core::ffi::c_void,
        pub security_quality_of_service: *const core::ffi::c_void,
    }

    pub const SYNCHRONIZE: u32 = 0x0010_0000;
    pub const OBJ_INHERIT: u32 = 0x0000_0002;
    pub const FILE_SHARE_READ: u32 = 1;
    pub const FILE_SHARE_WRITE: u32 = 2;
    pub const FILE_CREATE: u32 = 2;
    pub const FILE_NON_DIRECTORY_FILE: u32 = 0x40;
    pub const FILE_SYNCHRONOUS_IO_NONALERT: u32 = 0x20;

    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        pub fn NtOpenFile(
            handle: *mut HANDLE,
            access: u32,
            attributes: *const ObjectAttributes,
            status: *mut IO_STATUS_BLOCK,
            share: u32,
            options: u32,
        ) -> NTSTATUS;
        #[allow(clippy::too_many_arguments)]
        pub fn NtCreateNamedPipeFile(
            handle: *mut HANDLE,
            access: u32,
            attributes: *const ObjectAttributes,
            status: *mut IO_STATUS_BLOCK,
            share: u32,
            disposition: u32,
            options: u32,
            pipe_type: u32,
            read_mode: u32,
            completion_mode: u32,
            instances: u32,
            inbound: u32,
            outbound: u32,
            timeout: *const i64,
        ) -> NTSTATUS;
        pub fn RtlNtStatusToDosError(status: NTSTATUS) -> u32;
    }

    pub fn refused(status: NTSTATUS) -> std::io::Error {
        // SAFETY: a pure translation of a status code.
        std::io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(status) } as i32)
    }
}

/// `\Device\NamedPipe\`, opened once and kept (as std keeps its own): the folder an unnamed pipe is made in.
fn pipe_folder() -> std::io::Result<windows::Win32::Foundation::HANDLE> {
    use std::sync::atomic::AtomicPtr;
    use windows::Win32::Foundation::{GENERIC_READ, HANDLE, UNICODE_STRING};
    use windows::Win32::System::IO::IO_STATUS_BLOCK;
    static FOLDER: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());
    let known = FOLDER.load(Ordering::SeqCst);
    if !known.is_null() {
        return Ok(HANDLE(known));
    }
    let mut path: Vec<u16> = wide(r"\Device\NamedPipe\");
    let name = UNICODE_STRING {
        Length: (path.len() * 2) as u16,
        MaximumLength: (path.len() * 2) as u16,
        Buffer: windows::core::PWSTR(path.as_mut_ptr()),
    };
    let attributes = nt::ObjectAttributes {
        length: std::mem::size_of::<nt::ObjectAttributes>() as u32,
        root_directory: HANDLE::default(),
        object_name: &name,
        attributes: 0,
        security_descriptor: std::ptr::null(),
        security_quality_of_service: std::ptr::null(),
    };
    let mut status = IO_STATUS_BLOCK::default();
    let mut folder = HANDLE::default();
    // SAFETY: every pointer handed over lives across the call; the handle is kept for the life of the process.
    let opened = unsafe {
        nt::NtOpenFile(
            &mut folder,
            nt::SYNCHRONIZE | GENERIC_READ.0,
            &attributes,
            &mut status,
            nt::FILE_SHARE_READ | nt::FILE_SHARE_WRITE,
            nt::FILE_SYNCHRONOUS_IO_NONALERT,
        )
    };
    if opened.0 < 0 {
        return Err(nt::refused(opened));
    }
    match FOLDER.compare_exchange(
        std::ptr::null_mut(),
        folder.0,
        Ordering::SeqCst,
        Ordering::SeqCst,
    ) {
        Ok(_) => Ok(folder),
        Err(first) => {
            // SAFETY: the handle just opened, which another start beat to the slot.
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(folder);
            }
            Ok(HANDLE(first))
        }
    }
}

/// A pipe for one standard stream with no name, so nothing else can open it (Popen's `_winapi.CreatePipe(None, 0)` is
/// unnamed too; seat spawnfix2): made as std 1.100's `child_pipe` makes it - this process's end created in
/// `\Device\NamedPipe\` with an empty name, overlapped (what std's `ChildStdin`/`ChildStdout`/`ChildStderr` read and
/// write with), 64 KiB each way, one instance; the child's end opened relative to it, synchronous, inheritable.
/// Answers (ours, theirs).
fn stream_pipe(
    ours_readable: bool,
) -> std::io::Result<(
    std::os::windows::io::OwnedHandle,
    std::os::windows::io::OwnedHandle,
)> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, UNICODE_STRING};
    use windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
    use windows::Win32::System::IO::IO_STATUS_BLOCK;
    const CAPACITY: u32 = 64 * 1024;
    let folder = pipe_folder()?;
    let empty = UNICODE_STRING::default();
    let mut attributes = nt::ObjectAttributes {
        length: std::mem::size_of::<nt::ObjectAttributes>() as u32,
        root_directory: folder,
        object_name: &empty,
        attributes: 0,
        security_descriptor: std::ptr::null(),
        security_quality_of_service: std::ptr::null(),
    };
    let mut status = IO_STATUS_BLOCK::default();
    // 50 ms, relative (CreateNamedPipeW's default wait).
    let timeout: i64 = -50 * 10_000;
    let mut ours = HANDLE::default();
    // SAFETY: every pointer handed over lives across the call; the handle is owned below.
    let made = unsafe {
        nt::NtCreateNamedPipeFile(
            &mut ours,
            nt::SYNCHRONIZE
                | if ours_readable {
                    GENERIC_READ.0
                } else {
                    GENERIC_WRITE.0
                },
            &attributes,
            &mut status,
            if ours_readable {
                nt::FILE_SHARE_WRITE
            } else {
                nt::FILE_SHARE_READ
            },
            nt::FILE_CREATE,
            0,
            0,
            0,
            0,
            1,
            CAPACITY,
            CAPACITY,
            &timeout,
        )
    };
    if made.0 < 0 {
        return Err(nt::refused(made));
    }
    // SAFETY: the handle the call just made, owned once.
    let ours = unsafe { OwnedHandle::from_raw_handle(ours.0) };
    attributes.root_directory = HANDLE(ours.as_raw_handle());
    attributes.attributes = nt::OBJ_INHERIT;
    let mut theirs = HANDLE::default();
    // SAFETY: every pointer handed over lives across the call; the handle is owned below.
    let opened = unsafe {
        nt::NtOpenFile(
            &mut theirs,
            nt::SYNCHRONIZE
                | if ours_readable {
                    GENERIC_WRITE.0 | FILE_READ_ATTRIBUTES.0
                } else {
                    GENERIC_READ.0
                },
            &attributes,
            &mut status,
            0,
            nt::FILE_NON_DIRECTORY_FILE | nt::FILE_SYNCHRONOUS_IO_NONALERT,
        )
    };
    if opened.0 < 0 {
        return Err(nt::refused(opened));
    }
    // SAFETY: the handle the call just opened, owned once.
    let theirs = unsafe { OwnedHandle::from_raw_handle(theirs.0) };
    Ok((ours, theirs))
}

/// NUL as `Popen._get_devnull` opens it, once for the whole start (`os.open(os.devnull, os.O_RDWR)`): for reading and
/// writing, shared for both, not inheritable - each stream that asks for NUL is handed an inheritable copy of it
/// (`inheritable_copy`), so the child's NUL streams are one open NUL, as `Popen`'s are.
fn open_nul() -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    // SAFETY: a NUL-terminated name; no attributes (not inheritable); the handle is owned below.
    let nul = unsafe {
        CreateFileW(
            windows::core::w!("nul"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|error| os_refusal(&error))?;
    // SAFETY: the handle CreateFileW just opened, owned once.
    Ok(unsafe { OwnedHandle::from_raw_handle(nul.0) })
}

/// `Popen._make_inheritable`: an inheritable copy of a handle this process holds, with the same access.
fn inheritable_copy(
    handle: windows::Win32::Foundation::HANDLE,
) -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let mut copy = HANDLE::default();
    // SAFETY: a handle of this process duplicated into this process; the copy is owned below.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            handle,
            GetCurrentProcess(),
            &mut copy,
            0,
            true,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|error| os_refusal(&error))?;
    // SAFETY: the duplicate just made, owned once.
    Ok(unsafe { OwnedHandle::from_raw_handle(copy.0) })
}

/// This process's own standard handle (`GetStdHandle`), or None where it has none (NULL; `INVALID_HANDLE_VALUE` reads
/// the same here - see GROUNDWORK "Seat spawnfix2").
fn own_standard(
    which: windows::Win32::System::Console::STD_HANDLE,
) -> Option<windows::Win32::Foundation::HANDLE> {
    // SAFETY: GetStdHandle only reads this process's standard handle.
    let own = unsafe { windows::Win32::System::Console::GetStdHandle(which) }.ok()?;
    (!own.0.is_null()).then_some(own)
}

/// [`Stream::Own`]: this process's own standard stream as an inheritable copy, or no handle where it has none.
fn stream_own(
    which: windows::Win32::System::Console::STD_HANDLE,
) -> std::io::Result<Option<std::os::windows::io::OwnedHandle>> {
    own_standard(which).map(inheritable_copy).transpose()
}

/// [`Stream::Inherit`], as `Popen._get_handles` hands a stream it is not given: this process's own as an inheritable
/// copy; where it has none, `CreatePipe(None, 0)`, its other end closed at once and the child's end (the read end
/// for standard input, the write end otherwise) handed as an inheritable copy.
fn stream_inherited(
    which: windows::Win32::System::Console::STD_HANDLE,
    input: bool,
) -> std::io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    if let Some(own) = own_standard(which) {
        return inheritable_copy(own);
    }
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both ends are written by the call and owned below, each closed once.
    unsafe { windows::Win32::System::Pipes::CreatePipe(&mut read, &mut write, None, 0) }
        .map_err(|error| os_refusal(&error))?;
    // SAFETY: the two ends CreatePipe just made, each owned once.
    let (read, write) = unsafe {
        (
            OwnedHandle::from_raw_handle(read.0),
            OwnedHandle::from_raw_handle(write.0),
        )
    };
    let (kept, closed) = if input { (read, write) } else { (write, read) };
    drop(closed);
    inheritable_copy(HANDLE(kept.as_raw_handle()))
}

/// `Popen._filter_handle_list`: no empty slot, no handle twice, and no console pseudo-handle (its low two bits set
/// and a character device), which a handle list refuses.
fn listed_handles(
    handles: &[windows::Win32::Foundation::HANDLE],
) -> Vec<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_CHAR, GetFileType};
    let mut listed: Vec<windows::Win32::Foundation::HANDLE> = Vec::new();
    for handle in handles {
        if handle.0.is_null() || listed.contains(handle) {
            continue;
        }
        // SAFETY: GetFileType only asks the type of a handle this process holds.
        let console =
            handle.0 as usize & 0x3 == 0x3 && unsafe { GetFileType(*handle) } == FILE_TYPE_CHAR;
        if !console {
            listed.push(*handle);
        }
    }
    listed
}

/// One `CreateProcessW`, with no application name (the command line names the program): with `listed` an attribute
/// list holding `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` of exactly those handles and `bInheritHandles` TRUE; with `listed`
/// empty no list and `bInheritHandles` FALSE, as `Popen` with close_fds=True starts a child it hands no stream - or
/// TRUE where `every_handle` asks for .NET's start. `streams` go to STARTF_USESTDHANDLES where any is set.
struct Creation<'a> {
    line: &'a mut [u16],
    flags: u32,
    environment: Option<&'a [u16]>,
    folder: Option<&'a [u16]>,
    streams: [windows::Win32::Foundation::HANDLE; 3],
    listed: &'a [windows::Win32::Foundation::HANDLE],
    /// `bInheritHandles` TRUE with no list: every inheritable handle (.NET's `Process.Start`).
    every_handle: bool,
}

fn create_listed(
    creation: Creation<'_>,
) -> windows::core::Result<windows::Win32::System::Threading::PROCESS_INFORMATION> {
    use windows::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
        STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute,
    };
    use windows::core::{PCWSTR, PWSTR};
    let Creation {
        line,
        mut flags,
        environment,
        folder,
        streams,
        listed,
        every_handle,
    } = creation;
    let mut startup = STARTUPINFOEXW {
        StartupInfo: place::startup(),
        ..Default::default()
    };
    if streams.iter().any(|each| !each.0.is_null()) {
        startup.StartupInfo.dwFlags |= STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = streams[0];
        startup.StartupInfo.hStdOutput = streams[1];
        startup.StartupInfo.hStdError = streams[2];
    }
    // The attribute list: its size asked first (the call that asks fails by design), then made in a buffer of
    // pointers (aligned as the list must be).
    let mut buffer: Vec<usize> = Vec::new();
    let mut list = LPPROC_THREAD_ATTRIBUTE_LIST(std::ptr::null_mut());
    if !listed.is_empty() {
        let mut size = 0usize;
        // SAFETY: a size query; nothing is written but `size`.
        let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
        buffer = vec![0usize; size.div_ceil(std::mem::size_of::<usize>()).max(1)];
        list = LPPROC_THREAD_ATTRIBUTE_LIST(buffer.as_mut_ptr().cast());
        // SAFETY: `buffer` holds at least `size` bytes and outlives the list, which is deleted below.
        unsafe { InitializeProcThreadAttributeList(Some(list), 1, None, &mut size) }?;
        // SAFETY: the handle array outlives the list (CreateProcessW reads it); its size is the array's.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(listed.as_ptr().cast()),
                std::mem::size_of_val(listed),
                None,
                None,
            )
        };
        if let Err(error) = updated {
            // SAFETY: the list initialised above, deleted once.
            unsafe { DeleteProcThreadAttributeList(list) };
            return Err(error);
        }
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = list;
        flags |= EXTENDED_STARTUPINFO_PRESENT.0;
    }
    let mut started = PROCESS_INFORMATION::default();
    CREATED_FLAGS.store(flags, Ordering::SeqCst);
    // SAFETY: every buffer handed over lives across the call and is NUL-terminated (the environment block twice);
    // `line` is writable, as CreateProcessW asks; `startup` is a STARTUPINFOEXW where EXTENDED_STARTUPINFO_PRESENT
    // says so and its leading STARTUPINFOW otherwise (its cb says which); `started` is written by the call.
    let made = unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            every_handle || !listed.is_empty(),
            PROCESS_CREATION_FLAGS(flags),
            environment.map(|block| block.as_ptr().cast()),
            folder.map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
            (&raw const startup).cast(),
            &mut started,
        )
    };
    if !listed.is_empty() {
        // SAFETY: the list initialised above, deleted once; `buffer` is dropped after it.
        unsafe { DeleteProcThreadAttributeList(list) };
    }
    drop(buffer);
    made.map(|()| started)
}

impl SystemStarter {
    /// [`SystemStarter::start_listed_guarded`] with the real-engine guard of this crate's own tests and
    /// `CAR_NO_REAL_ENGINE` only.
    pub fn start_listed(&self, spawn: &Spawn) -> Result<Child, SpawnError> {
        self.start_listed_guarded(spawn, false)
    }

    /// Start `spawn` and hand back its [`Child`]: `subprocess.Popen(argv, ..., close_fds=True)` with its streams
    /// (NUL, this process's own, or a pipe the caller reads or writes): `CreateProcessW` with no application name and
    /// [`Spawn::command_line`] (Windows finds the program, as for `Popen` - see `launch_line`), the request's
    /// environment block, working folder and flags (always with `CREATE_NO_WINDOW` and `CREATE_UNICODE_ENVIRONMENT`),
    /// and `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` naming the child's stream handles and nothing else, so no other
    /// inheritable handle of this process reaches it (with no stream handed at all, nothing is inherited). NUL is
    /// opened once for every stream that asks for it; a stream of this process's own that it does not have is a pipe
    /// whose other end is closed ([`Stream::Inherit`]) or none ([`Stream::Own`]). The child's ends are closed here
    /// once it is started, so ours sees a stream's end when the child closes its. Where the real-engine guard is on
    /// (`test`, this crate's tests or `CAR_NO_REAL_ENGINE`), this PC's Codex engine or app is refused as a program that
    /// is not there.
    pub fn start_listed_guarded(&self, spawn: &Spawn, test: bool) -> Result<Child, SpawnError> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Console::{
            STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        use windows::Win32::System::Threading::CREATE_UNICODE_ENVIRONMENT;
        if spawn.argv.is_empty() {
            return Err(SpawnError::Os(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "no program",
            )));
        }
        let on = test || cfg!(test) || crate::realengine::switched();
        if crate::realengine::start_refused(on, &spawn.argv) {
            return Err(SpawnError::Os(std::io::Error::from_raw_os_error(2)));
        }
        let mut line = launch_line(spawn).map_err(SpawnError::Os)?;
        let block = match &spawn.env {
            Some(env) => {
                for (name, value) in env {
                    no_nuls(name).map_err(SpawnError::Os)?;
                    no_nuls(value).map_err(SpawnError::Os)?;
                }
                Some(environment_block(env))
            }
            None => None,
        };
        let folder = spawn
            .cwd
            .as_deref()
            .map(working_folder)
            .transpose()
            .map_err(SpawnError::Os)?;
        // The three streams: the child's end of each (kept here until the start, then closed) and ours of a pipe.
        let streams_asked = [spawn.stdin, spawn.stdout, spawn.stderr];
        let nul = if streams_asked.contains(&Stream::Null) {
            Some(open_nul().map_err(SpawnError::Os)?)
        } else {
            None
        };
        let mut theirs: Vec<Option<OwnedHandle>> = Vec::with_capacity(3);
        let mut ours: [Option<OwnedHandle>; 3] = [None, None, None];
        for (slot, (stream, which)) in streams_asked
            .into_iter()
            .zip([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE])
            .enumerate()
        {
            let input = slot == 0;
            let made = match stream {
                // `nul` is open wherever a stream asks for it.
                Stream::Null => nul
                    .as_ref()
                    .map(|nul| inheritable_copy(HANDLE(nul.as_raw_handle())))
                    .transpose(),
                Stream::Inherit => stream_inherited(which, input).map(Some),
                Stream::Own => stream_own(which),
                Stream::Piped => stream_pipe(!input).map(|(mine, child)| {
                    ours[slot] = Some(mine);
                    Some(child)
                }),
            };
            theirs.push(made.map_err(SpawnError::Os)?);
        }
        // `Popen` closes its own NUL once the copies are made (the copies are the child's).
        drop(nul);
        let streams: [HANDLE; 3] = std::array::from_fn(|slot| {
            theirs[slot]
                .as_ref()
                .map_or(HANDLE(std::ptr::null_mut()), |handle| {
                    HANDLE(handle.as_raw_handle())
                })
        });
        // .NET's start lists nothing and inherits everything; Popen's lists the child's streams only.
        let listed = if spawn.every_handle {
            Vec::new()
        } else {
            listed_handles(&streams)
        };
        let flags = spawn.flags();
        LAST_FLAGS.store(flags, Ordering::SeqCst);
        let made = create_listed(Creation {
            line: &mut line,
            flags: flags | CREATE_UNICODE_ENVIRONMENT.0,
            environment: block.as_deref(),
            folder: folder.as_deref(),
            streams,
            listed: &listed,
            every_handle: spawn.every_handle,
        });
        // The child's ends are its own now (or nobody's): closed here, so ours sees the end when the child closes its.
        drop(theirs);
        let started = made.map_err(|error| SpawnError::Os(os_refusal(&error)))?;
        // SAFETY: the two handles CreateProcessW gave, each owned once from here on.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(started.hProcess.0),
                OwnedHandle::from_raw_handle(started.hThread.0),
            )
        };
        let [stdin, stdout, stderr] = ours;
        Ok(Child {
            process,
            _thread: thread,
            pid: started.dwProcessId,
            stdin: stdin.map(std::process::ChildStdin::from),
            stdout: stdout.map(std::process::ChildStdout::from),
            stderr: stderr.map(std::process::ChildStderr::from),
        })
    }
}

/// An inheritable marker a child can look for: the proof that a start hands its child a handle of this process that is
/// not one of its streams, or does not (seat spawnfix2: the .NET launchers' start against Popen's). Tests use it; no
/// product code makes one.
pub mod marker {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::{GetHandleInformation, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

    /// An inheritable, unnamed, manual-reset event, not set - made after 4096 events of no use, so its value is far
    /// past any a newly started child holds of its own (a child's handle of the same value would read as inherited).
    pub struct Marker {
        event: OwnedHandle,
        _fillers: Vec<OwnedHandle>,
    }

    fn event(inheritable: bool) -> std::io::Result<OwnedHandle> {
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: inheritable.into(),
        };
        // SAFETY: attributes that live across the call; the handle is owned below.
        let made = unsafe {
            CreateEventW(
                Some(&attributes),
                true,
                false,
                windows::core::PCWSTR::null(),
            )
        }
        .map_err(|error| super::os_refusal(&error))?;
        // SAFETY: the handle CreateEventW just made, owned once.
        Ok(unsafe { OwnedHandle::from_raw_handle(made.0) })
    }

    impl Marker {
        pub fn new() -> std::io::Result<Marker> {
            let fillers = (0..4096)
                .map(|_| event(false))
                .collect::<std::io::Result<Vec<_>>>()?;
            Ok(Marker {
                event: event(true)?,
                _fillers: fillers,
            })
        }

        /// The handle's value, for the child to be told.
        pub fn value(&self) -> usize {
            self.event.as_raw_handle() as usize
        }

        /// Whether a child set it (found it as a handle of its own).
        pub fn is_set(&self) -> bool {
            // SAFETY: the marker's own event, asked without waiting.
            unsafe { WaitForSingleObject(HANDLE(self.event.as_raw_handle()), 0) == WAIT_OBJECT_0 }
        }
    }

    /// In the child: whether `value` is a handle of this process, and if so the parent's marker - set it.
    pub fn mark_inherited(value: usize) -> bool {
        let handle = HANDLE(value as *mut core::ffi::c_void);
        let mut flags = 0u32;
        // SAFETY: only asks whether the value is a handle of this process.
        let valid = unsafe { GetHandleInformation(handle, &mut flags) }.is_ok();
        if valid {
            // SAFETY: an event the parent handed down, if it is one; anything else refuses the call.
            let _ = unsafe { SetEvent(handle) };
        }
        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_taken_from_the_environment_is_answered_once_and_gone() {
        let name = format!("CAR_PLATFORM_TAKE_TEST_{}", std::process::id());
        // SAFETY: a variable of this test's own name, which no other test reads.
        unsafe { std::env::set_var(&name, "1") };
        assert_eq!(take_from_environment(&name).as_deref(), Some("1"));
        assert!(std::env::var_os(&name).is_none());
        assert_eq!(take_from_environment(&name), None);
    }
}
