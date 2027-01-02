//! One Dashboard after an update that closed one (v0.6.27 final; beta.6's live acceptance, result 2, R5): the update's
//! install.ps1 opened the closed Dashboard again where it was (Open-ClosedDashboard, `--after-update`) just before it
//! ended, and the setup program (`codex-auto-resume-setup.exe`, car_bin::setup_main) started one more half a second later.
//! Neither was on screen yet, so neither handed over to the other, and two Dashboards stood on one rectangle. The setup
//! program now opens the Dashboard once (car_bin::open_dashboard_in): a window that is open comes forward where it is, a
//! process of that very program - with no window yet - is left to show itself, and only otherwise is one started.
//!
//! The runs here are the built setup program in a scratch archive whose install.ps1 is a stand-in around the REAL
//! Open-ClosedDashboard, read from src/setup/rust/install.ps1, with a reopen record in a scratch home; the Dashboard
//! there is a windowless stand-in of this test (compiled by Windows' own C# compiler) that writes what it was started
//! with and waits. Every start of ours by the setup program and every open request to a window is refused by the launch
//! guard (CAR_NO_REAL_LAUNCH, a file here) and recorded; the stand-ins this test started are ended by their process ids.
//! The rules about which process counts are checked against stand-in process lists (CAR_NO_REAL_PROCESSES). Nothing
//! reads or writes this PC's installation, registry or Start menu, and no window is shown.

use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use car_bin::{DashboardOpen, dashboard_runs, open_dashboard_in};

const NO_WINDOW: u32 = 0x0800_0000;
const SETUP: &str = env!("CARGO_BIN_EXE_codex-auto-resume-setup");
const DASHBOARD: &str = "CodexAutoResumeSettings.exe";
/// What the closed Dashboard wrote for its reopen (WindowReopen.ReopenArguments), as R5's was.
const REOPEN: &str = "--page=diagnostics --section=general --bounds=10,20,800,600";

/// The process environment is one for every test here: one at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A Windows program, built /target:winexe so no console opens for it, that writes its command line to
/// `started-<its process id>.txt` beside itself and waits 30 seconds: the Dashboard of the scratch home.
const STAND_IN: &str = r#"using System;
using System.Diagnostics;
using System.IO;
using System.Threading;

static class StandIn
{
    static int Main(string[] arguments)
    {
        string here = AppDomain.CurrentDomain.BaseDirectory;
        File.WriteAllText(Path.Combine(here, "started-" + Process.GetCurrentProcess().Id + ".txt"),
                          string.Join(" ", arguments));
        Thread.Sleep(30000);
        return 0;
    }
}
"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "car-v0627-dup2-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(folder.join("home").join("config")).expect("a scratch home");
        Scratch(folder)
    }

    fn home(&self) -> PathBuf {
        self.0.join("home")
    }

    /// The process ids and command lines of the stand-in Dashboards that started in the home.
    fn started(&self) -> Vec<(u32, String)> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(self.home())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(pid) = name
                .strip_prefix("started-")
                .and_then(|rest| rest.strip_suffix(".txt"))
                .and_then(|pid| pid.parse().ok())
            {
                found.push((
                    pid,
                    std::fs::read_to_string(entry.path()).unwrap_or_default(),
                ));
            }
        }
        found
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The stand-ins this test started, by the ids they wrote themselves: nothing else is ended.
        for (pid, _) in self.started() {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(NO_WINDOW)
                .status();
        }
        let until = Instant::now() + Duration::from_secs(10);
        while std::fs::remove_dir_all(&self.0).is_err() && self.0.exists() && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// In an app container's own folder (a sandboxed worker's temporary files) the shell asks the person at the PC whether an
/// unknown program may run. Nothing is started there: every other run of the tests starts it.
fn asked_on_the_screen() -> bool {
    std::env::temp_dir()
        .iter()
        .any(|part| part.eq_ignore_ascii_case("AC"))
}

