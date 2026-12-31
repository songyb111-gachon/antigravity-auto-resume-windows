//! A settings window or Dashboard of an earlier version, still open across the update to the Rust core, keeps its
//! bridges: car-legacy (`runtime\python.exe`) takes their exact lines - `[-X disable-remote-debug] -c <controlcli code>
//! <home>\app\src <command> [- | <json>]`, and the Dashboard's long-lived `... serve` - and hands each to
//! `codex-auto-resume.exe bridge` with the words from the command on (the maintainer's decision 8, 2026-12-10; GROUNDWORK
//! "Seat oldup", the gap of the windows that stay). It recognizes them and runs nothing of them: a line with other code,
//! another module, another function, another folder or another command is refused as any unknown line is.

use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use car_legacy::{
    BRIDGE, BRIDGE_CODE, BRIDGE_COMMANDS, BRIDGE_JSON_COMMANDS, BRIDGE_STDIN_COMMANDS, CORE,
    MCP_CODE, Plan, Program, Refusal, Shape, Target, plan,
};

const JSON: &str = "{\"thread_id\": \"123e4567-e89b-42d3-a456-426614174000\"}";
/// The core's argparse tables: its bridge's commands are the control parser's.
const PARSERS: &str = include_str!("../../car-bin/src/parsers_gen.rs");
#[path = "../../car-brand/tests/data/spelled.rs"]
mod spelled;

struct Scratch {
    root: PathBuf,
    home: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("car-legacy-bridge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        for folder in ["runtime", "app\\src", "app\\bin"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        Scratch { root, home }
    }

    fn exe(&self, program: Program) -> PathBuf {
        self.home.join("runtime").join(program.file_name())
    }

    fn source(&self) -> String {
        format!("{}\\app\\src", self.home.to_string_lossy())
    }

    fn fill(&self, words: &[&str]) -> Vec<String> {
        words
            .iter()
            .map(|word| match *word {
                "{json}" => JSON.to_string(),
                other => other.replace("{home}", &self.home.to_string_lossy()),
            })
            .collect()
    }

