//! Seat f6one (STANDARDS F6): the PowerShell lines car-platform builds, pinned as they were before the one builder
//! (`pwsh::argv`) and the one lookup (`pwsh::under`) took them over. Nothing is started and nothing is written.

use std::path::Path;

use car_platform::{addremove, pwsh};

/// The Windows folder this machine names, as the lines name it (CI's and this PC's need no tidying).
fn system_root() -> String {
    let root = std::env::var("SystemRoot").expect("SystemRoot is set on Windows");
    assert!(
        !root.contains('/') && !root.ends_with('\\'),
        "a SystemRoot the pin does not cover: {root}"
    );
    root
}

#[test]
fn the_inline_script_line_is_the_one_it_was() {
    assert_eq!(
        pwsh::script_argv(
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            "Write-Output 'x'"
        ),
        [
            r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Write-Output 'x'",
        ]
    );
}

#[test]
fn the_apps_entry_uninstall_line_is_the_one_it_was() {
    let shell = format!(
        r"{}\System32\WindowsPowerShell\v1.0\powershell.exe",
        system_root()
    );
    let home = Path::new(r"C:\Example Home\.codex-auto-resume-f6one-pin");
    assert!(!home.exists());
    // quote_all: every argument in double quotes, as the reference's entry has it.
    assert_eq!(
        addremove::uninstall_command(home, false),
        format!(
            r#""{shell}" "-NoLogo" "-NoProfile" "-ExecutionPolicy" "Bypass" "-File" "C:\Example Home\.codex-auto-resume-f6one-pin\uninstall\install.ps1" "-Uninstall""#
        )
    );
    assert_eq!(
        addremove::uninstall_command(home, true),
        format!(
            r#""{shell}" "-NoLogo" "-NoProfile" "-ExecutionPolicy" "Bypass" "-File" "C:\Example Home\.codex-auto-resume-f6one-pin\uninstall\install.ps1" "-Uninstall" "-Silent""#
        )
    );
    let plain = Path::new(r"C:\ExampleUser\.codex-auto-resume-f6one-pin");
    assert_eq!(
        addremove::uninstall_command(plain, true),
        format!(
            r#""{shell}" "-NoLogo" "-NoProfile" "-ExecutionPolicy" "Bypass" "-File" "C:\ExampleUser\.codex-auto-resume-f6one-pin\uninstall\install.ps1" "-Uninstall" "-Silent""#
        )
    );
}

/// Home folders whose names a command line could break on besides a space: an apostrophe (PowerShell's quote), an
/// ampersand (cmd's and PowerShell's operator), Korean, and Turkish's dotted capital I (which lowercases to two
/// characters). Each is `(what, folder)`.
const AWKWARD: [(&str, &str); 4] = [
    ("apostrophe", "O'Brien"),
    ("ampersand", "R&D"),
    ("korean", "\u{c0ac}\u{c6a9}\u{c790}"),
    ("turkish", "\u{130}stanbul"),
];

fn awkward_home(folder: &str) -> String {
    format!(r"C:\ExampleUser\{folder}\.codex-auto-resume-f6one-pin")
}

/// The refresh's argv (car-codex `run_refresh`, the one builder's `-File` form) with an awkward script path: the path is
/// one argument, unchanged, and the command line the child is started with is v0.6.26's `subprocess.list2cmdline` of
/// it - every argument bare, none of these characters quoted or escaped (measured on the reference 2026-12-08) - which
/// Windows splits back into the same arguments.
#[test]
fn an_awkward_script_path_is_one_argument_unchanged() {
    let shell = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
    for (what, folder) in AWKWARD {
        let script = format!(r"{}\scripts\bootstrap.ps1", awkward_home(folder));
        let switches = pwsh::Switches {
            no_logo: false,
            non_interactive: true,
        };
        let argv = pwsh::argv(
            shell,
            switches,
            pwsh::Run::File(&script, &["-Compatibility"]),
        );
        assert_eq!(
            argv,
            [
                shell,
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script,
                "-Compatibility"
            ],
            "{what}"
        );
        let line = car_platform::spawn::Spawn::new(argv.clone()).command_line();
        assert_eq!(
            line,
            format!(
                r"{shell} -NoProfile -NonInteractive -ExecutionPolicy Bypass -File {script} -Compatibility"
            ),
            "{what}: v0.6.26's list2cmdline"
        );
        assert_eq!(
            car_platform::cmdline::parse_command(&line),
            argv,
            "{what}: Windows splits it back"
        );
    }
}

/// The Apps entry's uninstall line for an awkward home: v0.6.26's `uninstall_command` (every argument in double quotes,
/// measured on the reference 2026-12-08), with the script's path one argument, unchanged, when Windows splits it.
#[test]
fn an_awkward_home_is_one_argument_unchanged_in_the_apps_entry() {
    let shell = format!(
        r"{}\System32\WindowsPowerShell\v1.0\powershell.exe",
        system_root()
    );
    for (what, folder) in AWKWARD {
        let home = awkward_home(folder);
        assert!(!Path::new(&home).exists());
        let script = format!(r"{home}\uninstall\install.ps1");
        let line = addremove::uninstall_command(Path::new(&home), true);
        assert_eq!(
            line,
            format!(
                r#""{shell}" "-NoLogo" "-NoProfile" "-ExecutionPolicy" "Bypass" "-File" "{script}" "-Uninstall" "-Silent""#
            ),
            "{what}"
        );
        let split = car_platform::cmdline::parse_command(&line);
        assert_eq!(split.len(), 9, "{what}: {split:?}");
        assert_eq!(split[6], script, "{what}");
    }
}

/// The one lookup under an awkward Windows folder: the folder is kept as given, character for character.
#[test]
fn the_shell_under_an_awkward_folder_keeps_it() {
    for (what, folder) in AWKWARD {
        let root = format!(r"D:\{folder}\Windows");
        assert_eq!(
            pwsh::under(&root),
            Path::new(&root)
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe"),
            "{what}"
        );
        assert!(
            pwsh::under(&root).to_string_lossy().starts_with(&root),
            "{what}"
        );
    }
}

#[test]
fn the_scripts_shell_is_under_the_system_folder() {
    let want = Path::new(&system_root())
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    assert_eq!(pwsh::executable(), want.is_file().then_some(want));
}