/// The stand-in Dashboard compiled into `home` as the installation's program, by the C# compiler Windows carries.
fn stand_in_dashboard(home: &Path) -> PathBuf {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let compiler = Path::new(&windows).join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
    let source = home.join("stand-in.cs");
    std::fs::write(&source, STAND_IN).expect("the stand-in's source");
    let program = home.join(DASHBOARD);
    let status = Command::new(&compiler)
        .arg("/nologo")
        .arg("/target:winexe")
        .arg(format!("/out:{}", program.display()))
        .arg(&source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .status()
        .expect("Windows' C# compiler ran");
    assert!(
        status.success() && program.is_file(),
        "the stand-in Dashboard was built"
    );
    program
}

/// The real install.ps1's Open-ClosedDashboard, as the update runs it at its end.
fn open_closed_dashboard() -> String {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../src/setup/rust/install.ps1"
    ));
    let start = text
        .find("function Open-ClosedDashboard {")
        .expect("install.ps1 has Open-ClosedDashboard");
    let end = text[start + 1..]
        .find("\nfunction ")
        .map(|at| start + 1 + at)
        .expect("a function follows it");
    text[start..end].to_owned()
}

#[test]
fn installer_source_contains_the_reopen_function() {
    if asked_on_the_screen() {
        return;
    }
    assert!(open_closed_dashboard().starts_with("function Open-ClosedDashboard {"));
}

/// A stand-in install.ps1: install.ps1's own helpers as the function needs them, the time this run asked the windows to
/// close, the real Open-ClosedDashboard, then `body` - and it ends with 0, an install that succeeded.
fn installer(body: &str) -> String {
    format!(
        r#"param([switch]$Silent, [switch]$SkipStartup, [switch]$AllowEditionChange, [switch]$DeleteSavedAccounts)
$InstallHome = $env:CODEX_AUTO_RESUME_PLUGIN_HOME
function Ok   {{ param([string]$m) Write-Host ('  [ok] ' + $m) }}
function Warn {{ param([string]$m) Write-Host ('  [!]  ' + $m) }}
function Remove-OwnedItem {{ param([string]$Path) Remove-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue; return $true }}
$script:DashboardsAskedAt = [DateTime]::UtcNow.AddMinutes(-5)
$script:DashboardsReopened = $false
$script:DashboardsFallback = @()
{function}
{body}
exit 0
"#,
        function = open_closed_dashboard()
    )
}

