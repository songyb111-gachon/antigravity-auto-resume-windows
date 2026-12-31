//! The listed start hands its child only its three stream handles, as v0.6.26's `subprocess.Popen(..., close_fds=True)`
//! does (seat spawnfix, AUDIT-v0628 :419), and starts it as `Popen` starts it (seat spawnfix2): no application name, so
//! Windows finds the program from the `list2cmdline` command line (or .NET's quoted one), one NUL for every stream on
//! NUL, and a stream of this process's own that it does not have handed as a pipe whose other end is closed.
//!
//! A test binary of its own: the proof makes an inheritable event, and a std `Command` start on another thread at that
//! moment would inherit it too, so the tests here run one at a time (`ONE`). The child is this binary again in its
//! `helper` role (an ignored test run by name, its role in `CAR_LISTED_HELPER` or a `car-role=` argument); what it says
//! on standard output comes after `MARK` (libtest says a line of its own first). Every wait has a time limit, so a
//! stream that never ends fails the test instead of holding it.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use car_platform::cmdline::list2cmdline;
use car_platform::spawn::{
    CREATE_NO_WINDOW, Child, Spawn, SpawnError, Stream, SystemStarter, last_created_flags,
    last_started_flags,
};
use windows::Win32::Foundation::{CloseHandle, GetHandleInformation, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

const ROLE: &str = "CAR_LISTED_HELPER";
const MARK: &str = "\u{1}car-listed\u{1}";
static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A `name=value` argument this run was given after the test's own words.
fn argument(name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    std::env::args().find_map(|each| each.strip_prefix(&prefix).map(str::to_owned))
}

/// The child: one role, chosen by `CAR_LISTED_HELPER` or a `car-role=` argument.
#[test]
#[ignore = "the child the proofs start, never a test of its own"]
fn helper() {
    let Some(role) = argument("car-role").or_else(|| std::env::var(ROLE).ok()) else {
        return;
    };
    // The roles that answer in a file (their standard output may be none, or a pipe nobody reads).
    match role.as_str() {
        "stdkind" => {
            let to = argument("car-to").unwrap();
            std::fs::write(to, standard_kinds()).unwrap();
            std::process::exit(0);
        }
        "marker" => {
            // Whether the parent's marker reached this process; said in a file (this child may have no stream).
            let value: usize = argument("car-marker").unwrap().parse().unwrap();
            let found = car_platform::spawn::marker::mark_inherited(value);
            std::fs::write(
                argument("car-to").unwrap(),
                if found {
                    "inherited\n"
                } else {
                    "not inherited\n"
                },
            )
            .unwrap();
            std::process::exit(0);
        }
        "parentless-marker" => {
            // With no standard handle and every stream its own, the start hands nothing (bInheritHandles FALSE): a
            // marker this parent makes does not reach the child.
            let marker = car_platform::spawn::marker::Marker::new().unwrap();
            let argv = helper_argv(&[
                "car-role=marker",
                &format!("car-marker={}", marker.value()),
                &format!("car-to={}", argument("car-to").unwrap()),
            ]);
            if let Ok(mut child) = SystemStarter.start_listed(&Spawn::new(argv).with_streams(
                Stream::Own,
                Stream::Own,
                Stream::Own,
            )) {
                let _ = child.wait_timeout(Duration::from_secs(60));
                let _ = child.kill();
            }
            std::process::exit(0);
        }
        "outlive" => {
            // Start a child that outlives this one (no stream of its own asked), say its id, and end at once.
            let child = SystemStarter
                .start_listed(&Spawn::new(helper_argv(&["car-role=hang"])))
                .unwrap();
            let mut out = std::io::stdout().lock();
            write!(out, "{MARK}{}", child.id()).unwrap();
            out.flush().unwrap();
            std::process::exit(0);
        }
        "parentless" => {
            // Started with no standard handle at all: start `stdkind` with the streams the test names, and wait.
            let to = argument("car-to").unwrap();
            let streams: Vec<Stream> = argument("car-streams")
                .unwrap()
                .split(',')
                .map(|each| match each {
                    "inherit" => Stream::Inherit,
                    "own" => Stream::Own,
                    "null" => Stream::Null,
                    _ => Stream::Piped,
                })
                .collect();
            let argv = helper_argv(&["car-role=stdkind", &format!("car-to={to}")]);
            let said = match SystemStarter
                .start_listed(&Spawn::new(argv).with_streams(streams[0], streams[1], streams[2]))
            {
                Ok(mut child) => {
                    drop(child.stdin.take());
                    let _ = child.wait_timeout(Duration::from_secs(60));
                    let _ = child.kill();
                    None
                }
                Err(error) => Some(format!("error={error}")),
            };
            if let Some(said) = said {
                std::fs::write(to, said).unwrap();
            }
            std::process::exit(0);
        }
        "pick" => {
            // Start the program `CAR_LISTED_PICK` names in its `where` role (its own environment, or one whose PATH is
            // `CAR_LISTED_PICK_PATH`): which file ran, or Windows' refusal.
            let pick = std::env::var("CAR_LISTED_PICK").unwrap();
            let mut argv = helper_argv(&["car-role=where"]);
            argv[0] = pick;
            let mut spawn =
                Spawn::new(argv).with_streams(Stream::Null, Stream::Piped, Stream::Null);
            if let Ok(path) = std::env::var("CAR_LISTED_PICK_PATH") {
                let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
                    .filter(|(name, _)| !name.eq_ignore_ascii_case("PATH"))
                    .collect();
                env.push(("PATH".into(), path.into()));
                spawn = spawn.with_env(env);
            }
            let answer = match SystemStarter.start_listed(&spawn) {
                Ok(child) => {
                    let printed = output(child);
                    String::from_utf8(said(&printed.stdout)).unwrap()
                }
                Err(SpawnError::Os(error)) => format!("error={:?}", error.raw_os_error()),
                Err(error) => format!("error={error}"),
            };
            let mut out = std::io::stdout().lock();
            out.write_all(MARK.as_bytes()).unwrap();
            out.write_all(answer.as_bytes()).unwrap();
            out.flush().unwrap();
            std::process::exit(0);
        }
        _ => {}
    }
    let mut out = std::io::stdout().lock();
    out.write_all(MARK.as_bytes()).unwrap();
    match role.as_str() {
        // Whether the handle value the parent names is a handle here, and if so the parent's event: set it.
        "handle" => {
            let value: usize = std::env::var("CAR_LISTED_HANDLE").unwrap().parse().unwrap();
            let handle = HANDLE(value as *mut core::ffi::c_void);
            let mut flags = 0u32;
            // SAFETY: only asks whether the value is a handle of this process.
            let valid = unsafe { GetHandleInformation(handle, &mut flags) }.is_ok();
            if valid {
                // SAFETY: an event the parent handed down, if it is one; anything else refuses the call.
                let _ = unsafe { SetEvent(handle) };
            }
            write!(out, "{}", if valid { "valid" } else { "invalid" }).unwrap();
        }
        // Standard input to its end, back on standard output; its length on standard error.
        "echo" => {
            let mut input = Vec::new();
            std::io::stdin().lock().read_to_end(&mut input).unwrap();
            out.write_all(&input).unwrap();
            write!(std::io::stderr(), "apart {}", input.len()).unwrap();
        }
        // A mebibyte to each of standard output and error, in turns, so a parent that reads one only is stuck.
        "big" => {
            let mut err = std::io::stderr().lock();
            for _ in 0..256 {
                out.write_all(&[b'o'; 4096]).unwrap();
                err.write_all(&[b'e'; 4096]).unwrap();
            }
        }
        // What the child was given.
        "report" => {
            // SAFETY: the process's own command line, read once.
            let line =
                unsafe { windows::Win32::System::Environment::GetCommandLineW().to_string() }
                    .unwrap();
            let args: Vec<String> = std::env::args().skip(5).collect();
            writeln!(out, "line={line}").unwrap();
            writeln!(out, "args={args:?}").unwrap();
            writeln!(
                out,
                "value={}",
                std::env::var("CAR_LISTED_VALUE").unwrap_or_else(|_| "<unset>".into())
            )
            .unwrap();
            writeln!(out, "cwd={}", std::env::current_dir().unwrap().display()).unwrap();
        }
        "hang" => std::thread::sleep(Duration::from_secs(60)),
        // Whether this console program has a console window, and whether the console is its own (CREATE_NO_WINDOW
        // gives it a new console with no window; without it, it would share its parent's - whose window, where the
        // parent has one, is already there, so the check shows none).
        "console" => {
            // SAFETY: only asks this process's console window.
            let window = unsafe { windows::Win32::System::Console::GetConsoleWindow() };
            let mut attached = [0u32; 8];
            // SAFETY: the list is written into this array, its length given.
            let sharing =
                unsafe { windows::Win32::System::Console::GetConsoleProcessList(&mut attached) };
            write!(
                out,
                "{}, {}",
                if window.0.is_null() {
                    "no window"
                } else {
                    "window"
                },
                if sharing == 1 {
                    "its own console"
                } else {
                    "a shared console"
                }
            )
            .unwrap();
        }
        // Which file this is.
        "where" => write!(out, "{}", std::env::current_exe().unwrap().display()).unwrap(),
        _ => {}
    }
    out.flush().unwrap();
    drop(out);
    let code = std::env::var("CAR_LISTED_CODE")
        .ok()
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    std::process::exit(code);
}

/// What this process was handed as its three standard streams, one `name=value` per line: each handle's kind (`none`,
/// `pipe`, `console` - a console of its own, which a console program started with `CREATE_NO_WINDOW` and no handle is
/// given - `char` for NUL, `disk`, `other`), whether two of them are one open file (`CompareObjectHandles`), what a one-byte
/// write to standard input and to standard error does, and what a read of standard input reads (`eof` for nothing).
fn standard_kinds() -> String {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::CompareObjectHandles;
    use windows::Win32::Storage::FileSystem::{
        FILE_TYPE_CHAR, FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType, ReadFile, WriteFile,
    };
    let handles = [
        HANDLE(std::io::stdin().as_raw_handle()),
        HANDLE(std::io::stdout().as_raw_handle()),
        HANDLE(std::io::stderr().as_raw_handle()),
    ];
    let mut said = String::new();
    for (name, handle) in ["in", "out", "err"].iter().zip(handles) {
        let kind = if handle.0.is_null() {
            "none"
        } else {
            // SAFETY: only asks the type of a handle this process was handed.
            match unsafe { GetFileType(handle) } {
                FILE_TYPE_PIPE => "pipe",
                FILE_TYPE_CHAR if console(handle) => "console",
                FILE_TYPE_CHAR => "char",
                FILE_TYPE_DISK => "disk",
                _ => "other",
            }
        };
        said.push_str(&format!("{name}={kind}\n"));
    }
    let same = |a: HANDLE, b: HANDLE| {
        // SAFETY: compares two handles this process holds.
        !a.0.is_null() && !b.0.is_null() && unsafe { CompareObjectHandles(a, b) }.as_bool()
    };
    said.push_str(&format!("same_in_out={}\n", same(handles[0], handles[1])));
    said.push_str(&format!("same_out_err={}\n", same(handles[1], handles[2])));
    let write = |handle: HANDLE| {
        if handle.0.is_null() {
            return "none".to_owned();
        }
        let mut written = 0u32;
        // SAFETY: one byte written through a handle this process was handed.
        match unsafe { WriteFile(handle, Some(b"x"), Some(&mut written), None) } {
            Ok(()) => "ok".to_owned(),
            Err(error) => format!("fail {}", win32(&error)),
        }
    };
    said.push_str(&format!("write_in={}\n", write(handles[0])));
    said.push_str(&format!("write_err={}\n", write(handles[2])));
    let read = if handles[0].0.is_null() {
        "none".to_owned()
    } else if console(handles[0]) {
        // Nobody types into a console no window shows: a read would never end.
        "console".to_owned()
    } else {
        let mut buffer = [0u8; 16];
        let mut read = 0u32;
        // SAFETY: a read into this function's buffer through a handle this process was handed.
        match unsafe { ReadFile(handles[0], Some(&mut buffer), Some(&mut read), None) } {
            Ok(()) if read == 0 => "eof".to_owned(),
            Ok(()) => format!("data {read}"),
            // ERROR_BROKEN_PIPE: the writer's end is closed, nothing will come.
            Err(error) if win32(&error) == 109 => "eof".to_owned(),
            Err(error) => format!("fail {}", win32(&error)),
        }
    };
    said.push_str(&format!("read_in={read}\n"));
    said
}

/// Whether a handle is a console's (GetConsoleMode answers only for one).
fn console(handle: HANDLE) -> bool {
    let mut mode = windows::Win32::System::Console::CONSOLE_MODE::default();
    // SAFETY: only asks the mode of a handle this process holds.
    unsafe { windows::Win32::System::Console::GetConsoleMode(handle, &mut mode) }.is_ok()
}

/// A Windows error's own code.
fn win32(error: &windows::core::Error) -> u32 {
    (error.code().0 as u32) & 0xFFFF
}

fn exe() -> String {
    std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

fn helper_argv(extra: &[&str]) -> Vec<String> {
    let mut argv = vec![
        exe(),
        "--ignored".into(),
        "--exact".into(),
        "helper".into(),
        "--quiet".into(),
    ];
    argv.extend(extra.iter().map(|each| (*each).to_owned()));
    argv
}

fn environment(role: &str, extra: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    env.push((ROLE.into(), role.into()));
    for (name, value) in extra {
        env.push(((*name).into(), (*value).into()));
    }
    env
}

fn helping(role: &str, extra: &[(&str, &str)]) -> Spawn {
    Spawn::new(helper_argv(&[])).with_env(environment(role, extra))
}

/// What the helper said after its mark.
fn said(printed: &[u8]) -> Vec<u8> {
    let mark = MARK.as_bytes();
    let at = printed
        .windows(mark.len())
        .position(|window| window == mark)
        .unwrap_or_else(|| panic!("no mark in {:?}", String::from_utf8_lossy(printed)));
    printed[at + mark.len()..].to_vec()
}

/// `work` on a thread of its own, failed if it has not ended in `seconds`.
fn within<T: Send + 'static>(seconds: u64, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(work());
    });
    receive
        .recv_timeout(Duration::from_secs(seconds))
        .unwrap_or_else(|_| panic!("not done in {seconds} s: a stream that never ended"))
}

