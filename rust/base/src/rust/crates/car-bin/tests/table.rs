//! car-bin's own table (S5.2): the parsers take what argparse takes, the dispatcher's words, the role registry seam and
//! the launcher's arguments. The behaviour against the reference is `tests/rustdiff/diffs_cli.py`'s.

use car_bin::argparse::{Exit, Got, parse_args};
use car_bin::parsers_gen::{CLI, MCP, PARSERS, SETUP};

fn words(text: &[&str]) -> Vec<String> {
    text.iter().map(|each| (*each).to_owned()).collect()
}

#[test]
fn the_command_line_takes_abbreviations_explicit_values_and_negative_numbers() {
    let parsed = parse_args(
        PARSERS,
        CLI,
        &words(&["--hom=H", "--qu", "logs", "-n", "-5"]),
    )
    .expect("parsed");
    assert_eq!(parsed.get("home"), &Got::Text("H".into()));
    assert!(parsed.get("quiet").on());
    assert_eq!(parsed.get("lines").int(), Some(-5));
    let parsed = parse_args(PARSERS, CLI, &words(&["logs", "-n7"])).expect("parsed");
    assert_eq!(parsed.get("lines").int(), Some(7));
    let parsed = parse_args(PARSERS, CLI, &words(&["enable", "--", "-x"])).expect("parsed");
    assert_eq!(parsed.get("thread_id"), &Got::Text("-x".into()));
}

#[test]
fn errors_are_argparse_s_with_the_subparser_s_usage() {
    let Err(Exit::Error(text)) = parse_args(PARSERS, CLI, &words(&["--co", "x", "status"])) else {
        panic!("an ambiguous option is refused");
    };
    assert!(text.ends_with(
        "auto_resume: error: ambiguous option: --co could match --codex-exe, --codex-home\n"
    ));
    let Err(Exit::Error(text)) =
        parse_args(PARSERS, SETUP, &words(&["downgrade-state", "--to", "9"]))
    else {
        panic!("a choice is held");
    };
    assert!(text.starts_with("usage: plugin_setup downgrade-state"));
    assert!(text.ends_with("argument --to: invalid choice: '9' (choose from '3', '4')\n"));
    assert_eq!(
        parse_args(PARSERS, MCP, &words(&["-h"]))
            .err()
            .map(|exit| exit.code()),
        Some(0)
    );
}

#[test]
fn the_standard_edition_s_roles_are_the_bridge_the_mcp_server_and_the_installers_four_words() {
    let words: Vec<&str> = car_bin::roles::STANDARD
        .iter()
        .map(|role| role.word)
        .collect();
    assert_eq!(
        words,
        [
            "bridge",
            "mcp",
            "engine-trusted",
            "setup-answers",
            "prepare-change",
            "enter-edition"
        ]
    );
    let setup = car_bin::roles::setup_commands();
    for each in [
        "setup",
        "watcher-running",
        "downgrade-state",
        "remove-entry",
        "desktop-shortcut",
        "claim-home",
    ] {
        assert!(setup.contains(&each), "{each}");
    }
    assert!(!setup.contains(&"run") && !setup.contains(&"activate"));
}

#[test]
fn the_launcher_starts_the_installation_s_core_with_its_home() {
    let env = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\ExampleUser".to_owned());
    let home = car_bin::launcher::install_home(&env);
    assert_eq!(home, r"C:\Users\ExampleUser\.codex-auto-resume");
    let argv = car_bin::launcher::arguments(&home);
    assert!(argv[0].ends_with(r"app\bin\codex-auto-resume.exe"));
    assert_eq!(&argv[1..], ["mcp", "--home", home.as_str()]);
}

