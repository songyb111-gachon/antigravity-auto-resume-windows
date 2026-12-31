//! Seat f6one (STANDARDS F6): the compatibility refresh's PowerShell line, pinned as `run_refresh` built it before the
//! one builder (`car_platform::pwsh::argv`) and the one lookup (`car_platform::pwsh::under`) took it over. The runner is
//! a stand-in that keeps the argv and starts nothing; the "Windows folder" is a scratch folder with an empty file where
//! powershell.exe would be.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use car_codex::compat::evaluator::{Ran, Runner, run_refresh};

struct Keeps(RefCell<Vec<Vec<String>>>);

impl Runner for Keeps {
    fn run(&self, argv: &[String], _env: &[(OsString, OsString)], _timeout: f64) -> Ran {
        self.0.borrow_mut().push(argv.to_vec());
        Ran::Failed
    }
}

fn scratch(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("car-codex-f6one-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let shell = base
        .join("Windows")
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0");
    std::fs::create_dir_all(&shell).unwrap();
    std::fs::write(shell.join("powershell.exe"), b"").unwrap();
    std::fs::create_dir_all(base.join("project").join("scripts")).unwrap();
    std::fs::write(
        base.join("project").join("scripts").join("bootstrap.ps1"),
        b"#",
    )
    .unwrap();
    base
}

fn line(root_name: &str, root: &str, project: &Path, script: Option<&str>) -> Vec<String> {
    let runner = Keeps(RefCell::new(Vec::new()));
    let env = vec![(OsString::from(root_name), OsString::from(root))];
    let _ = run_refresh(
        r"C:\ExampleUser\home",
        script,
        &project.to_string_lossy(),
        &env,
        Some(5.0),
        &runner,
    );
    let mut lines = runner.0.into_inner();
    assert_eq!(lines.len(), 1, "one line for {root}");
    lines.remove(0)
}

fn want(shell: &str, script: &str) -> Vec<String> {
    [
        shell,
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        script,
        "-Compatibility",
    ]
    .iter()
    .map(|each| (*each).to_owned())
    .collect()
}

#[test]
fn the_refresh_line_is_the_one_it_was() {
    let base = scratch("line");
    let windows = base.join("Windows").to_string_lossy().into_owned();
    let shell = format!(r"{windows}\System32\WindowsPowerShell\v1.0\powershell.exe");
    let project = base.join("project");
    let script = format!(r"{}\scripts\bootstrap.ps1", project.to_string_lossy());
    // The project's own script, the Windows folder as given.
    assert_eq!(
        line("SystemRoot", &windows, &project, None),
        want(&shell, &script)
    );
    // The name read without regard to case; the folder with forward slashes, doubled and trailing separators, tidied
    // as pathlib tidies it.
    let slashed = windows.replace('\\', "/");
    assert_eq!(
        line("SYSTEMROOT", &slashed, &project, None),
        want(&shell, &script)
    );
    let ragged = format!("{}//", windows.replacen('\\', r"\\", 1));
    assert_eq!(
        line("systemroot", &ragged, &project, None),
        want(&shell, &script)
    );
    // A script handed, with forward slashes: tidied too.
    let handed = script.replace('\\', "/");
    assert_eq!(
        line("SystemRoot", &slashed, &project, Some(&handed)),
        want(&shell, &script)
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn no_shell_under_the_folder_runs_nothing() {
    let base = scratch("none");
    let runner = Keeps(RefCell::new(Vec::new()));
    let env = vec![(
        OsString::from("SystemRoot"),
        base.join("Elsewhere").into_os_string(),
    )];
    let found = run_refresh(
        r"C:\ExampleUser\home",
        None,
        &base.join("project").to_string_lossy(),
        &env,
        Some(5.0),
        &runner,
    );
    assert!(runner.0.borrow().is_empty());
    assert!(format!("{:?}", found.unwrap()).contains("incomplete"));
    let _ = std::fs::remove_dir_all(&base);
}

/// The refresh's shell path as `run_refresh` joined it before (ntpath's join, part by part, then pathlib's text) and as
/// car-platform's one lookup joins it now, the same for every kind of folder a SystemRoot can name.
#[test]
fn the_one_lookup_gives_the_refresh_the_path_it_joined() {
    use car_config::winpath;
    let before = |root: &str| {
        winpath::path_str(&winpath::join(
            &winpath::join(
                &winpath::join(&winpath::join(root, "System32"), "WindowsPowerShell"),
                "v1.0",
            ),
            "powershell.exe",
        ))
    };
    let now = |root: &str| winpath::path_str(&car_platform::pwsh::under(root).to_string_lossy());
    for root in [
        r"C:\Windows",
        "C:/Windows",
        r"C:\Windows\",
        "C:/Windows/",
        r"C:\\Windows",
        "C:/./Windows",
        r"C:\Windows\..\Windows",
        "C:",
        r"C:\",
        "",
        ".",
        "Windows",
        r"\Windows",
        r"\\server\share",
        r"\\server\share\Windows",
        "//server/share/Windows/",
        r"\\?\C:\Windows",
        r"\\.\C:\Windows",
        r"D:\Odd Root",
        "D:/Odd Root//",
        r"C:\Windows\ ",
        r"C:\Windows.",
    ] {
        assert_eq!(now(root), before(root), "{root:?}");
    }
}
