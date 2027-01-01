//! Live process tests for `host_proc::apart`.
//!
//! Runs with `harness = false` so this test binary itself serves as the hidden middle role,
//! the stand-in caller, and the stand-in sleeping watcher. Every process is ended by its pid,
//! total process starts stay at or below 10, and all scratch files stay under `rust/target/scratch`.
use host_proc::{Pin, apart};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    io::{BufRead, BufReader, Write},
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HANDLE,
    System::{
        Console::GetConsoleWindow,
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectExtendedLimitInformation, SetInformationJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenProcess, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
        },
    },
};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtResumeProcess(handle: HANDLE) -> i32;
}

const MAX_STARTS: usize = 10;
static STARTS: AtomicUsize = AtomicUsize::new(0);

fn count_start(n: usize) {
    let total = STARTS.fetch_add(n, Ordering::SeqCst) + n;
    assert!(
        total <= MAX_STARTS,
        "process start budget exceeded: {total} > {MAX_STARTS}"
    );
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .expect("rust workspace root")
            .join("target")
            .join("scratch")
            .join(format!(
                "apart-{label}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&dir).expect("create scratch dir");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::write(self.0.join("stop"), b"");
        for _ in 0..80 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            sleep(Duration::from_millis(25));
        }
    }
}

struct Job(OwnedHandle);

impl Job {
    fn new(limit_flags: u32) -> Self {
        let handle = unsafe { CreateJobObjectW(None, None) }.expect("CreateJobObjectW");
        let owned = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags =
            windows::Win32::System::JobObjects::JOB_OBJECT_LIMIT(limit_flags);
        unsafe {
            SetInformationJobObject(
                HANDLE(owned.as_raw_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        }
        .expect("SetInformationJobObject");
        Self(owned)
    }

    fn assign_and_resume(&self, child: &Child) {
        let process = HANDLE(child.as_raw_handle());
        unsafe {
            AssignProcessToJobObject(HANDLE(self.0.as_raw_handle()), process)
                .expect("AssignProcessToJobObject");
            assert_eq!(NtResumeProcess(process), 0, "NtResumeProcess");
        }
    }
}

fn kill_by_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    if let Ok(handle) = unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) }
    {
        let owned = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        let raw = HANDLE(owned.as_raw_handle());
        unsafe {
            let _ = TerminateProcess(raw, 0);
            let _ = WaitForSingleObject(raw, 10_000);
        }
    }
}

fn wait_for_file(path: &Path, limit: Duration) -> String {
    let started = Instant::now();
    while started.elapsed() < limit {
        if let Ok(text) = fs::read_to_string(path) {
            return text;
        }
        sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {}", path.display());
}

fn wait_exit(child: &mut Child, limit: Duration) {
    let started = Instant::now();
    while started.elapsed() < limit {
        if child.try_wait().expect("try_wait").is_some() {
            return;
        }
        sleep(Duration::from_millis(20));
    }
    panic!("child {} did not exit in time", child.id());
}

fn format_ends(v: Option<bool>) -> &'static str {
    match v {
        Some(true) => "true",
        Some(false) => "false",
        None => "none",
    }
}

fn run_watcher(args: &[OsString]) -> i32 {
    let Some((out_file, rest)) = args.split_first() else {
        return 2;
    };
    let out_path = Path::new(out_file);
    let tmp_path = out_path.with_extension("tmp");
    let cwd = env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let has_console = unsafe { !GetConsoleWindow().0.is_null() };
    let mut lines = Vec::new();
    lines.push(format!("pid={}", std::process::id()));
    lines.push(format!("cwd={cwd}"));
    lines.push(format!("console={has_console}"));
    lines.push(format!("argc={}", rest.len()));
    for arg in rest {
        lines.push(arg.to_string_lossy().into_owned());
    }
    let body = lines.join("\n");
    if fs::write(&tmp_path, body).is_err() || fs::rename(&tmp_path, out_path).is_err() {
        return 3;
    }
    // Sleep long enough to expose a leaked stdout pipe or premature job kill.
    let stop_file = out_path
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("stop"));
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(40) {
        if stop_file.as_ref().is_some_and(|p| p.exists()) {
            break;
        }
        sleep(Duration::from_millis(50));
    }
    0
}