#[test]
fn without_userprofile_the_launcher_asks_windows_for_the_profile_folder() {
    // gui/McpLauncher.cs (v0.6.26): USERPROFILE unset or empty -> Environment.GetFolderPath(UserProfile), never the
    // relative `.codex-auto-resume` (AUDIT-v0628 :203).
    let expected = std::env::home_dir()
        .expect("an account has a profile folder")
        .join(".codex-auto-resume");
    for env in [
        &(|_: &str| None) as &dyn Fn(&str) -> Option<String>,
        &|name: &str| (name == "USERPROFILE").then(String::new),
        &|name: &str| (name == "CODEX_AUTO_RESUME_PLUGIN_HOME").then(String::new),
    ] {
        let home = car_bin::launcher::install_home(env);
        assert_eq!(home, expected.to_string_lossy());
        assert!(std::path::Path::new(&home).is_absolute(), "{home}");
    }
}

/// REVIEW-std N3: a start Windows refuses is printed as gui/McpLauncher.cs printed `error.Message` - for 193 and 216
/// Process.Start's own sentence, for another code Windows' message without its full stop, for a code Windows has no
/// message for "Unknown error (0x...)"; never Rust's Debug, the code or an `os error N` tail.
#[test]
fn a_refused_start_is_printed_as_the_exceptions_message() {
    use car_bin::launcher::{INVALID_APPLICATION, start_failure};
    use car_platform::spawn::SpawnError;
    let os = |code: i32| SpawnError::Os(std::io::Error::from_raw_os_error(code));
    assert_eq!(start_failure(&os(193)), INVALID_APPLICATION);
    assert_eq!(start_failure(&os(216)), INVALID_APPLICATION);
    for code in [2, 5, 32, 1455] {
        let said = start_failure(&os(code));
        let windows = std::io::Error::from_raw_os_error(code).to_string();
        assert!(!said.is_empty(), "{code}");
        assert!(
            windows.starts_with(&said),
            "{code}: {said:?} is not {windows:?}"
        );
        assert!(
            !said.contains("os error") && !said.contains("Os {"),
            "{said}"
        );
        assert!(!said.ends_with('.') && !said.ends_with(' '), "{said:?}");
    }
    assert_eq!(
        start_failure(&os(0x2000_0001)),
        "Unknown error (0x20000001)"
    );
    let refused = SpawnError::Os(std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "no program",
    ));
    assert_eq!(start_failure(&refused), "no program");
}

#[test]
fn the_registrations_carry_the_home() {
    let home = r"C:\Users\ExampleUser\.codex-auto-resume";
    let run = car_bin::cli::watcher_command(home);
    assert!(run.contains("\"--home\"") && run.ends_with("\"run\""));
    let protocol = car_bin::cli::protocol_command(home);
    assert!(
        protocol.contains("codex-auto-resume.exe\" \"--home\"")
            && protocol.ends_with("\"activate\" \"%1\"")
    );
}

#[test]
fn a_notice_s_uris_are_read_as_notice_uris_reads_them() {
    use car_bin::uris::{Activation, parse};
    let key = "8".repeat(64);
    assert_eq!(
        parse(&format!("codex-auto-resume:cancel?i={key}&c=1")),
        Activation::Cancel {
            id: key.clone(),
            open_codex: true
        }
    );
    assert_eq!(
        parse("codex-auto-resume:open?page=%20Pending%20"),
        Activation::Open("pending".into())
    );
    assert_eq!(parse("https://example.invalid/"), Activation::Malformed);
}

/// portfixc (AUDIT-v0628 417): `plugin_setup.runtime_home()` is `os.environ.get("USERPROFILE") or str(Path.home())`, and
/// `Path.home()` raises RuntimeError("Could not determine home directory.") where neither USERPROFILE nor HOMEPATH is
/// there: every command that needs the home ends with that traceback and code 1, before it has written anything. The
/// working folder is never the profile.
#[test]
fn unusable_appdata_override_is_refused() {
    use car_bin::setup::{ENV_RUNTIME_HOME, runtime_home_text};
    for folder in [
        r"C:\ExampleUser\AppData\Local\copy",
        r"D:\Roaming\copy",
        r"D:\Local\copy",
    ] {
        let env = |key: &str| {
            Some(
                match key {
                    ENV_RUNTIME_HOME => folder,
                    "USERPROFILE" => r"C:\ExampleUser",
                    "APPDATA" => r"D:\Roaming",
                    "LOCALAPPDATA" => r"D:\Local",
                    _ => return None,
                }
                .to_owned(),
            )
        };
        assert!(runtime_home_text(&env).is_err(), "{folder}");
    }
}