/// The built setup program, copied into an archive in `scratch` with `install` as its install.ps1, run as v0.6.26's
/// bootstrap hands an update over (`-Handover install`), with `change` to its environment: (code, launch record).
fn run_setup(scratch: &Scratch, install: &str, change: &[(&str, Option<&str>)]) -> (i32, String) {
    let root = scratch.0.join("archive");
    let bin = root.join("payload").join("app").join("bin");
    std::fs::create_dir_all(&bin).expect("the archive's bin folder");
    let program = bin.join("codex-auto-resume-setup.exe");
    std::fs::copy(SETUP, &program).expect("the setup program copied");
    std::fs::create_dir_all(root.join("install")).expect("the install folder");
    std::fs::write(root.join("install").join("install.ps1"), install).expect("install.ps1");
    let record = scratch.0.join("launches.txt");
    let temp = scratch.0.join("temp");
    std::fs::create_dir_all(&temp).expect("a temp folder");
    let mut command = Command::new(&program);
    command
        .args(["-Handover", "install"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .env("TEMP", &temp)
        .env("TMP", &temp)
        .env("USERPROFILE", scratch.0.join("profile"))
        .env("LOCALAPPDATA", scratch.0.join("local"))
        .env("APPDATA", scratch.0.join("appdata"))
        .env("CODEX_HOME", scratch.0.join("codex"))
        .env("CODEX_AUTO_RESUME_HOME", scratch.home())
        .env("CODEX_AUTO_RESUME_PLUGIN_HOME", scratch.home())
        .env(
            "CODEX_AUTO_RESUME_CODEX_EXE",
            scratch.0.join("no-codex-here").join("codex.exe"),
        )
        .env(car_config::names::ENV_CAR_NO_REAL_LAUNCH, &record)
        .env(
            car_config::names::ENV_CAR_NO_REAL_POWER,
            scratch.0.join("power.txt"),
        )
        .env(
            car_config::names::ENV_CAR_NO_REAL_TOAST,
            scratch.0.join("toasts.txt"),
        )
        .env(
            car_config::names::ENV_CAR_NO_REAL_REGISTRY,
            scratch.0.join("hives"),
        )
        .env(car_config::names::ENV_CAR_NO_POWER_ACTION, "1")
        // The page the Dashboard that started the update stood on: the new window's, where one is started.
        .env("CODEX_AUTO_RESUME_UPDATING_PAGE", "overview")
        // The process list is this PC's (read, never changed): the stand-in Dashboard must be seen as it runs.
        .env_remove(car_config::names::ENV_CAR_NO_REAL_PROCESSES);
    for guard in [
        car_config::names::ENV_CAR_NO_REAL_ENGINE,
        car_config::names::ENV_CAR_NO_REAL_SECRETS,
        car_config::names::ENV_CAR_NO_REAL_NETWORK,
        car_config::names::ENV_CAR_NO_REAL_IPC,
    ] {
        command.env(guard, "1");
    }
    for (name, value) in change {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let status = command.status().expect("the setup program ran");
    let launches = std::fs::read_to_string(&record).unwrap_or_default();
    (status.code().unwrap_or(-1), launches)
}

/// The stand-ins started in `scratch`'s home once `count` have written their command lines (at most 10 s).
fn wait_for_started(scratch: &Scratch, count: usize) -> Vec<(u32, String)> {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let started = scratch.started();
        if started.len() >= count || Instant::now() > until {
            return started;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn asked(exe: &Path) -> String {
    format!("hand_over\t{}\t\t\n", exe.display())
}

#[test]
fn an_update_that_opened_the_closed_dashboard_again_ends_with_that_one_alone() {
    if asked_on_the_screen() {
        return;
    }
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let scratch = Scratch::new("reopened");
    let exe = stand_in_dashboard(&scratch.home());
    std::fs::write(
        scratch
            .home()
            .join("config")
            .join("reopen-after-update-4242.txt"),
        REOPEN,
    )
    .expect("the closed Dashboard's reopen record");
    let (code, launches) = run_setup(&scratch, &installer("Open-ClosedDashboard -Updated"), &[]);
    assert_eq!(code, 0);
    // The setup program asked a window to come forward where it is (refused here, as no window was on screen), found
    // the reopened one running, and started nothing.
    assert_eq!(
        launches,
        asked(&exe),
        "the setup program started no second Dashboard"
    );
    let started = wait_for_started(&scratch, 1);
    assert_eq!(started.len(), 1, "exactly one Dashboard: {started:?}");
    assert_eq!(
        started[0].1,
        format!("{REOPEN} --after-update"),
        "and it is the reopened one, where it was"
    );
}

#[test]
fn with_no_dashboard_closed_the_setup_program_opens_the_new_one_as_before() {
    if asked_on_the_screen() {
        return;
    }
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let scratch = Scratch::new("none-closed");
    let exe = stand_in_dashboard(&scratch.home());
    // No record: Open-ClosedDashboard opens nothing.
    let (code, launches) = run_setup(&scratch, &installer("Open-ClosedDashboard -Updated"), &[]);
    assert_eq!(code, 0);
    assert_eq!(
        launches,
        format!("{}start\t{} --page=overview\n", asked(&exe), exe.display()),
        "the hand-over's own Dashboard, on the page the updating one stood on (refused by the launch guard)"
    );
    assert!(scratch.started().is_empty());
}

#[test]
fn a_start_with_no_window_yet_a_moment_before_the_setup_s_open_is_the_one_dashboard() {
    if asked_on_the_screen() {
        return;
    }
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let scratch = Scratch::new("race");
    let exe = stand_in_dashboard(&scratch.home());
    // install.ps1's last act is a start that has no window yet - a person's, from the Start menu - and the setup
    // program's open follows within milliseconds.
    let body = format!(
        "Start-Process -FilePath (Join-Path $InstallHome '{DASHBOARD}') -ArgumentList '--page=pending' -WorkingDirectory $InstallHome"
    );
    let (code, launches) = run_setup(&scratch, &installer(&body), &[]);
    assert_eq!(code, 0);
    assert_eq!(launches, asked(&exe), "the two starts collapse into one");
    let started = wait_for_started(&scratch, 1);
    assert_eq!(started.len(), 1, "{started:?}");
    assert_eq!(started[0].1, "--page=pending");
}

/// Runs `check` with the launch guard recording to a file of `scratch` and the process list `processes` stands in for
/// this PC's; the launch record.
fn with_stand_ins<T>(scratch: &Scratch, processes: &str, check: impl FnOnce() -> T) -> (T, String) {
    let record = scratch.0.join("launches.txt");
    let list = scratch.0.join("processes.txt");
    std::fs::write(&list, processes).expect("the stand-in process list");
    // SAFETY: every test of this binary holds ONE_AT_A_TIME while the environment changes.
    unsafe {
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_LAUNCH, &record);
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_PROCESSES, &list);
    }
    let answer = check();
    // SAFETY: as above.
    unsafe {
        std::env::remove_var(car_config::names::ENV_CAR_NO_REAL_LAUNCH);
        std::env::remove_var(car_config::names::ENV_CAR_NO_REAL_PROCESSES);
    }
    let launches = std::fs::read_to_string(&record).unwrap_or_default();
    let _ = std::fs::remove_file(&record);
    (answer, launches)
}

#[test]
fn only_that_very_program_counts_and_never_the_dashboard_waiting_for_the_update() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|held| held.into_inner());
    let scratch = Scratch::new("which");
    let home = scratch.home();
    let exe = home.join(DASHBOARD);
    std::fs::write(&exe, b"MZ").expect("a Dashboard file");
    let text = exe.to_string_lossy().into_owned();
    let line = |pid: u32, path: &str| format!("{pid}\t1\t{DASHBOARD}\t{path}\t\t\n");
    let aside = format!("{text}.old-20261212193752");
    let elsewhere = scratch.0.join("archive").join("payload").join(DASHBOARD);
    let elsewhere = elsewhere.to_string_lossy().into_owned();
    // The update's moved-aside program, a program of the same name elsewhere (the archive's window program) and the
    // Dashboard waiting for the update: none is the installation's Dashboard.
    let others = line(501, &aside) + &line(502, &elsewhere) + &line(503, &text);
    let (runs, _) = with_stand_ins(&scratch, &others, || dashboard_runs(&text, Some(503)));
    assert!(
        !runs,
        "neither the moved-aside, the same name elsewhere nor the waiting one"
    );
    let (opened, launches) = with_stand_ins(&scratch, &others, || {
        open_dashboard_in(
            &home,
            vec![
                (
                    OsString::from("CODEX_AUTO_RESUME_UPDATING_DASHBOARD"),
                    OsString::from("503"),
                ),
                (
                    OsString::from("CODEX_AUTO_RESUME_UPDATING_PAGE"),
                    OsString::from("diagnostics"),
                ),
            ],
        )
    });
    assert_eq!(
        opened,
        DashboardOpen::NotStarted,
        "started, and refused by the launch guard"
    );
    assert_eq!(
        launches,
        format!("{}start\t{text} --page=diagnostics\n", asked(&exe))
    );
    // The installation's own, in another spelling of its path - upper case, forward slashes - with no window yet.
    let spelled = text.to_uppercase().replace('\\', "/");
    let running = others + &line(504, &spelled);
    let (runs, _) = with_stand_ins(&scratch, &running, || dashboard_runs(&text, Some(503)));
    assert!(
        runs,
        "the installation's Dashboard, however its path is spelled"
    );
    let (opened, launches) = with_stand_ins(&scratch, &running, || {
        open_dashboard_in(
            &home,
            vec![(
                OsString::from("CODEX_AUTO_RESUME_UPDATING_DASHBOARD"),
                OsString::from("503"),
            )],
        )
    });
    assert_eq!(opened, DashboardOpen::RunsAlready);
    assert_eq!(
        launches,
        asked(&exe),
        "asked where it is, and nothing started"
    );
    // No Dashboard in the home: nothing is asked or started.
    std::fs::remove_file(&exe).expect("the Dashboard file removed");
    let (opened, launches) =
        with_stand_ins(&scratch, &running, || open_dashboard_in(&home, vec![]));
    assert_eq!(
        (opened, launches.as_str()),
        (DashboardOpen::NotInstalled, "")
    );
}