fn run_caller(args: &[OsString]) -> i32 {
    let Some((folder, rest)) = args.split_first() else {
        return 2;
    };
    let exe = env::current_exe().expect("current_exe");
    let ends = apart::ends_with_job();
    let started = match apart::start(&exe, rest, Path::new(folder)) {
        Ok(started) => started,
        Err(err) => {
            eprintln!("apart::start failed: {err}");
            return 4;
        }
    };
    if started.pid() == 0 || started.poll().is_some() {
        eprintln!("unexpected started state: {started:?}");
        return 5;
    }
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{} {}", format_ends(ends), started.pid());
    let _ = out.flush();
    let started_wait = Instant::now();
    while started_wait.elapsed() < Duration::from_secs(60) {
        sleep(Duration::from_millis(50));
    }
    0
}

fn watcher_outlives_middle_and_caller_job() {
    let scratch = Scratch::new("outlive");
    let work_dir = scratch.0.join("folder 한글");
    fs::create_dir_all(&work_dir).expect("create work dir");
    let out_file = work_dir.join("seen.txt");
    let exe = env::current_exe().expect("current_exe");

    let tricky = [
        "two words",
        r#"say "quoted""#,
        r#"slash\"quote"#,
        r"trailing\",
        r"two\\",
        r"한글 인자\끝\",
    ];

    // Caller runs inside a KILL_ON_JOB_CLOSE + SILENT_BREAKAWAY_OK job: closing the job
    // kills the caller while processes it spawns leave that job; and because apart::start
    // uses a short-lived middle process, the watcher's parent has already ended too.
    let job =
        Job::new(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0 | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK.0);
    count_start(3); // caller + middle + watcher
    let mut caller = Command::new(&exe)
        .arg("--caller")
        .arg(&work_dir)
        .arg("--watcher")
        .arg(&out_file)
        .args(tricky)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0)
        .spawn()
        .expect("spawn caller");
    job.assign_and_resume(&caller);

    let mut line = String::new();
    let mut reader = BufReader::new(caller.stdout.take().expect("caller stdout"));
    reader.read_line(&mut line).expect("read caller output");
    let parts: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(parts.len(), 2, "unexpected caller line: {line:?}");
    assert_eq!(parts[0], "false", "silent-breakaway job must report false");
    let watcher_pid: u32 = parts[1].parse().expect("watcher pid");
    assert_ne!(watcher_pid, 0);

    // Ensure cleanup even on assertion failure.
    struct PidGuard(u32);
    impl Drop for PidGuard {
        fn drop(&mut self) {
            kill_by_pid(self.0);
        }
    }
    let _guard = PidGuard(watcher_pid);

    let started = apart::Started::from_pid(watcher_pid);
    assert_eq!(started.pid(), watcher_pid);
    assert_eq!(started.poll(), None);

    let seen = wait_for_file(&out_file, Duration::from_secs(15));
    let lines: Vec<&str> = seen.lines().collect();
    assert_eq!(lines[0], format!("pid={watcher_pid}"));
    assert_eq!(
        Path::new(lines[1].strip_prefix("cwd=").unwrap()),
        work_dir.as_path()
    );
    assert_eq!(lines[2], "console=false", "watcher opened a console window");
    assert_eq!(lines[3], format!("argc={}", tricky.len()));
    assert_eq!(&lines[4..], &tricky);

    // The middle process has already ended, so the watcher has no live parent in any tree.
    let pin = Pin::open(watcher_pid).expect("open watcher pin");
    assert_eq!(pin.alive(), Some(true));
    assert!(pin.parent().is_none(), "watcher parent is still alive");

    // Closing the caller's job kills the caller; the watcher must remain alive.
    drop(job);
    wait_exit(&mut caller, Duration::from_secs(10));
    sleep(Duration::from_millis(200));
    assert_eq!(started.poll(), None, "watcher died with caller's job");
    assert_eq!(pin.alive(), Some(true));

    // Stop the watcher explicitly by pid and verify poll() observes its exit.
    kill_by_pid(watcher_pid);
    let wait_dead = Instant::now();
    while started.poll().is_none() && wait_dead.elapsed() < Duration::from_secs(5) {
        sleep(Duration::from_millis(20));
    }
    assert_eq!(started.poll(), Some(0));
}