#[test]
fn a_runtime_home_with_no_profile_is_the_reference_s_runtime_error() {
    use car_bin::setup::{NO_HOME, runtime_home_text};
    let with = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(each, _)| each.eq_ignore_ascii_case(name))
                .map(|(_, value)| (*value).to_owned())
        }
    };
    let refused = |pairs: &'static [(&'static str, &'static str)]| {
        runtime_home_text(&with(pairs)).unwrap_err().0
    };
    // Neither variable, either one empty, or a profile that is only a drive: Path.home() has no answer.
    assert_eq!(refused(&[]), NO_HOME);
    assert_eq!(
        refused(&[("HOMEDRIVE", "C:"), ("USERNAME", "ExampleUser")]),
        NO_HOME
    );
    assert_eq!(refused(&[("HOMEDRIVE", "C:")]), NO_HOME);
    // An override that holds a `~` nobody can expand is the same RuntimeError (Path(override).expanduser()).
    assert_eq!(
        refused(&[
            ("CODEX_AUTO_RESUME_PLUGIN_HOME", "~nobody"),
            ("USERPROFILE", r"C:\Users\ExampleUser"),
        ]),
        NO_HOME
    );
    assert_eq!(refused(&[("CODEX_AUTO_RESUME_PLUGIN_HOME", "~")]), NO_HOME);
    // What it still answers: USERPROFILE as it is; HOMEDRIVE + HOMEPATH where USERPROFILE is unset or empty (ntpath's
    // `~`); an empty USERPROFILE with nothing else is `Path.home()` of "" (the working folder, as the reference has it
    // for a variable that is set and empty); an override.
    let ok =
        |pairs: &'static [(&'static str, &'static str)]| runtime_home_text(&with(pairs)).unwrap();
    assert_eq!(
        ok(&[("USERPROFILE", r"C:\Users\ExampleUser")]),
        r"C:\Users\ExampleUser\.codex-auto-resume"
    );
    assert_eq!(
        ok(&[("HOMEDRIVE", "C:"), ("HOMEPATH", r"\Users\ExampleUser")]),
        r"C:\Users\ExampleUser\.codex-auto-resume"
    );
    assert_eq!(
        ok(&[
            ("USERPROFILE", ""),
            ("HOMEDRIVE", "C:"),
            ("HOMEPATH", r"\Users\ExampleUser"),
        ]),
        r".\.codex-auto-resume",
        "an empty USERPROFILE is ntpath's `~` too: Path.home() is '.'"
    );
    assert_eq!(
        ok(&[("CODEX_AUTO_RESUME_PLUGIN_HOME", r"D:\Scratch\home")]),
        r"D:\Scratch\home"
    );
}

/// O2 (maintainer 2026-11-28): `watcher-running` answers 1 where it can prove nothing runs, 2 only where it cannot tell.
#[test]
fn watcher_running_tells_not_running_from_cannot_tell() {
    use car_bin::setup::{EXIT_ERROR, EXIT_OK, EXIT_UNCONFIRMED, watcher_running_code};
    assert_eq!(watcher_running_code(Some(true)), EXIT_OK);
    assert_eq!(watcher_running_code(Some(false)), EXIT_ERROR);
    assert_eq!(watcher_running_code(Some(false)), 1);
    assert_eq!(watcher_running_code(None), EXIT_UNCONFIRMED);
    assert_eq!(watcher_running_code(None), 2);
}
