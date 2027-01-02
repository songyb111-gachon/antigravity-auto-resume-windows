//! What the built setup program asks before install.ps1 starts, and what it hands on (v0.6.28-beta.2, seat nostart;
//! car_bin::answers): the real setup program and the real core of this build in a scratch archive, with a stand-in
//! `codex.exe` (compiled by Windows' own C# compiler) under a scratch LOCALAPPDATA, a scratch profile and home, and a
//! stand-in install.ps1 that writes down the two variables it was started with. `claim-home` is the only command of the
//! core's that runs: it makes the scratch home's folder and marker and touches nothing else of this PC.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use car_bin::answers::{ANSWERED, CLAIMED_CORE, CLAIMED_HOME, CLAIMED_TOKEN, TOKEN_FILE};

const NO_WINDOW: u32 = 0x0800_0000;
const SETUP: &str = env!("CARGO_BIN_EXE_codex-auto-resume-setup");
const CORE: &str = env!("CARGO_BIN_EXE_codex-auto-resume");
const MARKER: &str = ".owned-by-codex-auto-resume";
const BLOCKED: &str =
    "  [x]  A security program on this PC may have stopped or removed codex-auto-resume.exe: ";

/// Codex, for this test: it keeps its command line and telemetry word, and ends with the code beside it.
const CODEX: &str = r#"using System;
using System.IO;

static class Codex
{
    static int Main(string[] arguments)
    {
        string here = AppDomain.CurrentDomain.BaseDirectory;
        File.AppendAllText(Path.Combine(here, "asked.txt"), string.Join(" ", arguments) + "|" +
                           Environment.GetEnvironmentVariable("OTEL_SDK_DISABLED") + "\n");
        return int.Parse(File.ReadAllText(Path.Combine(here, "code.txt")));
    }
}
"#;

/// install.ps1, for this test: what it was handed, or `-` where a variable was not set.
const INSTALLER: &str = r#"$said = foreach ($name in 'CODEX_AUTO_RESUME_SETUP_CLAIMED_HOME', 'CODEX_AUTO_RESUME_SETUP_CLAIMED_CORE', 'CODEX_AUTO_RESUME_SETUP_CLAIMED_TOKEN') {
    $value = [Environment]::GetEnvironmentVariable($name)
    if ($null -eq $value) { '-' } else { $value }
}
[IO.File]::WriteAllText((Join-Path (Split-Path -Parent $PSScriptRoot) 'mode.txt'), [string]$env:CODEX_AR_HANDOVER_UPDATE)
[IO.File]::WriteAllLines((Join-Path (Split-Path -Parent $PSScriptRoot) 'handed.txt'), [string[]]$said)
exit 0
"#;

struct Scratch(PathBuf);

impl Scratch {
    /// The archive, with `codex` the code `codex plugin --help` ends with, or no Codex at all.
    fn new(name: &str, codex: Option<i32>) -> Self {
        let scratch = Scratch(std::env::temp_dir().join(format!(
            "car-v0628-answers-{name}-\u{d55c}-{}",
            std::process::id()
        )));
        let _ = std::fs::remove_dir_all(&scratch.0);
        let bin = scratch.archive().join("payload").join("app").join("bin");
        for folder in [
            bin.as_path(),
            &scratch.archive().join("install"),
            &scratch.0.join("profile"),
            &scratch.0.join("temp"),
        ] {
            std::fs::create_dir_all(folder).expect("a scratch folder");
        }
        std::fs::copy(SETUP, scratch.setup()).expect("the setup program");
        std::fs::copy(CORE, scratch.core()).expect("the core");
        for name in ["CodexAutoResume.exe", "car_core.dll"] {
            std::fs::write(bin.join(name), b"MZ").expect("what the watcher runs from");
        }
        std::fs::write(
            scratch.archive().join("install").join("install.ps1"),
            INSTALLER,
        )
        .expect("the stand-in installer");
        if let Some(code) = codex {
            let folder = scratch.codex();
            std::fs::create_dir_all(&folder).expect("Codex's folder");
            std::fs::write(folder.join("code.txt"), code.to_string()).expect("its code");
            compile(&folder);
        }
        scratch
    }