fn middle_failures_and_unknown_outcome() {
    let scratch = Scratch::new("failures");
    let exe = env::current_exe().expect("current_exe");

    // 1. Middle executable could not be started (0 process starts).
    let missing_mid = scratch.0.join("no-such-middle.exe");
    let err = apart::start_through(
        &missing_mid,
        OsStr::new(apart::ROLE),
        &exe,
        &[],
        &scratch.0,
        Duration::from_secs(5),
    );
    assert!(err.is_err(), "missing middle must fail");

    // 2. Target could not be started: middle returns exit code 1 (1 process start).
    count_start(1);
    let missing_target = scratch.0.join("no-such-target.exe");
    let err = apart::start_through(
        &exe,
        OsStr::new(apart::ROLE),
        &missing_target,
        &[],
        &scratch.0,
        Duration::from_secs(10),
    );
    assert!(err.is_err(), "missing target must fail");

    // 3. Middle printed nothing (1 process start).
    count_start(1);
    let silent = apart::start_through(
        &exe,
        OsStr::new("--middle-silent"),
        &exe,
        &[],
        &scratch.0,
        Duration::from_secs(10),
    )
    .expect("silent middle returns unknown Started");
    assert_eq!(silent.pid(), 0);
    assert_eq!(silent.poll(), None);

    // 4. Middle printed nonsense (1 process start).
    count_start(1);
    let nonsense = apart::start_through(
        &exe,
        OsStr::new("--middle-nonsense"),
        &exe,
        &[],
        &scratch.0,
        Duration::from_secs(10),
    )
    .expect("nonsense middle returns unknown Started");
    assert_eq!(nonsense.pid(), 0);
    assert_eq!(nonsense.poll(), None);

    // 5. Middle did not end within timeout: killed and returns pid 0 (1 process start).
    count_start(1);
    let hung = apart::start_through(
        &exe,
        OsStr::new("--middle-hang"),
        &exe,
        &[],
        &scratch.0,
        Duration::from_millis(400),
    )
    .expect("timed out middle returns unknown Started");
    assert_eq!(hung.pid(), 0);
    assert_eq!(hung.poll(), None);
}

fn ends_with_job_detects_kill_on_close() {
    let exe = env::current_exe().expect("current_exe");
    let job = Job::new(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0);
    count_start(1);
    let child = Command::new(&exe)
        .arg("--job-probe")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0)
        .spawn()
        .expect("spawn job probe");
    job.assign_and_resume(&child);
    let output = child.wait_with_output().expect("wait job probe");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("utf8");
    assert_eq!(text.trim(), "true");
    // Ensure the job closes cleanly after child already exited.
    drop(job);
}

fn main() {
    let args: Vec<OsString> = env::args_os().collect();
    if let Some(first) = args.get(1).and_then(|s| s.to_str()) {
        match first {
            role if role == apart::ROLE => std::process::exit(apart::middle(&args[2..])),
            "--watcher" => std::process::exit(run_watcher(&args[2..])),
            "--caller" => std::process::exit(run_caller(&args[2..])),
            "--middle-silent" => std::process::exit(0),
            "--middle-nonsense" => {
                println!("not-a-pid 123");
                std::process::exit(0);
            }
            "--middle-hang" => {
                sleep(Duration::from_secs(30));
                std::process::exit(0);
            }
            "--job-probe" => {
                println!("{}", format_ends(apart::ends_with_job()));
                std::process::exit(0);
            }
            _ => {}
        }
    }

    let tests: &[(&str, fn())] = &[
        (
            "watcher_outlives_middle_and_caller_job",
            watcher_outlives_middle_and_caller_job,
        ),
        (
            "middle_failures_and_unknown_outcome",
            middle_failures_and_unknown_outcome,
        ),
        (
            "ends_with_job_detects_kill_on_close",
            ends_with_job_detects_kill_on_close,
        ),
    ];

    println!("running {} tests", tests.len());
    for (name, run) in tests {
        run();
        println!("test {name} ... ok");
    }
    let used = STARTS.load(Ordering::SeqCst);
    assert!(used <= MAX_STARTS, "process starts {used} > {MAX_STARTS}");
    println!(
        "\ntest result: ok. {} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out ({used} process starts)",
        tests.len()
    );
}
