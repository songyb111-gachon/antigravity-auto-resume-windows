//! The setup program (`codex-auto-resume-setup.exe`, car_bin::setup_main) and the link handler's windowless program
//! (`codex-auto-resume-link.exe`, car_bin::link_main), run as built (seat covinst, COVERAGE-unreached.md T3: neither had
//! a run). v0.6.26 has no entry point to diff them against - its setup was the C# window and Install.cmd, its link
//! handler the Python launcher - so these are Rust tests, by BRIDGE.md section 4 and the programs' own documents.
//!
//! Each program is copied into a scratch archive of its own. The installer the setup program runs is a stand-in
//! install.ps1 of this test (Windows PowerShell 5.1 runs it, as it runs the real one): it writes the switches it was
//! given and the folder it ran in, prints a line to each stream and ends with the code its folder names. Every start of
//! a program of ours (the Dashboard after setup, the link program's core) is refused by the launch guard
//! (CAR_NO_REAL_LAUNCH, a file here) and recorded, and every run has the other CAR_NO_REAL_* guards and the engine's
//! path at a missing file. Nothing reads or writes this PC's installation, registry or Start menu.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NO_WINDOW: u32 = 0x0800_0000;
const STANDIN: &str = r#"param([switch]$Silent, [switch]$SkipStartup, [switch]$AllowEditionChange, [switch]$DeleteSavedAccounts)
$here = Split-Path -Parent $PSScriptRoot
$given = @()
if ($Silent) { $given += '-Silent' }
if ($SkipStartup) { $given += '-SkipStartup' }
if ($AllowEditionChange) { $given += '-AllowEditionChange' }
if ($DeleteSavedAccounts) { $given += '-DeleteSavedAccounts' }
Set-Content -LiteralPath (Join-Path $here 'given.txt') -Value (($given -join ' ') + '|' + (Get-Location).Path) -Encoding UTF8
[Console]::Out.WriteLine('installing into the scratch home')
[Console]::Error.WriteLine('one line on the error stream')
exit [int](Get-Content -LiteralPath (Join-Path $here 'code.txt'))
"#;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "car-v0627-covinst-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        Scratch(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `program` copied to `<root>\payload\app\bin\<name>` (where the archive has it), with `install\install.ps1` beside
/// the payload when `installer` is true; the copy's path.
fn archive(root: &Path, program: &str, name: &str, installer: bool, code: i32) -> PathBuf {
    let bin = root.join("payload").join("app").join("bin");
    std::fs::create_dir_all(&bin).expect("the archive's bin folder");
    let copy = bin.join(name);
    std::fs::copy(program, &copy).expect("the program copied");
    if installer {
        std::fs::create_dir_all(root.join("install")).expect("the install folder");
        std::fs::write(root.join("install").join("install.ps1"), STANDIN).expect("install.ps1");
    }
    std::fs::write(root.join("code.txt"), code.to_string()).expect("code.txt");
    copy
}

/// The program at `path` with `words`, in a scratch environment of `scratch`: (code, launch record).
fn run(
    scratch: &Path,
    path: &Path,
    words: &[&str],
    change: &[(&str, Option<&str>)],
) -> (i32, String) {
    let record = scratch.join("launches.txt");
    let temp = scratch.join("temp");
    std::fs::create_dir_all(&temp).expect("a temp folder");
    let mut command = Command::new(path);
    command
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .env("TEMP", &temp)
        .env("TMP", &temp)
        .env("USERPROFILE", scratch.join("profile"))
        .env("LOCALAPPDATA", scratch.join("local"))
        .env("APPDATA", scratch.join("appdata"))
        .env("CODEX_HOME", scratch.join("codex"))
        .env("CODEX_AUTO_RESUME_HOME", scratch.join("home"))
        .env("CODEX_AUTO_RESUME_PLUGIN_HOME", scratch.join("home"))
        .env(
            "CODEX_AUTO_RESUME_CODEX_EXE",
            scratch.join("no-codex-here").join("codex.exe"),
        )
        .env(car_config::names::ENV_CAR_NO_REAL_LAUNCH, &record)
        .env(
            car_config::names::ENV_CAR_NO_REAL_POWER,
            scratch.join("power.txt"),
        )
        .env(
            car_config::names::ENV_CAR_NO_REAL_TOAST,
            scratch.join("toasts.txt"),
        )
        .env(
            car_config::names::ENV_CAR_NO_REAL_REGISTRY,
            scratch.join("hives"),
        )
        .env(car_config::names::ENV_CAR_NO_POWER_ACTION, "1");
    for guard in [
        car_config::names::ENV_CAR_NO_REAL_ENGINE,
        car_config::names::ENV_CAR_NO_REAL_PROCESSES,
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
    let status = command.status().expect("the program ran");
    let launches = std::fs::read_to_string(&record).unwrap_or_default();
    let _ = std::fs::remove_file(&record);
    (status.code().unwrap_or(-1), launches)
}

const SETUP: &str = env!("CARGO_BIN_EXE_codex-auto-resume-setup");
const LINK: &str = env!("CARGO_BIN_EXE_codex-auto-resume-link");

#[test]
fn the_setup_program_refuses_what_it_does_not_take_before_running_anything() {
    let scratch = Scratch::new("setup-words");
    let program = archive(&scratch.0, SETUP, "codex-auto-resume-setup.exe", true, 0);
    for (words, want) in [
        (&[][..], car_bin::USAGE),
        (&["-Silent"][..], car_bin::USAGE),
        (&["-Handover"][..], car_bin::USAGE),
        (&["-Handover", "later"][..], car_bin::USAGE),
        (&["-Handover", "install", "-Unknown"][..], car_bin::USAGE),
        (
            &["-Handover", "install", "-Edition", "plain"][..],
            car_bin::USAGE,
        ),
        (
            &["-Handover", "install", "-Edition", "advanced", "-Silent"][..],
            car_bin::EDITION_REFUSED,
        ),
    ] {
        let (code, launches) = run(&scratch.0, &program, words, &[]);
        assert_eq!(code, want, "{words:?}");
        assert_eq!(launches, "", "{words:?}: nothing started");
        assert!(
            !scratch.0.join("given.txt").exists(),
            "{words:?}: the installer did not run"
        );
    }
}

#[test]
fn the_setup_program_runs_the_archives_installer_keeps_its_lines_and_ends_with_its_code() {
    let scratch = Scratch::new("setup-run");
    let program = archive(&scratch.0, SETUP, "codex-auto-resume-setup.exe", true, 7);
    let (code, launches) = run(
        &scratch.0,
        &program,
        &[
            "-handover",
            "UPDATE",
            "-Edition",
            "Standard",
            "-SkipStartup",
            "-DeleteSavedAccounts",
        ],
        &[],
    );
    assert_eq!(code, 7, "the installer's own code");
    assert_eq!(launches, "", "a failed install opens no Dashboard");
    let given = std::fs::read_to_string(scratch.0.join("given.txt")).expect("the installer ran");
    let given = given.trim_start_matches('\u{feff}').trim_end();
    // The archive's folder in either spelling: as this test made it under TEMP, or its long name - a runner's TEMP is the
    // 8.3 C:\Users\RUNNER~1\..., and PowerShell's Get-Location there said the long one (seat ci83, run 47729023097).
    let long = std::fs::canonicalize(&scratch.0).expect("the scratch folder");
    let long = long.to_string_lossy();
    let long = long.strip_prefix(r"\\?\").unwrap_or(&long).to_owned();
    let (switches, folder) = given.split_once('|').expect("switches|folder");
    assert_eq!(
        switches, "-Silent -SkipStartup -DeleteSavedAccounts",
        "install.ps1's own switches"
    );
    assert!(
        folder.eq_ignore_ascii_case(&scratch.0.display().to_string())
            || folder.eq_ignore_ascii_case(&long),
        "install.ps1 ran in the archive's folder: {folder:?}, not {:?} or {long:?}",
        scratch.0
    );
    let log = std::fs::read_to_string(scratch.0.join("temp").join(car_bin::SETUP_LOG))
        .expect("the setup log in TEMP");
    let lines: Vec<&str> = log.lines().collect();
    assert!(lines.contains(&"installing into the scratch home"), "{log}");
    assert!(lines.contains(&"one line on the error stream"), "{log}");
    assert_eq!(
        lines.last(),
        Some(&"The installer ended with code 7."),
        "{log}"
    );
}

#[test]
fn the_setup_program_opens_the_new_dashboard_only_after_an_install_that_succeeded_and_was_not_silent()
 {
    let scratch = Scratch::new("setup-dashboard");
    let program = archive(&scratch.0, SETUP, "codex-auto-resume-setup.exe", true, 0);
    let home = scratch.0.join("home");
    // No Dashboard in the home: nothing to open.
    let (code, launches) = run(&scratch.0, &program, &["-Handover", "install"], &[]);
    assert_eq!((code, launches.as_str()), (0, ""));
    std::fs::create_dir_all(&home).expect("the home");
    let dashboard = home.join("CodexAutoResumeSettings.exe");
    std::fs::write(&dashboard, b"MZ").expect("a Dashboard file");
    let (code, launches) = run(
        &scratch.0,
        &program,
        &["-Handover", "another"],
        &[("CODEX_AUTO_RESUME_UPDATING_DASHBOARD", Some("4242"))],
    );
    assert_eq!(code, 0);
    // v0.6.27 final (beta.6's live acceptance, result 2, R5): an open window is asked to come forward first, where it
    // is, and none running is found (tests/setup_opens_one_dashboard.rs); then the Dashboard is started.
    assert_eq!(
        launches,
        format!("hand_over\t{0}\t\t\nstart\t{0}\n", dashboard.display()),
        "the Dashboard, by its own file and no argument (refused by the launch guard)"
    );
    let (code, launches) = run(
        &scratch.0,
        &program,
        &["-Handover", "install", "-Silent"],
        &[],
    );
    assert_eq!((code, launches.as_str()), (0, ""), "silent: no Dashboard");
    // No home named: the profile's .codex-auto-resume, where there is no Dashboard.
    let (code, launches) = run(
        &scratch.0,
        &program,
        &["-Handover", "install"],
        &[("CODEX_AUTO_RESUME_PLUGIN_HOME", Some("  "))],
    );
    assert_eq!((code, launches.as_str()), (0, ""));
}

#[test]
fn the_setup_program_fails_with_one_where_nothing_can_be_run() {
    let scratch = Scratch::new("setup-nothing");
    // No install\install.ps1 four folders up.
    let program = archive(&scratch.0, SETUP, "codex-auto-resume-setup.exe", false, 0);
    let (code, launches) = run(&scratch.0, &program, &["-Handover", "install"], &[]);
    assert_eq!((code, launches.as_str()), (car_bin::FAILED, ""));
    // No Windows PowerShell by the system folder: SystemRoot and windir both gone, or empty.
    let other = Scratch::new("setup-no-system");
    let program = archive(&other.0, SETUP, "codex-auto-resume-setup.exe", true, 0);
    for change in [
        [("SystemRoot", None), ("windir", None)],
        [("SystemRoot", Some("")), ("windir", Some(""))],
        [
            ("SystemRoot", Some(r"Z:\no windows here")),
            ("windir", None),
        ],
    ] {
        let (code, launches) = run(&other.0, &program, &["-Handover", "install"], &change);
        assert_eq!(
            (code, launches.as_str()),
            (car_bin::FAILED, ""),
            "{change:?}"
        );
        assert!(!other.0.join("given.txt").exists(), "{change:?}");
    }
}

#[test]
fn the_link_program_starts_the_core_beside_it_with_its_words_or_ends_with_one() {
    let scratch = Scratch::new("link");
    let bin = scratch.0.join("app").join("bin");
    std::fs::create_dir_all(&bin).expect("the bin folder");
    let program = bin.join(car_bin::LINK_PROGRAM);
    std::fs::copy(LINK, &program).expect("the link program copied");
    // No core beside it: 1, and nothing started.
    let (code, launches) = run(
        &scratch.0,
        &program,
        &["activate", "codex-auto-resume:x"],
        &[],
    );
    assert_eq!((code, launches.as_str()), (1, ""));
    // A folder of the core's name is no core.
    std::fs::create_dir_all(bin.join("codex-auto-resume.exe")).expect("a folder");
    let (code, launches) = run(&scratch.0, &program, &["activate", "x"], &[]);
    assert_eq!((code, launches.as_str()), (1, ""));
    std::fs::remove_dir(bin.join("codex-auto-resume.exe")).expect("the folder gone");
    // The core beside it: started with the words as given (refused by the launch guard, so 1, as a start that failed).
    let core = bin.join("codex-auto-resume.exe");
    std::fs::write(&core, b"MZ").expect("a core file");
    let words = [
        "--home",
        r"C:\a home\with space",
        "activate",
        "codex-auto-resume:open?row=1&x=\"q\"",
    ];
    let (code, launches) = run(&scratch.0, &program, &words, &[]);
    assert_eq!(code, 1);
    let mut argv = vec![core.to_string_lossy().into_owned()];
    argv.extend(words.iter().map(|each| (*each).to_owned()));
    assert_eq!(
        launches,
        format!("start\t{}\n", car_platform::cmdline::list2cmdline(&argv))
    );
}

// Seat covhost wrote a file of this name on its own (2fa74a7fd) beside seat covinst's (1bab2bf27); Integration b2 keeps
// both whole, covhost's runs in a module of their own so each seat's helpers keep their names.
mod covhost {
    //! Seat covhost: the three small programs of car-bin's library that no test ran - `codex-auto-resume-setup.exe`
    //! (`setup_main`: `run_logged`, `keep`, `powershell`, `install_home`, `open_dashboard`), `codex-auto-resume-link.exe`
    //! (`link_main`) and the proof core `car-core-proof.exe` (`core_main`, `test_double`). None has a v0.6.26 entry point to
    //! diff against: the setup program and the link program are new in the Rust line (BRIDGE.md section 4, review install2
    //! note 3) and the proof core stands in for the tag's test double, so each is held to its own documented rule here.
    //!
    //! Every program is a copy of the built one in a scratch folder laid out as the archive or the installation lays it
    //! out; every run names a scratch TEMP, profile and installation home, so nothing reaches this PC's install. The
    //! installer is a scratch `install.ps1` of the test's own. A start that would outlive its caller (the Dashboard after
    //! setup, the link program's core) runs under `CAR_NO_REAL_LAUNCH` naming a scratch record - refused and written there,
    //! never started - except the one link run that starts a scratch copy of the proof core on purpose, as car-platform's
    //! own start tests run without that guard.

    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    const LAUNCH: &str = car_config::names::ENV_CAR_NO_REAL_LAUNCH;

    /// A fresh scratch folder of this test's own.
    fn scratch(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!(
            "car-covhost-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        folder
    }

    fn copy_program(built: &str, to: &Path) {
        std::fs::create_dir_all(to.parent().expect("a folder")).expect("the program's folder");
        std::fs::copy(built, to).expect("a copy of the built program");
    }

    fn powershell() -> PathBuf {
        let system = std::env::var_os("SystemRoot").expect("SystemRoot");
        PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    }

    /// The archive's layout: `<root>\payload\app\bin\codex-auto-resume-setup.exe` and `<root>\install\install.ps1`
    /// (`script`, or none). The setup program's path.
    fn archive(root: &Path, script: Option<&str>) -> PathBuf {
        let program = root.join(r"payload\app\bin\codex-auto-resume-setup.exe");
        copy_program(env!("CARGO_BIN_EXE_codex-auto-resume-setup"), &program);
        if let Some(script) = script {
            let install = root.join("install");
            std::fs::create_dir_all(&install).expect("install");
            std::fs::write(install.join("install.ps1"), script).expect("install.ps1");
        }
        program
    }

    /// A command for `program` with every per-user place in `root`: TEMP/TMP, the profile, the installation home.
    fn sealed(program: &Path, root: &Path) -> Command {
        let temp = root.join("temp");
        let profile = root.join("profile");
        let home = root.join("home");
        for folder in [&temp, &profile, &home] {
            std::fs::create_dir_all(folder).expect("a scratch place");
        }
        let mut command = Command::new(program);
        command
            .env("TEMP", &temp)
            .env("TMP", &temp)
            .env("USERPROFILE", &profile)
            .env("CODEX_AUTO_RESUME_PLUGIN_HOME", &home)
            .env(LAUNCH, root.join("launch.txt"))
            .env_remove("CODEX_AUTO_RESUME_TEST_CORE")
            .env_remove("CODEX_AUTO_RESUME_TEST_CORE_SCRIPT");
        command
    }

    fn code_of(command: &mut Command) -> i32 {
        command
            .status()
            .expect("the program ran")
            .code()
            .expect("an exit code")
    }

    fn text(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    const PRINTS: &str = "Write-Output 'out one'\r\nWrite-Output 'out two'\r\n[Console]::Error.WriteLine('err one')\r\nexit 7\r\n";
    const SUCCEEDS: &str = "Write-Output 'installed'\r\nexit 0\r\n";

    #[test]
    fn setup_runs_the_archives_installer_and_keeps_what_it_printed() {
        let root = scratch("setup-log");
        let program = archive(&root, Some(PRINTS));
        let code = code_of(sealed(&program, &root).args([
            "-Handover",
            "install",
            "-Edition",
            "standard",
            "-Silent",
        ]));
        assert_eq!(code, 7, "the installer's own code");
        let log = text(&root.join(r"temp\CodexAutoResume-Setup.log"));
        let lines: Vec<&str> = log.lines().collect();
        for line in ["out one", "out two", "err one"] {
            assert!(lines.contains(&line), "{line:?} kept, in {log:?}");
        }
        assert_eq!(
            lines.last(),
            Some(&"The installer ended with code 7."),
            "{log:?}"
        );
        assert_eq!(
            lines.len(),
            4,
            "every line once, no carriage return left: {log:?}"
        );
        assert!(!log.contains('\r'));
        // A failed install opens no Dashboard, even without -Silent.
        std::fs::write(root.join(r"home\CodexAutoResumeSettings.exe"), b"MZ").expect("a Dashboard");
        let code = code_of(sealed(&program, &root).args(["-Handover", "update"]));
        assert_eq!(code, 7);
        assert_eq!(
            text(&root.join("launch.txt")),
            "",
            "no Dashboard after a failure"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn setup_opens_the_new_dashboard_after_an_install_that_succeeded() {
        let root = scratch("setup-dashboard");
        let program = archive(&root, Some(SUCCEEDS));
        // No Dashboard in the installation: nothing is started, the install still succeeded.
        let code = code_of(sealed(&program, &root).args(["-Handover", "another"]));
        assert_eq!(code, 0);
        assert_eq!(text(&root.join("launch.txt")), "");
        // The installation's Dashboard, by its own file, with no argument (refused and recorded by the launch guard).
        let dashboard = root.join(r"home\CodexAutoResumeSettings.exe");
        std::fs::write(&dashboard, b"MZ").expect("a Dashboard");
        let code = code_of(
            sealed(&program, &root)
                .args([
                    "-HANDOVER",
                    "Install",
                    "-edition",
                    "STANDARD",
                    "-SkipStartup",
                ])
                .env("CODEX_AUTO_RESUME_UPDATING_DASHBOARD", "4242"),
        );
        assert_eq!(code, 0);
        // v0.6.27 final (beta.6's live acceptance, result 2, R5): an open window is asked to come forward first, where
        // it is, and none running is found (tests/setup_opens_one_dashboard.rs); then the Dashboard is started.
        assert_eq!(
            text(&root.join("launch.txt")),
            format!("hand_over\t{0}\t\t\nstart\t{0}\n", dashboard.display())
        );
        // -Silent: no Dashboard.
        let code = code_of(sealed(&program, &root).args(["-Handover", "install", "-Silent"]));
        assert_eq!(code, 0);
        assert_eq!(text(&root.join("launch.txt")).lines().count(), 2);
        let log = text(&root.join(r"temp\CodexAutoResume-Setup.log"));
        assert_eq!(log, "installed\nThe installer ended with code 0.\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn setup_opens_the_new_dashboard_on_the_page_the_updating_one_stood_on() {
        // v0.6.27-beta.4 (beta.3's live acceptance, W5 note 12): the Dashboard that starts an update names its page in
        // CODEX_AUTO_RESUME_UPDATING_PAGE; the new one opens on it. Anything that is not a page of the window: no page.
        let root = scratch("setup-page");
        let program = archive(&root, Some(SUCCEEDS));
        let dashboard = root.join(r"home\CodexAutoResumeSettings.exe");
        std::fs::create_dir_all(dashboard.parent().expect("a folder")).expect("the home");
        std::fs::write(&dashboard, b"MZ").expect("a Dashboard");
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "update"])
                .env("CODEX_AUTO_RESUME_UPDATING_DASHBOARD", "4242")
                .env("CODEX_AUTO_RESUME_UPDATING_PAGE", "pending"),
        );
        assert_eq!(code, 0);
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "update"])
                .env("CODEX_AUTO_RESUME_UPDATING_PAGE", "pending --uninstall"),
        );
        assert_eq!(code, 0);
        assert_eq!(
            text(&root.join("launch.txt")),
            format!(
                "hand_over\t{0}\t\t\nstart\t{0} --page=pending\nhand_over\t{0}\t\t\nstart\t{0}\n",
                dashboard.display()
            )
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn setup_finds_the_installation_in_the_profile_where_no_home_is_named() {
        let root = scratch("setup-profile");
        let program = archive(&root, Some(SUCCEEDS));
        let dashboard = root.join(r"profile\.codex-auto-resume\CodexAutoResumeSettings.exe");
        std::fs::create_dir_all(dashboard.parent().expect("a folder")).expect("the profile's home");
        std::fs::write(&dashboard, b"MZ").expect("a Dashboard");
        // A home named by blanks is no home: the profile's `.codex-auto-resume`.
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "install"])
                .env("CODEX_AUTO_RESUME_PLUGIN_HOME", "  "),
        );
        assert_eq!(code, 0);
        assert_eq!(
            text(&root.join("launch.txt")),
            format!("hand_over\t{0}\t\t\nstart\t{0}\n", dashboard.display())
        );
        // No profile and no home: nowhere to look, nothing started.
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "install"])
                .env_remove("CODEX_AUTO_RESUME_PLUGIN_HOME")
                .env("USERPROFILE", ""),
        );
        assert_eq!(code, 0);
        assert_eq!(text(&root.join("launch.txt")).lines().count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn setup_refuses_before_it_runs_anything() {
        let root = scratch("setup-refusals");
        let program = archive(&root, Some(SUCCEEDS));
        let cases: [(&[&str], i32); 8] = [
            (&[], 2),
            (&["-Edition", "standard"], 2),
            (&["-Handover"], 2),
            (&["-Handover", "repair"], 2),
            (&["-Handover", "install", "-Edition", "pro"], 2),
            (&["-Handover", "install", "-Quiet"], 2),
            (&["-Handover", "install", "-Edition", "advanced"], 14),
            (
                &["-Handover", "update", "-Edition", "Advanced", "-Silent"],
                14,
            ),
        ];
        for (words, expected) in cases {
            let code = code_of(sealed(&program, &root).args(words));
            assert_eq!(code, expected, "{words:?}");
        }
        assert!(
            !root.join(r"temp\CodexAutoResume-Setup.log").exists(),
            "nothing ran"
        );
        // Windows PowerShell is found by the system folder alone: SystemRoot where it is set (an empty one is none, and
        // windir is not asked then), else windir, else nothing (1, and no installer run: no log).
        let log = root.join(r"temp\CodexAutoResume-Setup.log");
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "install", "-Silent"])
                .env("SystemRoot", "")
                .env(
                    "windir",
                    std::env::var_os("SystemRoot").expect("SystemRoot"),
                ),
        );
        assert_eq!(code, 1, "an empty SystemRoot is no system folder");
        assert!(!log.exists());
        sealed(&program, &root)
            .args(["-Handover", "install", "-Silent"])
            .env_remove("SystemRoot")
            .env(
                "windir",
                std::env::var_os("SystemRoot").expect("SystemRoot"),
            )
            .status()
            .expect("ran");
        assert!(
            text(&log).contains("The installer ended with code"),
            "windir in SystemRoot's place: the installer ran"
        );
        std::fs::remove_file(&log).expect("the log");
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "install", "-Silent"])
                .env_remove("SystemRoot")
                .env("windir", ""),
        );
        assert_eq!(code, 1, "no system folder: no PowerShell");
        let code = code_of(
            sealed(&program, &root)
                .args(["-Handover", "install", "-Silent"])
                .env("SystemRoot", root.join("nowhere"))
                .env_remove("windir"),
        );
        assert_eq!(code, 1, "a system folder with no PowerShell");
        assert!(!log.exists());
        // Out of the archive's layout (no install\install.ps1 four folders up): 1, nothing run.
        let flat = scratch("setup-flat");
        let lone = flat.join("codex-auto-resume-setup.exe");
        copy_program(env!("CARGO_BIN_EXE_codex-auto-resume-setup"), &lone);
        assert_eq!(
            code_of(sealed(&lone, &flat).args(["-Handover", "install"])),
            1
        );
        let bare = scratch("setup-bare");
        let program = archive(&bare, None);
        assert_eq!(
            code_of(sealed(&program, &bare).args(["-Handover", "install"])),
            1
        );
        for folder in [root, flat, bare] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// The proof core's test double as a recorder: Windows PowerShell running `& { ... }` over the words it is handed,
    /// writing them (and the program the double was handed by) to `marker` and ending with 5.
    fn recorder(marker: &Path) -> String {
        format!(
            "& {{ Set-Content -LiteralPath '{}' -Value (($args -join '|') + '#' + [IO.Path]::GetFileName($env:CODEX_AUTO_RESUME_TEST_CORE_EXE)) -Encoding Ascii; exit 5 }}",
            marker.display()
        )
    }

    #[test]
    fn the_link_program_hands_its_words_to_the_core_beside_it() {
        let root = scratch("link");
        let bin = root.join(r"app\bin");
        let link = bin.join("codex-auto-resume-link.exe");
        copy_program(env!("CARGO_BIN_EXE_codex-auto-resume-link"), &link);
        // No core beside it: 1, nothing started.
        assert_eq!(code_of(sealed(&link, &root).args(["activate", "x"])), 1);
        assert_eq!(text(&root.join("launch.txt")), "");
        // A core beside it, under the launch guard: refused (1) and recorded with the words.
        let core = bin.join("codex-auto-resume.exe");
        copy_program(env!("CARGO_BIN_EXE_car-core-proof"), &core);
        assert_eq!(
            code_of(sealed(&link, &root).args(["activate", "two words"])),
            1
        );
        assert_eq!(
            text(&root.join("launch.txt")),
            format!("start\t{} activate \"two words\"\n", core.display())
        );
        // Started on purpose (this one run without the launch guard): the scratch proof core, whose test double records
        // the words and ends with 5 - the link program's own code.
        let marker = root.join("marker.txt");
        let code = code_of(
            sealed(&link, &root)
                .args(["activate", "row"])
                .env_remove(LAUNCH)
                .env("CODEX_AUTO_RESUME_TEST_CORE", powershell())
                .env("CODEX_AUTO_RESUME_TEST_CORE_SCRIPT", recorder(&marker)),
        );
        assert_eq!(code, 5);
        assert_eq!(
            text(&marker).trim_end(),
            "activate|row#codex-auto-resume.exe"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_proof_core_answers_through_its_test_double_or_refuses() {
        let root = scratch("proof");
        let proof = root.join("codex-auto-resume.exe");
        copy_program(env!("CARGO_BIN_EXE_car-core-proof"), &proof);
        // No double: one line naming the words, and NOT_PORTED.
        let out = sealed(&proof, &root)
            .args(["status", "--json"])
            .output()
            .expect("ran");
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
            "codex-auto-resume: `status --json` is not ported yet (stub core); nothing was done\n"
        );
        // A double that is not a file: 1, and why.
        let out = sealed(&proof, &root)
            .arg("status")
            .env("CODEX_AUTO_RESUME_TEST_CORE", root.join("missing.exe"))
            .output()
            .expect("ran");
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("which is not a file; nothing was done")
        );
        // A double that is a file: its code, the words after its script, TEST_CORE_EXE naming the proof core.
        let marker = root.join("marker.txt");
        let code = code_of(
            sealed(&proof, &root)
                .args(["install", "now"])
                .env("CODEX_AUTO_RESUME_TEST_CORE", powershell())
                .env("CODEX_AUTO_RESUME_TEST_CORE_SCRIPT", recorder(&marker))
                .env("CODEX_AUTO_RESUME_TEST_CORE_EXE", "stale"),
        );
        assert_eq!(code, 5);
        assert_eq!(
            text(&marker).trim_end(),
            "install|now#codex-auto-resume.exe"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
