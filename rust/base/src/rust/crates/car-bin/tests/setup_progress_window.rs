//! The setup program's progress window during a handover (v0.6.27-beta.4, the maintainer's decision 5 of 2026-12-10;
//! ACC-BETA-FINDINGS finding 2: codex-auto-resume-setup.exe showed no window while it installed).
//!
//! `progress_argv` names the archive's window program with `--setup-progress <mode>` (src/gui/InstallerFlow.cs,
//! InstallerHandover), none for `-Silent` or an archive without it; `run_handed` hands the window every line the
//! installer prints and, last, the installer's code, keeps the window's counts out of the log, asks install.ps1 for them,
//! and waits for the window within its limits - ending it past them. The installer and the window here are Windows
//! PowerShell 5.1 stand-ins of this test (never the product's window or installer), in a scratch folder; the log is the
//! test's own file, never the user's TEMP.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use car_bin::{
    Handover, PROGRESS_END, PROGRESS_SWITCH, WINDOW_PROGRAM, is_progress_line, progress_argv,
    run_handed,
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "car-v0627-setupsmall-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&folder).expect("the scratch folder");
        Scratch(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn powershell() -> String {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    Path::new(&system)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
        .to_string_lossy()
        .into_owned()
}

fn script(folder: &Path, name: &str, body: &str) -> Vec<String> {
    let path = folder.join(name);
    std::fs::write(&path, body).expect("a stand-in script");
    vec![
        powershell(),
        "-NoLogo".into(),
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-ExecutionPolicy".into(),
        "Bypass".into(),
        "-File".into(),
        path.to_string_lossy().into_owned(),
    ]
}

fn handover(mode: Option<&str>, silent: bool) -> Handover {
    Handover {
        mode: mode.map(str::to_owned),
        edition: Some("standard".into()),
        silent,
        ..Handover::default()
    }
}

const INSTALLER: &str = r#"[Console]::Out.WriteLine('Codex Auto Resume')
[Console]::Out.WriteLine('  Stopping the running watcher so the new version takes over')
[Console]::Out.WriteLine('counted: ' + [string]$env:CODEX_AUTO_RESUME_PROGRESS_LINES)
[Console]::Out.WriteLine('progress: files 3/10')
[Console]::Error.WriteLine('  [!]  one line on the error stream')
exit 3
"#;

// The window stand-in: everything it is handed, to window.txt, until its input ends.
const WINDOW: &str = r#"$all = [Console]::In.ReadToEnd()
[IO.File]::WriteAllText((Join-Path $PSScriptRoot 'window.txt'), $all)
"#;

// A window that reads nothing and stays open.
const STUCK: &str = "Start-Sleep -Seconds 120\n";

#[test]
fn the_window_is_the_archives_window_program_with_the_handovers_mode_and_none_for_a_silent_run() {
    let scratch = Scratch::new("argv");
    assert_eq!(
        progress_argv(&scratch.0, &handover(Some("update"), false)),
        None,
        "no window program in the archive"
    );
    std::fs::create_dir_all(scratch.0.join("payload")).expect("payload");
    let program = scratch.0.join("payload").join(WINDOW_PROGRAM);
    std::fs::write(&program, b"MZ").expect("a stand-in window program");
    for mode in ["update", "another", "install"] {
        assert_eq!(
            progress_argv(&scratch.0, &handover(Some(mode), false)),
            Some(vec![
                program.to_string_lossy().into_owned(),
                PROGRESS_SWITCH.to_owned(),
                mode.to_owned()
            ])
        );
    }
    assert_eq!(
        progress_argv(&scratch.0, &handover(Some("update"), true)),
        None,
        "-Silent shows nothing"
    );
    assert_eq!(progress_argv(&scratch.0, &handover(None, false)), None);
    assert_eq!(PROGRESS_SWITCH, "--setup-progress");
    assert_eq!(PROGRESS_END, "codex-auto-resume-setup: ended ");
}

#[test]
fn a_progress_line_is_read_as_the_setup_window_reads_one() {
    for line in [
        "progress: files 3/10",
        "  progress: remove_files 0/1",
        "progress: setup 7/7",
    ] {
        assert!(is_progress_line(line), "{line}");
    }
    for line in [
        "progress: files 11/10",
        "progress: files 1/0",
        "progress: Files 1/2",
        "progress: files 1/2 more",
        "progress files 1/2",
        "Copying the program files into place",
        "progress: files -1/2",
    ] {
        assert!(!is_progress_line(line), "{line}");
    }
}

#[test]
fn the_window_is_handed_every_line_and_the_code_last_and_the_log_keeps_all_but_the_counts() {
    let scratch = Scratch::new("handed");
    let log = scratch.0.join("setup.log");
    let code = run_handed(
        script(&scratch.0, "installer.ps1", INSTALLER),
        &scratch.0,
        &log,
        Some(script(&scratch.0, "window.ps1", WINDOW)),
        (Duration::from_secs(60), Duration::from_secs(60)),
    );
    assert_eq!(code, 3);
    let shown =
        std::fs::read_to_string(scratch.0.join("window.txt")).expect("what the window was handed");
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(
        lines.last(),
        Some(&"codex-auto-resume-setup: ended 3"),
        "{shown}"
    );
    for wanted in [
        "  Stopping the running watcher so the new version takes over",
        "progress: files 3/10",
        "  [!]  one line on the error stream",
        "counted: 1",
    ] {
        assert!(lines.contains(&wanted), "{wanted} in {shown}");
    }
    let kept = std::fs::read_to_string(&log).expect("the log");
    assert!(
        kept.contains("  Stopping the running watcher so the new version takes over"),
        "{kept}"
    );
    assert!(
        kept.contains("  [!]  one line on the error stream"),
        "{kept}"
    );
    assert!(
        !kept.contains("progress: files"),
        "the counts are the window's alone: {kept}"
    );
    assert!(
        kept.trim_end()
            .ends_with("The installer ended with code 3."),
        "{kept}"
    );
}

#[test]
fn without_a_window_the_installer_is_asked_for_no_counts_and_runs_as_before() {
    let scratch = Scratch::new("none");
    let log = scratch.0.join("setup.log");
    let code = run_handed(
        script(&scratch.0, "installer.ps1", INSTALLER),
        &scratch.0,
        &log,
        None,
        (Duration::from_secs(1), Duration::from_secs(1)),
    );
    assert_eq!(code, 3);
    let kept = std::fs::read_to_string(&log).expect("the log");
    assert!(
        kept.contains("counted: \r\n") || kept.contains("counted: \n"),
        "{kept}"
    );
}

#[test]
fn a_window_that_stays_past_its_limit_is_ended_and_the_installers_code_still_stands() {
    let scratch = Scratch::new("stuck");
    let log = scratch.0.join("setup.log");
    let started = Instant::now();
    let code = run_handed(
        script(&scratch.0, "installer.ps1", INSTALLER),
        &scratch.0,
        &log,
        Some(script(&scratch.0, "window.ps1", STUCK)),
        (Duration::from_secs(2), Duration::from_secs(2)),
    );
    assert_eq!(code, 3);
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "{:?}",
        started.elapsed()
    );
    let kept = std::fs::read_to_string(&log).expect("the log");
    assert!(
        kept.contains("The progress window was still open; it was closed."),
        "{kept}"
    );
}

#[test]
fn a_window_that_cannot_be_started_costs_the_installation_nothing() {
    let scratch = Scratch::new("missing");
    let log = scratch.0.join("setup.log");
    let code = run_handed(
        script(&scratch.0, "installer.ps1", INSTALLER),
        &scratch.0,
        &log,
        Some(vec![
            scratch
                .0
                .join("no-such-window.exe")
                .to_string_lossy()
                .into_owned(),
        ]),
        (Duration::from_secs(1), Duration::from_secs(1)),
    );
    assert_eq!(code, 3);
    let kept = std::fs::read_to_string(&log).expect("the log");
    assert!(
        kept.contains("The progress window could not be started"),
        "{kept}"
    );
    assert!(
        kept.trim_end()
            .ends_with("The installer ended with code 3."),
        "{kept}"
    );
}