    fn archive(&self) -> PathBuf {
        self.0.join("archive")
    }

    fn setup(&self) -> PathBuf {
        self.core().with_file_name("codex-auto-resume-setup.exe")
    }

    fn core(&self) -> PathBuf {
        self.archive()
            .join("payload")
            .join("app")
            .join("bin")
            .join("codex-auto-resume.exe")
    }

    fn home(&self) -> PathBuf {
        self.0.join("profile").join(".codex-auto-resume")
    }

    fn codex(&self) -> PathBuf {
        self.0
            .join("local")
            .join("OpenAI")
            .join("Codex")
            .join("bin")
            .join("abc123")
    }

    fn run(&self, words: &[&str], more: &[(&str, &str)]) -> Output {
        let mut command = Command::new(self.setup());
        command
            .args(words)
            .current_dir(self.archive())
            .env("USERPROFILE", self.0.join("profile"))
            .env("CODEX_AUTO_RESUME_PLUGIN_HOME", self.home())
            .env("CODEX_HOME", self.0.join("codex-home"))
            .env("LOCALAPPDATA", self.0.join("local"))
            .env("APPDATA", self.0.join("local"))
            .env("TEMP", self.0.join("temp"))
            .env("TMP", self.0.join("temp"))
            .env(
                car_config::names::ENV_CAR_NO_REAL_LAUNCH,
                self.0.join("refused.txt"),
            )
            .env_remove(CLAIMED_HOME)
            .env_remove(CLAIMED_CORE)
            .env_remove(CLAIMED_TOKEN)
            .stdin(Stdio::null())
            .creation_flags(NO_WINDOW);
        for guard in [
            car_config::names::ENV_CAR_NO_REAL_ENGINE,
            car_config::names::ENV_CAR_NO_REAL_POWER,
            car_config::names::ENV_CAR_NO_REAL_PROCESSES,
            car_config::names::ENV_CAR_NO_REAL_SECRETS,
            car_config::names::ENV_CAR_NO_REAL_NETWORK,
        ] {
            command.env(guard, "1");
        }
        for (name, value) in more {
            command.env(name, value);
        }
        command.output().expect("the setup program ran")
    }