fn output(child: Child) -> std::process::Output {
    within(60, move || child.wait_with_output().unwrap())
}

/// An inheritable, unnamed, manual-reset event, not set - made after 4096 handles of no use, so its value is far past
/// any a newly started child holds of its own (a child's handle of the same value would read as "valid"). Answers the
/// event and the fillers, to be closed when the test ends.
fn inheritable_event() -> (HANDLE, Vec<HANDLE>) {
    let fillers: Vec<HANDLE> = (0..4096)
        .map(|_| {
            // SAFETY: an unnamed, non-inheritable event of the test's own, closed by the caller.
            unsafe { CreateEventW(None, true, false, windows::core::PCWSTR::null()) }.unwrap()
        })
        .collect();
    let inherit = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    // SAFETY: attributes that live across the call; the handle is closed by the caller.
    let event = unsafe { CreateEventW(Some(&inherit), true, false, windows::core::PCWSTR::null()) }
        .unwrap();
    (event, fillers)
}

fn is_set(event: HANDLE) -> bool {
    // SAFETY: the test's own event, asked without waiting.
    let answer = unsafe { WaitForSingleObject(event, 0) };
    answer == WAIT_OBJECT_0
}

#[test]
fn a_listed_child_does_not_hold_an_inheritable_handle_of_its_parent_and_a_std_child_does() {
    let _one = one();
    let (event, fillers) = inheritable_event();
    assert!(
        event.0 as usize > 4096 * 4,
        "the event's value is past the fillers'"
    );
    let value = (event.0 as usize).to_string();

    // The control: std's Command hands the child every inheritable handle - the value is a handle there, the parent's
    // event, which the child sets.
    let printed = within(60, {
        let value = value.clone();
        move || {
            std::process::Command::new(exe())
                .args(["--ignored", "--exact", "helper", "--quiet"])
                .env(ROLE, "handle")
                .env("CAR_LISTED_HANDLE", &value)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .unwrap()
        }
    });
    assert_eq!(said(&printed.stdout), b"valid");
    assert!(is_set(event), "the std child set the parent's event");
    // SAFETY: the test's own event.
    unsafe { windows::Win32::System::Threading::ResetEvent(event) }.unwrap();

    // The listed start, every kind of stream: the value is not a handle in the child, and the event stays unset.
    for streams in [
        [Stream::Piped, Stream::Piped, Stream::Piped],
        [Stream::Null, Stream::Piped, Stream::Null],
        [Stream::Null, Stream::Piped, Stream::Inherit],
    ] {
        let child = SystemStarter
            .start_listed(
                &helping("handle", &[("CAR_LISTED_HANDLE", &value)])
                    .with_streams(streams[0], streams[1], streams[2]),
            )
            .unwrap();
        let printed = output(child);
        assert_eq!(said(&printed.stdout), b"invalid", "{streams:?}");
        assert!(
            !is_set(event),
            "{streams:?}: the listed child reached the event"
        );
        assert_eq!(printed.status.code(), Some(0));
    }
    // SAFETY: the test's own events, each closed once.
    unsafe {
        CloseHandle(event).unwrap();
        for filler in fillers {
            CloseHandle(filler).unwrap();
        }
    }
}

