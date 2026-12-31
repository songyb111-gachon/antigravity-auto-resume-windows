//! `runtime\python.exe` is car-legacy on a Rust installation, and it starts no interpreter (seat gate2twin, the twin of
//! the check S6.2a took from v0.6.26's tests/test_remote_debug_off.py): the tag held that every python.exe the window
//! and the launchers start is given `-X disable-remote-debug` first (PEP 768). Those start sites now reach car-legacy,
//! from a window or a launcher of an earlier version still running; what car-legacy runs for them is a Rust program in
//! `app\bin`, never an interpreter, so there is nothing left to give the option to - and the option is never handed on
//! to the Rust program as an argument. An option-first line hands on exactly what its line without the option does.

use std::path::PathBuf;

use car_legacy::{ACCEPTED, CORE, HOST, Line, MCP_CODE, Plan, plan};

const URI: &str = "codex-auto-resume:dismiss?conversation=00000000-0000-0000-0000-000000000000";
const VALUE: &str = "123e4567-e89b-42d3-a456-426614174000";
const OPTION: [&str; 2] = ["-X", "disable-remote-debug"];

struct Scratch {
    root: PathBuf,
    home: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("car-legacy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        for folder in ["runtime", "app\\scripts", "app\\src", "app\\bin"] {
            std::fs::create_dir_all(home.join(folder)).unwrap();
        }
        Scratch { root, home }
    }

    fn args(&self, line: &Line) -> Vec<std::ffi::OsString> {
        line.argv
            .iter()
            .map(|word| match *word {
                "{uri}" => URI.into(),
                "{value}" => VALUE.into(),
                other => other.replace("{home}", &self.home.to_string_lossy()).into(),
            })
            .collect()
    }

    fn plan(&self, line: &Line) -> Plan {
        let exe = self.home.join("runtime").join(line.program.file_name());
        plan(line.program, &exe, &self.args(line)).expect("an accepted line is planned")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn with_option(line: &Line) -> bool {
    line.argv.windows(2).any(|pair| pair == OPTION)
}

#[test]
fn every_accepted_line_is_handed_to_a_rust_program_never_an_interpreter() {
    let scratch = Scratch::new("no-interpreter");
    let bin = scratch.home.join("app").join("bin");
    for line in ACCEPTED {
        let planned = scratch.plan(line);
        let name = planned
            .program
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            name == CORE || name == HOST,
            "{:?} is handed to {name}",
            line.argv
        );
        assert_eq!(
            planned.program.parent(),
            Some(bin.as_path()),
            "{:?}",
            line.argv
        );
        assert!(
            !name.to_ascii_lowercase().starts_with("python"),
            "{:?}",
            line.argv
        );
        for word in &planned.args {
            assert!(
                !OPTION.contains(&word.as_str())
                    && word != "-I"
                    && word != "-c"
                    && word != MCP_CODE,
                "{:?} hands on the interpreter's own word {word}",
                line.argv
            );
        }
    }
}

#[test]
fn an_option_first_line_hands_on_what_its_line_without_the_option_does() {
    let scratch = Scratch::new("option-pairs");
    let (mut paired, mut alone) = (0, 0);
    for line in ACCEPTED.iter().filter(|line| with_option(line)) {
        let planned = scratch.plan(line);
        let bare: Vec<&str> = {
            let at = line
                .argv
                .windows(2)
                .position(|pair| pair == OPTION)
                .unwrap();
            line.argv[..at]
                .iter()
                .chain(&line.argv[at + 2..])
                .copied()
                .collect()
        };
        // The option comes right after the interpreter (or its -I), before the script or -c: where Python reads it.
        assert!(
            line.argv[..2] == OPTION || (line.argv[0] == "-I" && line.argv[1..3] == OPTION),
            "{:?}",
            line.argv
        );
        if let Some(twin) = ACCEPTED
            .iter()
            .find(|other| other.program == line.program && other.argv == bare.as_slice())
        {
            assert_eq!(scratch.plan(twin), planned, "{:?}", line.argv);
            paired += 1;
        } else {
            // Published only with the option (the Desktop-shortcut box, v0.6.19-beta.3 on): what follows the script.
            let script = bare
                .iter()
                .position(|word| word.ends_with(".py"))
                .expect("a script");
            let after: Vec<String> = scratch.args(line)[script + 3..]
                .iter()
                .map(|word| word.to_string_lossy().into_owned())
                .collect();
            assert_eq!(planned.args, after, "{:?}", line.argv);
            alone += 1;
        }
    }
    // The bootstraps' four setup lines, watcher-running, the two downgrade-state lines, remove-entry, the MCP launcher's,
    // the two shortcuts and the two protocol handlers; the Desktop-shortcut box's two alone: the scan reaches the lines
    // it is about.
    assert_eq!((paired, alone), (13, 2));
}