    /// What install.ps1 was handed, or None where it never started.
    fn handed(&self) -> Option<Vec<String>> {
        std::fs::read_to_string(self.archive().join("handed.txt"))
            .ok()
            .map(|text| text.lines().map(str::to_owned).collect())
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.0.join("temp").join("CodexAutoResume-Setup.log"))
            .unwrap_or_default()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile(folder: &Path) {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let source = folder.join("codex.cs");
    std::fs::write(&source, CODEX).expect("the stand-in's source");
    let status =
        Command::new(Path::new(&windows).join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe"))
            .arg("/nologo")
            .arg(format!("/out:{}", folder.join("codex.exe").display()))
            .arg(&source)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .status()
            .expect("Windows' C# compiler ran");
    assert!(status.success(), "the stand-in Codex was built");
}

fn lines(output: &Output) -> Vec<String> {
    String::from_utf8(output.stdout.clone())
        .expect("UTF-8")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn same(said: &str, path: &Path) -> bool {
    let plain = |path: &Path| {
        std::fs::canonicalize(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
    };
    plain(Path::new(said)) == plain(path)
}

/// The new core starts once, from the setup program, and its answer is said in four lines: the last this run's token,
/// written beside the home's marker for install.ps1 to take (review finding 2).
#[test]
fn the_core_claims_the_home_and_the_answer_is_four_lines() {
    let scratch = Scratch::new("claimed", Some(0));
    let done = scratch.run(&["-Answers"], &[]);
    let said = lines(&done);
    assert_eq!((done.status.code(), said.len()), (Some(0), 4), "{said:?}");
    assert_eq!(said[0], ANSWERED);
    assert!(same(&said[1], &scratch.home()), "{said:?}");
    assert!(same(&said[2], &scratch.core()), "{said:?}");
    assert!(
        said[3].len() == 32
            && said[3]
                .bytes()
                .all(|each| each.is_ascii_hexdigit() && !each.is_ascii_uppercase()),
        "{said:?}"
    );
    let written = std::fs::read_to_string(scratch.home().join(TOKEN_FILE))
        .expect("the token beside the marker");
    assert_eq!(written, said[3]);
    assert!(
        scratch.home().join(MARKER).is_file(),
        "claimed by the core itself"
    );
    assert_eq!(scratch.handed(), None, "nothing is installed");
    let asked = std::fs::read_to_string(scratch.codex().join("asked.txt")).expect("Codex ran");
    assert_eq!(asked.lines().count(), 1, "{asked}");
    assert!(
        asked.starts_with("-c analytics.enabled=false ")
            && asked.trim_end().ends_with(" plugin --help|true"),
        "{asked}"
    );
    let again = lines(&scratch.run(&["-Answers"], &[]));
    assert_ne!(again[3], said[3], "a token of each run's own");
}

/// install.ps1 is handed the core's answer, and never what was in the environment before.
#[test]
fn the_installer_is_handed_the_cores_answer_and_no_other() {
    let scratch = Scratch::new("handed", Some(0));
    std::fs::create_dir_all(scratch.home().join("app")).unwrap();
    std::fs::write(scratch.home().join(MARKER), "ours").unwrap();
    let stale = [
        (CLAIMED_HOME, r"C:\elsewhere"),
        (CLAIMED_CORE, r"C:\other.exe"),
        (CLAIMED_TOKEN, "0123456789abcdef0123456789abcdef"),
    ];
    let done = scratch.run(&["-Handover", "update", "-Silent"], &stale);
    assert_eq!(done.status.code(), Some(0), "{}", scratch.log());
    let handed = scratch.handed().expect("the installer ran");
    assert!(same(&handed[0], &scratch.home()), "{handed:?}");
    assert!(same(&handed[1], &scratch.core()), "{handed:?}");
    let written = std::fs::read_to_string(scratch.home().join(TOKEN_FILE))
        .expect("the token beside the marker");
    assert_eq!(handed[2], written, "{handed:?}");

    let scratch = Scratch::new("gone", Some(0));
    let done = scratch.run(&["-Handover", "update", "-Silent"], &stale);
    assert_eq!(done.status.code(), Some(0), "{}", scratch.log());
    assert_eq!(
        scratch.handed(),
        Some(vec!["-".into(), "-".into(), "-".into()])
    );
    assert!(!scratch.home().exists());

    let scratch = Scratch::new("stale", None);
    let done = scratch.run(&["-Handover", "update", "-Silent"], &stale);
    assert_eq!(done.status.code(), Some(0), "{}", scratch.log());
    assert_eq!(
        scratch.handed(),
        Some(vec!["-".into(), "-".into(), "-".into()])
    );
}

/// Without a Codex, or with one that takes no plugins, nothing is claimed: install.ps1 refuses before it asks for that,
/// and leaves no folder of ours behind.
#[test]
fn nothing_is_claimed_without_a_codex_that_takes_plugins() {
    for (name, codex) in [("none", None), ("old", Some(2))] {
        let scratch = Scratch::new(name, codex);
        let done = scratch.run(&["-Answers"], &[]);
        assert_eq!(
            (done.status.code(), lines(&done)),
            (Some(0), vec![]),
            "{name}"
        );
        assert!(!scratch.home().exists(), "{name}");
    }
}

/// A folder no installation of ours claimed is install.ps1's to refuse, in its own words.
#[test]
fn a_home_that_is_not_ours_is_left_to_the_installer() {
    let scratch = Scratch::new("foreign", Some(0));
    std::fs::create_dir_all(scratch.home().join("config")).expect("somebody's folder");
    let done = scratch.run(&["-Answers"], &[]);
    assert_eq!((done.status.code(), lines(&done)), (Some(0), vec![]));
    assert!(!scratch.home().join(MARKER).exists());
}

/// The canary: a new core Windows will not start ends the run before install.ps1 starts, with nothing changed and
/// install.ps1's own sentence - in the log of a handover, on standard output for the one-file Setup.
#[test]
fn a_core_that_does_not_start_ends_the_run_before_the_installer() {
    let scratch = Scratch::new("blocked", Some(0));
    std::fs::write(scratch.core(), b"not a program").expect("a core that cannot start");
    let done = scratch.run(&["-Handover", "update", "-Silent"], &[]);
    assert_eq!(done.status.code(), Some(1));
    assert_eq!(scratch.handed(), None, "install.ps1 never started");
    let log = scratch.log();
    assert!(log.starts_with(BLOCKED), "{log}");
    assert!(
        log.contains("       Nothing was installed or changed."),
        "{log}"
    );
    assert!(!scratch.home().exists(), "nothing was claimed");

    std::fs::create_dir_all(scratch.home().join("app")).expect("an installed version");
    let done = scratch.run(&["-Answers"], &[]);
    let said = lines(&done);
    assert_eq!((done.status.code(), said.len()), (Some(1), 4), "{said:?}");
    assert!(said[0].starts_with(BLOCKED), "{said:?}");
    assert_eq!(
        said[1],
        "       Nothing was changed: the version installed here is as it was and goes on."
    );
}

/// An archive without the watcher's host or its library is refused before the home is claimed, and the file is named:
/// the core would have answered, and the installation never watched.
#[test]
fn an_archive_that_cannot_watch_is_refused_before_the_claim() {
    for name in ["CodexAutoResume.exe", "car_core.dll"] {
        let scratch = Scratch::new("unwatched", Some(0));
        std::fs::remove_file(scratch.core().with_file_name(name)).expect("the file");
        let done = scratch.run(&["-Handover", "update", "-Silent"], &[]);
        assert_eq!(done.status.code(), Some(1), "{name}");
        assert_eq!(scratch.handed(), None, "install.ps1 never started");
        assert!(!scratch.home().exists(), "nothing was claimed");
        let why = format!(
            "  [x]  A security program on this PC may have stopped or removed {name}: this installer came with it, and it is missing or not a whole file."
        );
        assert!(scratch.log().starts_with(&why), "{}", scratch.log());

        std::fs::create_dir_all(scratch.home().join("app")).expect("an installed version");
        let said = lines(&scratch.run(&["-Answers"], &[]));
        assert_eq!(said[0], why);
        assert!(said[1].contains("is as it was and goes on."), "{said:?}");
    }
}

/// One that starts and says nothing is no answer about the folder: the run ends there as well.
#[test]
fn a_core_that_says_nothing_is_no_answer() {
    let scratch = Scratch::new("silent", Some(3));
    let silent = scratch.codex().join("codex.exe");
    std::fs::copy(&silent, scratch.core()).expect("a program that says nothing");
    std::fs::write(scratch.core().with_file_name("code.txt"), "7").expect("its code");
    std::fs::write(scratch.codex().join("code.txt"), "0").expect("Codex's");
    let done = scratch.run(&["-Answers"], &[]);
    assert_eq!(done.status.code(), Some(1));
    assert_eq!(
        lines(&done)[0],
        format!("{BLOCKED}it ended without an answer (exit code 7).")
    );
}

#[test]
fn a_published_pick_cannot_claim_a_home_removed_during_download() {
    for codex in [Some(0), None] {
        let scratch = Scratch::new("removed-pick", codex);
        let done = scratch.run(
            &["-Handover", "another", "-Edition", "standard", "-Silent"],
            &[],
        );
        assert_eq!(done.status.code(), Some(0), "{}", scratch.log());
        assert!(
            !scratch.home().exists(),
            "the replacement preflight recreated the home"
        );
        assert_eq!(
            scratch.handed(),
            Some(vec!["-".into(), "-".into(), "-".into()])
        );
        let mode = std::fs::read_to_string(scratch.archive().join("mode.txt")).unwrap();
        assert_eq!(mode, "another");
    }
}