#[test]
fn the_three_streams_carry_what_they_carry_and_end_when_the_child_ends_them() {
    let _one = one();
    // An echo: what is written comes back on standard output, standard error apart.
    let mut child = SystemStarter
        .start_listed(&helping("echo", &[]).with_streams(
            Stream::Piped,
            Stream::Piped,
            Stream::Piped,
        ))
        .unwrap();
    let mut input = child.stdin.take().expect("a pipe to write");
    input.write_all("hello, 세계\n".as_bytes()).unwrap();
    drop(input);
    let printed = output(child);
    assert_eq!(said(&printed.stdout), "hello, 세계\n".as_bytes());
    assert_eq!(printed.stderr, b"apart 14");
    assert_eq!(printed.status.code(), Some(0));

    // A mebibyte in, while the child's answer is read: the writer needs the reader.
    let mut child = SystemStarter
        .start_listed(&helping("echo", &[]).with_streams(
            Stream::Piped,
            Stream::Piped,
            Stream::Null,
        ))
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut answer = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut read = Vec::new();
        answer.read_to_end(&mut read).map(|_| read)
    });
    let big: Vec<u8> = (0..1024 * 1024).map(|at| (at % 251) as u8).collect();
    let sent = big.clone();
    within(60, move || {
        input.write_all(&sent).unwrap();
    });
    let read = within(60, move || reader.join().unwrap().unwrap());
    assert_eq!(said(&read), big);
    let status = within(60, move || child.wait().unwrap());
    assert_eq!(status.code(), Some(0));

    // A mebibyte out on each of standard output and error in turns: both drained together.
    let child = SystemStarter
        .start_listed(&helping("big", &[]).with_streams(Stream::Null, Stream::Piped, Stream::Piped))
        .unwrap();
    let printed = output(child);
    assert_eq!(said(&printed.stdout), vec![b'o'; 1024 * 1024]);
    assert_eq!(printed.stderr, vec![b'e'; 1024 * 1024]);

    // `wait` closes standard input first, as std's does: a child reading it to its end then ends.
    let mut child = SystemStarter
        .start_listed(&helping("echo", &[]).with_streams(Stream::Piped, Stream::Null, Stream::Null))
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"x").unwrap();
    let status = within(60, move || child.wait().unwrap());
    assert_eq!(status.code(), Some(0));

    // Standard input on NUL reads its end at once.
    let child = SystemStarter
        .start_listed(&helping("echo", &[]).with_streams(
            Stream::Null,
            Stream::Piped,
            Stream::Piped,
        ))
        .unwrap();
    let printed = output(child);
    assert_eq!(said(&printed.stdout), b"");
    assert_eq!(printed.stderr, b"apart 0");
}

