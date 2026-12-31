//! A detached start inherits nothing but its three NUL streams, as `subprocess.Popen(..., close_fds=True,
//! stdin/stdout/stderr=DEVNULL)` starts the watcher (seat instfix, review install2 B1).
//!
//! A test binary of its own, and one test in it: the proof holds an inheritable pipe end, and a std `Command` start
//! on another thread at that moment would inherit it too. The child is this binary again, in its `helper` role
//! (an ignored test run by name): it writes what it was given to a file and stays a few seconds, so whether it holds
//! the pipe can be looked at while it runs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use car_platform::spawn::{
    CREATE_NO_WINDOW, DETACHED_PROCESS, Detached, Spawn, SpawnError, Stream, SystemStarter,
    last_started_flags,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};

const ROLE: &str = "CAR_DETACHED_HELPER";

/// The child: what it was given, written where the test said, then a few seconds' stay.
#[test]
#[ignore = "the child the proof starts, never a test of its own"]
fn helper() {
    let Some(report) = std::env::var_os(ROLE) else {
        return;
    };
    use std::os::windows::io::AsRawHandle;
    let handles = [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ];
    let kinds: Vec<String> = handles
        .into_iter()
        .map(|raw| {
            let handle = HANDLE(raw);
            if handle.is_invalid() || handle.0.is_null() {
                return "none".to_owned();
            }
            // SAFETY: a standard handle of this process; only its type is asked.
            let kind = unsafe { windows::Win32::Storage::FileSystem::GetFileType(handle) };
            format!("{}", kind.0)
        })
        .collect();
    let lines = [
        format!("kinds={}", kinds.join(",")),
        format!(
            "marker={}",
            std::env::var("CAR_DETACHED_MARKER").unwrap_or_else(|_| "<unset>".into())
        ),
        format!(
            "lower={}",
            std::env::var("car_detached_lower").unwrap_or_else(|_| "<unset>".into())
        ),
        format!(
            "cwd={}",
            std::env::current_dir().unwrap_or_default().display()
        ),
    ];
    std::fs::write(&report, lines.join("\n")).unwrap();
    std::thread::sleep(Duration::from_secs(4));
}

fn helper_argv() -> Vec<String> {
    vec![
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        "--ignored".into(),
        "--exact".into(),
        "helper".into(),
        "--quiet".into(),
    ]
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-detached-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn environment(report: &Path, extra: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    env.push((ROLE.into(), report.as_os_str().to_owned()));
    for (name, value) in extra {
        env.push(((*name).into(), (*value).into()));
    }
    env
}

fn wait_for(report: &Path) -> String {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        if let Ok(text) = std::fs::read_to_string(report)
            && text.contains("cwd=")
        {
            return text;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the helper wrote nothing to {}", report.display())
}

/// Whether the read end of an inheritable pipe whose write end this process closed still has a writer while the
/// child `start` started runs: a child that inherited the write end holds it.
fn writer_left_with(start: impl FnOnce(&Path) -> u32) -> bool {
    let folder = scratch("pipe");
    let report = folder.join("report.txt");
    let inherit = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: two handles written by the call, closed below.
    unsafe { CreatePipe(&mut read, &mut write, Some(&inherit), 0) }.unwrap();
    let pid = start(&report);
    let _ = wait_for(&report);
    // SAFETY: our own handles.
    let left = unsafe {
        let _ = CloseHandle(write);
        let left = PeekNamedPipe(read, None, 0, None, None, None).is_ok();
        let _ = CloseHandle(read);
        left
    };
    wait_ended(pid);
    let _ = std::fs::remove_dir_all(&folder);
    left
}

fn wait_ended(pid: u32) {
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    // SAFETY: a process this test started; the handle is closed at once.
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(process, 30_000);
            let _ = CloseHandle(process);
        }
    }
}