    fn plan(&self, program: Program, args: &[String]) -> Result<Plan, Refusal> {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        plan(program, &self.exe(program), &args)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(car_platform::spawn::CREATE_NO_WINDOW);
    command
}

/// The words of the core's control parser's `commands: &[...]` (prog "codex-auto-resume-control").
fn control_commands() -> Vec<String> {
    let parsers = spelled::spelled(
        PARSERS,
        include!("../../car-brand/src/product.in").entries(),
    );
    let parser = parsers
        .split("prog: \"codex-auto-resume-control\"")
        .nth(1)
        .expect("the core has the control parser");
    let listed = parser
        .split("commands: &[(")
        .nth(1)
        .expect("the control parser lists its commands")
        .split(")]")
        .next()
        .unwrap();
    listed
        .split("), (")
        .map(|pair| {
            pair.split('"')
                .nth(1)
                .expect("a quoted command")
                .to_string()
        })
        .collect()
}

#[test]
fn every_bridge_command_is_one_the_cores_bridge_takes() {
    let core = control_commands();
    assert!(core.len() >= 50, "{core:?}");
    for command in BRIDGE_COMMANDS
        .iter()
        .chain(BRIDGE_STDIN_COMMANDS)
        .chain(BRIDGE_JSON_COMMANDS)
    {
        assert!(
            core.iter().any(|each| each == command),
            "the core's bridge has no `{command}`"
        );
    }
    for command in BRIDGE_STDIN_COMMANDS.iter().chain(BRIDGE_JSON_COMMANDS) {
        assert!(
            BRIDGE_COMMANDS.contains(command),
            "`{command}` is taken with an argument but not without"
        );
    }
    // The bootstrap's compatibility import was never a window's (its one caller is the guarded line, never taken).
    assert!(!BRIDGE_COMMANDS.contains(&"compat-import"));
}

#[test]
fn every_bridge_line_goes_to_the_cores_bridge_with_the_words_from_the_command_on() {
    let scratch = Scratch::new("lines");
    let mut count = 0;
    for form in BRIDGE {
        for template in form.templates() {
            let args = scratch.fill(&template);
            let found = scratch
                .plan(Program::Console, &args)
                .unwrap_or_else(|refusal| panic!("{template:?} refused: {refusal:?}"));
            let command = args.iter().position(|word| word == BRIDGE_CODE).unwrap() + 2;
            let mut expected = vec!["bridge".to_string()];
            expected.extend(args[command..].iter().cloned());
            assert_eq!(found.args, expected, "{template:?}");
            assert_eq!(found.shape, Shape::Bridge);
            assert_eq!(found.target, Target::Core);
            assert_eq!(found.program, scratch.home.join("app\\bin").join(CORE));
            // Nothing of the interpreter's is handed on: no option, no code, no folder.
            for word in &found.args {
                assert!(
                    !["-X", "disable-remote-debug", "-c", "-I", BRIDGE_CODE]
                        .contains(&word.as_str())
                        && *word != scratch.source(),
                    "{template:?} hands on {word}"
                );
            }
            // The same line given to pythonw.exe: no window ever started that, so it is refused.
            assert_eq!(
                scratch.plan(Program::Windowless, &args),
                Err(Refusal::Unknown),
                "{template:?}"
            );
            count += 1;
        }
    }
    // 51 commands with no argument and 27 with `-`, each with and without the option; 11 with a JSON object.
    assert_eq!(count, 51 * 2 + 27 * 2 + 11);
}

#[test]
fn the_v0626_dashboards_own_lines_are_taken() {
    // src/gui/SettingsApp.cs Bridge.Call and src/gui/Dashboard.cs PersistentBridge at v0.6.26, as Windows splits their
    // command lines: the window's first reads, a Save, Pending's Cancel, the long-lived pipe.
    let scratch = Scratch::new("v0626");
    let source = scratch.source();
    for (words, handed) in [
        (vec!["status"], vec!["bridge", "status"]),
        (vec!["strings"], vec!["bridge", "strings"]),
        (vec!["update", "-"], vec!["bridge", "update", "-"]),
        (
            vec!["cancel-thread", "-"],
            vec!["bridge", "cancel-thread", "-"],
        ),
        (vec!["own-report"], vec!["bridge", "own-report"]),
        (vec!["serve"], vec!["bridge", "serve"]),
    ] {
        let mut args: Vec<String> = [
            "-X",
            "disable-remote-debug",
            "-c",
            BRIDGE_CODE,
            source.as_str(),
        ]
        .iter()
        .map(|word| word.to_string())
        .collect();
        args.extend(words.iter().map(|word| word.to_string()));
        let found = scratch
            .plan(Program::Console, &args)
            .expect("the v0.6.26 window's line");
        assert_eq!(found.args, handed, "{words:?}");
    }
}

#[test]
fn an_altered_bridge_line_is_refused() {
    let scratch = Scratch::new("altered");
    let home = scratch.home.to_string_lossy().into_owned();
    let source = scratch.source();
    let code = BRIDGE_CODE;
    let more = format!("{code};import os");
    let first = format!("import os;{code}");
    let module = code.replace("controlcli", "mcpserver");
    let other = code.replace("controlcli", "plugin_setup");
    let function = code.replace("import main;sys.exit(main(", "import serve;sys.exit(serve(");
    let spaced = code.replace(';', "; ");
    let elsewhere = format!("{home}-other\\app\\src");
    let scripts = format!("{home}\\app\\scripts");
    let words = |list: &[&str]| {
        list.iter()
            .map(|word| word.to_string())
            .collect::<Vec<String>>()
    };
    let x = ["-X", "disable-remote-debug"];
    let with_x = |list: &[&str]| words(&[&x[..], list].concat());
    let refused: Vec<Vec<String>> = vec![
        // Other code: more of it, code first, another module, another function, another spelling.
        words(&["-c", &more, &source, "status"]),
        words(&["-c", &first, &source, "status"]),
        words(&["-c", &module, &source, "status"]),
        words(&["-c", &other, &source, "status"]),
        words(&["-c", &function, &source, "serve"]),
        words(&["-c", &spaced, &source, "status"]),
        words(&["-c", "print(1)", &source, "status"]),
        words(&["-c", MCP_CODE, &source, "status"]),
        with_x(&["-c", &more, &source, "serve"]),
        // Another folder, or none.
        words(&["-c", code, &elsewhere, "status"]),
        words(&["-c", code, &scripts, "status"]),
        words(&["-c", code, "status"]),
        // Another command, a command no window sent, a command in other letters.
        words(&["-c", code, &source, "compat-import", "-"]),
        words(&["-c", code, &source, "setup"]),
        words(&["-c", code, &source, "Status"]),
        words(&["-c", code, &source]),
        // More words: options of the parser no window used, an argument a command does not take, two arguments.
        words(&["-c", code, &source, "--home", &home, "status"]),
        words(&["-c", code, &source, "status", "--home", &home]),
        words(&["-c", code, &source, "status", "-"]),
        words(&["-c", code, &source, "update", "-", "-"]),
        words(&["-c", code, &source, "update", JSON, "-"]),
        words(&[
            "-c",
            code,
            &source,
            "compat-import",
            "--file",
            "f",
            "--origin",
            "main",
        ]),
        // A JSON form no window wrote: with the option (v0.6.19-beta.3 on hands it on stdin), not an object, a command
        // whose argument came only on stdin.
        with_x(&["-c", code, &source, "update", JSON]),
        words(&["-c", code, &source, "update", "[1]"]),
        words(&["-c", code, &source, "update", "status"]),
        words(&["-c", code, &source, "logs", JSON]),
        // Other interpreter options around it.
        words(&["-I", "-c", code, &source, "status"]),
        words(&["-X", "dev", "-c", code, &source, "status"]),
        words(&["-B", "-c", code, &source, "status"]),
        words(&["-c", code, &source, "status", "-X", "disable-remote-debug"]),
        words(&["-m", "codex_auto_resume.controlcli", "status"]),
    ];
    for args in &refused {
        assert_eq!(
            scratch.plan(Program::Console, args),
            Err(Refusal::Unknown),
            "{args:?}"
        );
    }
}

/// The stand-in run for real in a scratch installation, a copy of itself as the core: the copy refuses what it is given
/// (it is not in a `runtime` folder) and names the words it got - `bridge <command> ...`, nothing of the interpreter's.
/// Nothing else is started: the only program there is that copy, and no Python is anywhere in it.
#[test]
fn the_stand_in_hands_a_bridge_line_to_the_core_and_ends_with_its_code() {
    let scratch = Scratch::new("run");
    let built = Path::new(env!("CARGO_BIN_EXE_python"));
    std::fs::copy(built, scratch.exe(Program::Console)).unwrap();
    std::fs::copy(built, scratch.home.join("app\\bin").join(CORE)).unwrap();
    let source = scratch.source();
    for (tail, handed) in [
        (vec!["status"], "bridge status"),
        (vec!["update", "-"], "bridge update -"),
        (vec!["serve"], "bridge serve"),
    ] {
        let done = quiet(&scratch.exe(Program::Console))
            .args(["-X", "disable-remote-debug", "-c", BRIDGE_CODE, &source])
            .args(&tail)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stderr);
        assert_eq!(done.status.code(), Some(car_legacy::REFUSED), "{said}");
        assert!(
            said.contains(&format!("`{handed}` is not one (NotInstalled)")),
            "{said}"
        );
    }
    // An altered line: refused by the stand-in itself, nothing started (the copy's own message would say NotInstalled).
    let refused = quiet(&scratch.exe(Program::Console))
        .args(["-c", &format!("{BRIDGE_CODE};import os"), &source, "status"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&refused.stderr);
    assert_eq!(refused.status.code(), Some(car_legacy::REFUSED));
    assert!(
        said.contains("(Unknown). Nothing was run.") && !said.contains("NotInstalled"),
        "{said}"
    );
    let entries: Vec<String> = std::fs::read_dir(scratch.home.join("app\\bin"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec![CORE.to_string()]);
}