#[test]
fn exit_codes_waits_and_a_kill_of_a_hung_child() {
    let _one = one();
    let child = SystemStarter
        .start_listed(&helping("", &[("CAR_LISTED_CODE", "7")]))
        .unwrap();
    assert_eq!(output(child).status.code(), Some(7));
    let mut child = SystemStarter
        .start_listed(&helping("", &[("CAR_LISTED_CODE", "-5")]))
        .unwrap();
    assert_eq!(within(60, move || child.wait().unwrap()).code(), Some(-5));

    let mut child = SystemStarter.start_listed(&helping("hang", &[])).unwrap();
    assert!(child.id() > 0);
    assert_eq!(child.try_wait().unwrap(), None);
    assert_eq!(
        child.wait_timeout(Duration::from_millis(200)).unwrap(),
        None
    );
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(1));
    // A kill of a child that has ended is no error, and its status stays.
    child.kill().unwrap();
    assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(1));
}

#[test]
fn what_the_child_is_given_is_what_popen_gives_it() {
    let _one = one();
    let folder = scratch("given");
    let args = [
        "plain",
        "two words",
        "",
        r#"quote " inside"#,
        r"back\slash\",
        r#"\\"\"#,
        "탭\tand 한국어",
        "%PATH%",
    ];
    let argv = helper_argv(&args);
    let value = "값 ünïcode";

    for quoted in [false, true] {
        let mut spawn = Spawn::new(argv.clone())
            .with_env(environment("report", &[("CAR_LISTED_VALUE", value)]))
            .with_cwd(&folder)
            .with_streams(Stream::Null, Stream::Piped, Stream::Null);
        if quoted {
            spawn = spawn.with_program_quoted();
        }
        let listed = SystemStarter.start_listed(&spawn).unwrap();
        let listed = String::from_utf8(said(&output(listed).stdout)).unwrap();
        assert_eq!(
            last_started_flags(),
            CREATE_NO_WINDOW,
            "the flags the request asked"
        );
        // The arguments, the environment and the working folder as std's Command hands them.
        let std_said = within(60, {
            let argv = argv.clone();
            let folder = folder.clone();
            move || {
                std::process::Command::new(&argv[0])
                    .raw_arg(list2cmdline(&argv[1..]))
                    .env_clear()
                    .envs(environment("report", &[("CAR_LISTED_VALUE", value)]))
                    .current_dir(&folder)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .output()
                    .unwrap()
            }
        });
        let std_said = String::from_utf8(said(&std_said.stdout)).unwrap();
        let without_line = |text: &str| {
            text.lines()
                .filter(|line| !line.starts_with("line="))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(without_line(&listed), without_line(&std_said));
        assert!(listed.contains(&format!("args={args:?}")), "{listed}");
        assert!(listed.contains(&format!("value={value}")), "{listed}");
        // The command line itself: `list2cmdline` of the whole list, as `Popen` writes it (the program quoted only
        // where it must be); .NET's form quotes the program always.
        let line = if quoted {
            format!("\"{}\" {}", argv[0], list2cmdline(&argv[1..]))
        } else {
            list2cmdline(&argv)
        };
        assert!(
            listed.contains(&format!("line={line}\n")),
            "{quoted}: {listed}"
        );
    }
    // .NET's form: the program trimmed, and left as it is where it is quoted already.
    assert_eq!(
        Spawn::new([" C:\\a b\\x.exe ", "1"])
            .with_program_quoted()
            .command_line(),
        "\"C:\\a b\\x.exe\" 1"
    );
    assert_eq!(
        Spawn::new(["\"C:\\x.exe\""])
            .with_program_quoted()
            .command_line(),
        "\"C:\\x.exe\""
    );
    assert_eq!(
        Spawn::new(["C:\\x.exe", "a b"]).command_line(),
        "C:\\x.exe \"a b\""
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_script_is_run_by_windows_as_popen_runs_it() {
    let _one = one();
    let folder = scratch("script");
    let script = folder.join("say.cmd");
    std::fs::write(&script, "@echo off\r\necho [%0] [%*]\r\nexit /b 4\r\n").unwrap();
    let script = script.to_string_lossy().into_owned();
    assert!(!script.contains(' '), "a folder with no space: {script}");
    // Windows runs the script through `cmd.exe /c` with the command line as it was handed: `%0` is the script as the
    // line names it, unquoted (std wrote `cmd.exe /e:ON /v:OFF /d /c ""script" ..."`, a quoted `%0`).
    let listed = SystemStarter
        .start_listed(
            &Spawn::new([
                script.clone(),
                "one".into(),
                "two words".into(),
                "x=y,z".into(),
            ])
            .with_streams(Stream::Null, Stream::Piped, Stream::Piped),
        )
        .unwrap();
    let listed = output(listed);
    assert_eq!(
        String::from_utf8_lossy(&listed.stdout),
        format!("[{script}] [one \"two words\" x=y,z]\r\n")
    );
    assert_eq!(listed.status.code(), Some(4));
    // A bare cmd, found by Windows in the system folder.
    for program in ["cmd", "cmd.exe"] {
        let listed = SystemStarter
            .start_listed(
                &Spawn::new([program, "/d", "/c", "echo bare& exit 3"]).with_streams(
                    Stream::Null,
                    Stream::Piped,
                    Stream::Piped,
                ),
            )
            .unwrap();
        let listed = output(listed);
        assert_eq!(listed.stdout, b"bare\r\n", "{program}");
        assert_eq!(listed.status.code(), Some(3), "{program}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn what_is_refused_is_what_windows_refuses() {
    let _one = one();
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    // Measured with `subprocess.Popen` on this PC: FileNotFoundError 2, OSError 87, PermissionError 5,
    // NotADirectoryError 267.
    let cases: Vec<(Vec<String>, Option<PathBuf>, i32)> = vec![
        (vec![r"C:\car-no-such-folder\a.exe".into()], None, 2),
        (vec![r"C:\car-no-such-folder\a".into()], None, 2),
        (vec!["car-no-such-program-anywhere".into()], None, 2),
        (vec!["car-no-such-program.cmd".into()], None, 2),
        (vec![r"folder\".into()], None, 2),
        (vec!["".into()], None, 87),
        (vec![system.clone()], None, 5),
        (
            vec![
                format!(r"{system}\System32\cmd.exe"),
                "/c".into(),
                "exit".into(),
            ],
            Some(PathBuf::from(r"C:\car-no-such-folder")),
            267,
        ),
    ];
    for (argv, cwd, code) in cases {
        let mut spawn = Spawn::new(argv.clone());
        if let Some(cwd) = &cwd {
            spawn = spawn.with_cwd(cwd);
        }
        let Err(SpawnError::Os(listed)) = SystemStarter.start_listed(&spawn) else {
            panic!("{argv:?} started")
        };
        assert_eq!(listed.raw_os_error(), Some(code), "{argv:?}");
    }
    // A NUL anywhere in the list, and an empty request, refused before anything is asked of Windows.
    for argv in [
        vec!["nul\0inside".to_owned()],
        vec![format!(r"{system}\System32\cmd.exe"), "a\0b".into()],
    ] {
        let Err(SpawnError::Os(refused)) = SystemStarter.start_listed(&Spawn::new(argv.clone()))
        else {
            panic!("{argv:?} started")
        };
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput, "{argv:?}");
        assert_eq!(refused.to_string(), "nul byte found in provided data");
    }
    let Err(SpawnError::Os(empty)) = SystemStarter.start_listed(&Spawn::new(Vec::<String>::new()))
    else {
        panic!("an empty request started")
    };
    assert_eq!(empty.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn windows_is_handed_create_no_window_whatever_flag_is_added() {
    let _one = one();
    use car_platform::spawn::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP};
    // A Windows-subsystem program started suspended and ended before it runs a line: no console, no window, whatever
    // the flags.
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for extra in [0, CREATE_NEW_PROCESS_GROUP, CREATE_BREAKAWAY_FROM_JOB] {
        let spawn = Spawn::new([format!(r"{system}\System32\rundll32.exe")])
            .with_flags(extra | car_platform::job::CREATE_SUSPENDED);
        let Ok(mut child) = SystemStarter.start_listed(&spawn) else {
            // A job that refuses breakaway refuses the start (access denied); nothing else is asked of it.
            assert_eq!(extra, CREATE_BREAKAWAY_FROM_JOB);
            continue;
        };
        let handed = last_created_flags();
        child.kill().unwrap();
        let _ = child.wait();
        assert_eq!(handed & CREATE_NO_WINDOW, CREATE_NO_WINDOW, "{extra:#x}");
        assert_eq!(handed & extra, extra, "{extra:#x}");
        // CREATE_UNICODE_ENVIRONMENT, as std adds it.
        assert_eq!(handed & 0x400, 0x400, "{extra:#x}");
    }
    // What Windows did, as the child sees it (the review of seat spawnfix, MINOR 3): a console program started with
    // CREATE_NO_WINDOW has a console with no window, whatever flag is added.
    for extra in [0, CREATE_NEW_PROCESS_GROUP] {
        let child = SystemStarter
            .start_listed(&helping("console", &[]).with_flags(extra).with_streams(
                Stream::Null,
                Stream::Piped,
                Stream::Null,
            ))
            .unwrap();
        assert_eq!(
            said(&output(child).stdout),
            b"no window, its own console",
            "{extra:#x}"
        );
    }
}

/// A scratch folder of this test's own, made empty.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-listed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_program_is_found_where_windows_finds_it_for_popen() {
    let _one = one();
    // The layout: the parent's own folder, its working folder, a folder on its PATH, and one only the child's PATH
    // names - each with a copy of this binary under the same name, so the copy that answers says where it was found.
    let root = scratch("lookup");
    let [app, cwd, path, child_path] = ["app", "cwd", "path", "childpath"].map(|name| {
        let folder = root.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    });
    std::fs::create_dir_all(path.join("sub")).unwrap();
    let parent = app.join("car-listed-parent.exe");
    for copy in [
        parent.clone(),
        app.join("carpick.exe"),
        cwd.join("carpick.exe"),
        path.join("carpick.exe"),
        child_path.join("onlychild.exe"),
        path.join("sub").join("rel.exe"),
        cwd.join("noext"),
        cwd.join("noext.exe"),
    ] {
        std::fs::copy(exe(), copy).unwrap();
    }
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let ask = |pick: &str, no_current: bool, child: Option<&PathBuf>| -> String {
        let mut command = std::process::Command::new(&parent);
        command
            .args(["--ignored", "--exact", "helper", "--quiet", "car-role=pick"])
            .env("CAR_LISTED_PICK", pick)
            .env(
                "PATH",
                format!(r"{};{system}\System32;{system}", path.display()),
            )
            .env_remove("NoDefaultCurrentDirectoryInExePath")
            .env_remove(ROLE)
            .current_dir(&cwd)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if no_current {
            command.env("NoDefaultCurrentDirectoryInExePath", "1");
        }
        if let Some(child) = child {
            command.env("CAR_LISTED_PICK_PATH", child);
        }
        let printed = within(120, move || command.output().unwrap());
        String::from_utf8(said(&printed.stdout)).unwrap()
    };
    let at = |folder: &PathBuf, name: &str| folder.join(name).display().to_string();
    // A bare name: the parent's own folder first, then its working folder, then its PATH.
    assert_eq!(ask("carpick", false, None), at(&app, "carpick.exe"));
    std::fs::remove_file(app.join("carpick.exe")).unwrap();
    assert_eq!(ask("carpick", false, None), at(&cwd, "carpick.exe"));
    // ... the working folder not where NoDefaultCurrentDirectoryInExePath is set.
    assert_eq!(ask("carpick", true, None), at(&path, "carpick.exe"));
    // Never the child's own PATH.
    assert_eq!(ask("onlychild", false, Some(&child_path)), "error=Some(2)");
    // A relative path with a folder is looked for along the same search.
    assert_eq!(
        ask(r"sub\rel.exe", false, None),
        at(&path.join("sub"), "rel.exe")
    );
    // A full path with no extension is that file, even with a `.exe` of the same name beside it.
    assert_eq!(ask(&at(&cwd, "noext"), false, None), at(&cwd, "noext"));
    let _ = std::fs::remove_dir_all(&root);
}

/// The standard streams a `stdkind` child reports, started by the listed start with `streams`.
fn kinds_of(streams: [Stream; 3]) -> String {
    let folder = scratch("kinds");
    let to = folder.join("said.txt");
    let child = SystemStarter
        .start_listed(
            &Spawn::new(helper_argv(&[
                "car-role=stdkind",
                &format!("car-to={}", to.display()),
            ]))
            .with_streams(streams[0], streams[1], streams[2]),
        )
        .unwrap();
    let _ = output(child);
    let said = std::fs::read_to_string(&to).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    said
}

#[test]
fn the_streams_on_nul_are_one_nul_open_for_reading_and_writing() {
    let _one = one();
    let said = kinds_of([Stream::Null; 3]);
    assert!(said.contains("in=char\nout=char\nerr=char\n"), "{said}");
    assert!(
        said.contains("same_in_out=true\nsame_out_err=true\n"),
        "{said}"
    );
    assert!(said.contains("write_in=ok\nwrite_err=ok\n"), "{said}");
    assert!(said.contains("read_in=eof\n"), "{said}");
    // Two on NUL and one piped: the two are still one.
    let said = kinds_of([Stream::Null, Stream::Piped, Stream::Null]);
    assert!(said.contains("in=char\nout=pipe\nerr=char\n"), "{said}");
    assert!(said.contains("write_in=ok\nwrite_err=ok\n"), "{said}");
}

#[test]
fn a_parent_with_no_standard_handle_hands_popen_s_closed_pipe_or_none() {
    let _one = one();
    let folder = scratch("parentless");
    let ask = |streams: &str| -> String {
        let to = folder.join(format!("{}.txt", streams.replace(',', "-")));
        // The parent: this binary started detached (no console) with no standard handle at all.
        let started = SystemStarter
            .start_inheriting_nothing(
                &Spawn::new(helper_argv(&[
                    "car-role=parentless",
                    &format!("car-streams={streams}"),
                    &format!("car-to={}", to.display()),
                ]))
                .with_flags(car_platform::spawn::DETACHED_PROCESS),
                false,
            )
            .unwrap();
        assert!(started > 0);
        let deadline = std::time::Instant::now() + Duration::from_secs(120);
        loop {
            if let Ok(said) = std::fs::read_to_string(&to)
                && (said.contains("read_in=") || said.starts_with("error="))
            {
                return said;
            }
            assert!(std::time::Instant::now() < deadline, "{streams}: no answer");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    // Popen's: standard input a pipe at its end, standard error a pipe nobody reads (a write fails, ERROR_NO_DATA).
    let said = ask("inherit,piped,inherit");
    assert!(said.contains("in=pipe\nout=pipe\nerr=pipe\n"), "{said}");
    assert!(said.contains("write_err=fail 232\n"), "{said}");
    assert!(said.contains("read_in=eof\n"), "{said}");
    // car-legacy's: no handle where the parent has none - so the child, a console program given CREATE_NO_WINDOW, reads
    // and writes the console of its own that has no window (where Popen's would have read its input's end).
    let said = ask("own,piped,own");
    assert!(
        said.contains("in=console\nout=pipe\nerr=console\n"),
        "{said}"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn no_pipe_of_a_start_has_a_name_anyone_can_open() {
    let _one = one();
    // The review of seat spawnfix, MINOR 2: the pipes are unnamed, as Popen's CreatePipe and std's are.
    let prefix = format!("car-spawn.{}.", std::process::id());
    let mut child = SystemStarter
        .start_listed(&helping("hang", &[]).with_streams(
            Stream::Piped,
            Stream::Piped,
            Stream::Piped,
        ))
        .unwrap();
    let names: Vec<String> = std::fs::read_dir(r"\\.\pipe\")
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    child.kill().unwrap();
    let _ = child.wait();
    assert!(!names.is_empty(), "the pipe folder lists");
    let named: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with(&prefix))
        .collect();
    assert!(named.is_empty(), "pipes of ours with a name: {named:?}");
}

#[test]
fn a_start_handed_no_stream_inherits_nothing() {
    let _one = one();
    // The review of seat spawnfix, NOTE 3: a parent with no standard handle whose streams are all its own hands no
    // handle, so no list and bInheritHandles FALSE - a marker it makes does not reach the child.
    let folder = scratch("emptylist");
    let to = folder.join("said.txt");
    SystemStarter
        .start_inheriting_nothing(
            &Spawn::new(helper_argv(&[
                "car-role=parentless-marker",
                &format!("car-to={}", to.display()),
            ]))
            .with_flags(car_platform::spawn::DETACHED_PROCESS),
            false,
        )
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    let said = loop {
        if let Ok(said) = std::fs::read_to_string(&to)
            && said.ends_with('\n')
        {
            break said;
        }
        assert!(std::time::Instant::now() < deadline, "no answer");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(said, "not inherited\n");
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn many_starts_leave_the_parent_s_handle_count_as_it_was() {
    let _one = one();
    // The review of seat spawnfix, NOTE 4: every start, made or refused, closes what it opened.
    let count = || {
        let mut handles = 0u32;
        // SAFETY: only counts this process's handles.
        unsafe {
            windows::Win32::System::Threading::GetProcessHandleCount(
                windows::Win32::System::Threading::GetCurrentProcess(),
                &mut handles,
            )
        }
        .unwrap();
        handles
    };
    let start = |streams: [Stream; 3]| {
        let child = SystemStarter
            .start_listed(&helping("", &[]).with_streams(streams[0], streams[1], streams[2]))
            .unwrap();
        let _ = output(child);
    };
    // Once first, so what a start keeps for good (the pipe folder) is open before the count.
    start([Stream::Piped, Stream::Piped, Stream::Piped]);
    let before = count();
    for _ in 0..10 {
        start([Stream::Piped, Stream::Piped, Stream::Piped]);
        start([Stream::Null, Stream::Piped, Stream::Inherit]);
        let _ = SystemStarter.start_listed(&Spawn::new([r"C:\car-no-such-folder\a.exe"]));
        let _ =
            SystemStarter.start_listed(&Spawn::new([r"C:\car-no-such-folder\a.exe"]).with_streams(
                Stream::Piped,
                Stream::Null,
                Stream::Piped,
            ));
    }
    let after = count();
    assert!(
        after <= before + 2,
        "{before} handles before 40 starts, {after} after"
    );
}

#[test]
fn two_threads_starting_piped_children_at_once_each_see_their_own() {
    let _one = one();
    // The review of seat spawnfix, NOTE 5: each child's streams are its own, and each reads its end promptly.
    let run = |tag: u8| {
        std::thread::spawn(move || {
            for round in 0..10u8 {
                let mut child = SystemStarter
                    .start_listed(&helping("echo", &[]).with_streams(
                        Stream::Piped,
                        Stream::Piped,
                        Stream::Piped,
                    ))
                    .unwrap();
                let sent = vec![tag, round, tag];
                child.stdin.take().unwrap().write_all(&sent).unwrap();
                let printed = within(60, move || child.wait_with_output().unwrap());
                assert_eq!(said(&printed.stdout), sent);
            }
        })
    };
    let (first, second) = (run(b'a'), run(b'b'));
    first.join().unwrap();
    second.join().unwrap();
}

#[test]
fn a_child_outliving_its_parent_does_not_hold_the_parent_s_pipe() {
    let _one = one();
    // The review of seat spawnfix, NOTE 6, for the Popen callers: this test reads a parent's output to its end; the
    // parent starts a child that outlives it and ends. The end comes when the parent ends (the child holds none of
    // the parent's pipe), not when the child does, a minute later.
    let started = std::time::Instant::now();
    let printed = within(90, move || {
        std::process::Command::new(exe())
            .args([
                "--ignored",
                "--exact",
                "helper",
                "--quiet",
                "car-role=outlive",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .unwrap()
    });
    let waited = started.elapsed();
    let pid: u32 = String::from_utf8(said(&printed.stdout))
        .unwrap()
        .parse()
        .unwrap();
    // The child that outlived it, ended here.
    // SAFETY: a process this test's own child started, opened to end it and closed.
    unsafe {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
        if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let _ = TerminateProcess(process, 1);
            let _ = CloseHandle(process);
        }
    }
    assert!(waited < Duration::from_secs(30), "{waited:?}");
}

#[test]
fn environment_names_are_ordered_and_merged_as_winapi_does_without_regard_to_case() {
    // REVIEW-int15a n2: 3.14.10's _winapi.CreateProcess compares names with CompareStringOrdinal(ignoreCase), which
    // folds every letter Windows has a capital for. The answers are the bundled reference's (diffs_spawnfix2 Env).
    let block = |pairs: &[(&str, &str)]| -> Vec<String> {
        let env: Vec<(OsString, OsString)> = pairs
            .iter()
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect();
        let wide = car_platform::spawn::environment_block(&env);
        String::from_utf16(&wide)
            .unwrap()
            .split('\0')
            .filter(|each| !each.is_empty())
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(block(&[("é", "1"), ("É", "2")]), ["É=2"]);
    assert_eq!(block(&[("É", "2"), ("é", "1")]), ["é=1"]);
    assert_eq!(
        block(&[
            ("ä", "a"),
            ("B", "b"),
            ("Ä", "A"),
            ("a", "x"),
            ("Z", "z"),
            ("ǅ", "dz1"),
            ("ǆ", "dz2"),
            ("Ǆ", "dz3"),
        ]),
        ["a=x", "B=b", "Z=z", "Ä=A", "Ǆ=dz3", "ǅ=dz1"]
    );
    assert_eq!(
        block(&[("ß", "s"), ("SS", "t"), ("ẞ", "u")]),
        ["SS=t", "ß=s", "ẞ=u"]
    );
    assert_eq!(
        block(&[("ı", "i1"), ("I", "i2"), ("i", "i3"), ("İ", "i4")]),
        ["i=i3", "İ=i4", "ı=i1"]
    );
    assert_eq!(block(&[("Ω", "o"), ("ω", "w")]), ["ω=w"]);
    // A name given twice in one spelling is the dict's one key: its first place, its last value - then merged with
    // the other case after it.
    assert_eq!(block(&[("Ω", "o"), ("ω", "w"), ("Ω", "ohm")]), ["ω=w"]);
    assert_eq!(
        block(&[("Path", "p1"), ("PATH", "p2"), ("Path", "p3")]),
        ["PATH=p2"]
    );
    assert_eq!(
        block(&[("_", "u"), ("a", "a"), ("[", "b")]),
        ["a=a", "[=b", "_=u"]
    );
}