#[test]
fn a_detached_start_hands_down_only_its_three_nul_streams() {
    // The control: std's Command, NUL streams and all, hands the child every inheritable handle.
    assert!(writer_left_with(|report| {
        use std::os::windows::process::CommandExt;
        let argv = helper_argv();
        std::process::Command::new(&argv[0])
            .args(&argv[1..])
            .env_clear()
            .envs(environment(report, &[]))
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap()
            .id()
    }));
    // The listed start (seat spawnfix), the same request: nothing but its three streams either.
    assert!(!writer_left_with(|report| {
        SystemStarter
            .start_listed(
                &Spawn::new(helper_argv())
                    .with_env(environment(report, &[]))
                    .with_streams(Stream::Null, Stream::Null, Stream::Null),
            )
            .unwrap()
            .id()
    }));
    // The detached start: the pipe has no writer once ours is closed, though the child is still running.
    assert!(!writer_left_with(|report| {
        SystemStarter
            .start_detached(
                &Spawn::new(helper_argv())
                    .with_env(environment(report, &[]))
                    .with_flags(DETACHED_PROCESS),
                true,
            )
            .unwrap()
            .id()
    }));
    assert_eq!(
        last_started_flags() & (CREATE_NO_WINDOW | DETACHED_PROCESS),
        CREATE_NO_WINDOW | DETACHED_PROCESS
    );

    // What the child is given: three NUL streams (FILE_TYPE_CHAR), the request's environment - one name spelled in
    // two cases is one variable, the later value kept - and its working folder.
    let folder = scratch("given");
    let report = folder.join("report.txt");
    let mut child: Detached = SystemStarter
        .start_detached(
            &Spawn::new(helper_argv())
                .with_env(environment(
                    &report,
                    &[
                        ("CAR_DETACHED_MARKER", "first"),
                        ("car_detached_marker", "kept"),
                        ("car_detached_lower", "x"),
                    ],
                ))
                .with_cwd(&folder),
            true,
        )
        .unwrap();
    let said = wait_for(&report);
    assert!(said.contains("kinds=2,2,2"), "{said}");
    assert!(said.contains("marker=kept"), "{said}");
    assert!(said.contains("lower=x"), "{said}");
    assert!(
        said.to_lowercase()
            .contains(&format!("cwd={}", folder.display()).to_lowercase()),
        "{said}"
    );
    assert_eq!(child.try_wait().unwrap(), None);
    assert_eq!(child.wait().unwrap(), 0);
    assert_eq!(child.try_wait().unwrap(), Some(0));
    let _ = std::fs::remove_dir_all(&folder);

    // A kill ends it, and its code is the one the kill gave.
    let folder = scratch("kill");
    let report = folder.join("report.txt");
    let mut child = SystemStarter
        .start_detached(
            &Spawn::new(helper_argv()).with_env(environment(&report, &[])),
            true,
        )
        .unwrap();
    let _ = wait_for(&report);
    child.kill().unwrap();
    assert_eq!(child.wait().unwrap(), 1);
    let _ = std::fs::remove_dir_all(&folder);

    // A stream this process would read is refused, as is an empty request; what Windows refuses is Popen's OSError.
    let piped = SystemStarter
        .start_detached(
            &Spawn::new(helper_argv()).with_streams(Stream::Null, Stream::Piped, Stream::Null),
            true,
        )
        .unwrap_err();
    assert!(
        matches!(piped, SpawnError::Os(ref error) if error.kind() == std::io::ErrorKind::InvalidInput)
    );
    let empty = SystemStarter
        .start_detached(&Spawn::new(Vec::<String>::new()), true)
        .unwrap_err();
    assert!(
        matches!(empty, SpawnError::Os(ref error) if error.kind() == std::io::ErrorKind::InvalidInput)
    );
    let missing = SystemStarter
        .start_detached(&Spawn::new([r"C:\car-no-such-folder\a.exe"]), true)
        .unwrap_err();
    let SpawnError::Os(missing) = missing else {
        panic!("a start error")
    };
    assert_eq!(missing.raw_os_error(), Some(2));
    let nowhere = SystemStarter
        .start_detached(
            &Spawn::new(helper_argv()).with_cwd(r"C:\car-no-such-folder"),
            true,
        )
        .unwrap_err();
    let SpawnError::Os(nowhere) = nowhere else {
        panic!("a start error")
    };
    assert_eq!(nowhere.raw_os_error(), Some(267));
}
