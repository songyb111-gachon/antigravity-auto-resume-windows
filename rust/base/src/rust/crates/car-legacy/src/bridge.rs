//! A settings window or Dashboard of an earlier version, still open across the update: its bridges' lines (the
//! maintainer's decision 8, 2026-12-10), known by their exact words and handed to the core's `bridge`. Nothing of a line
//! is run or looked into.

use std::path::Path;

use crate::{Program, matches};

/// The code every published window's bridges run (src/gui/SettingsApp.cs `Bridge.Call`, src/gui/Dashboard.cs
/// `PersistentBridge`, v0.5.2 to v0.6.26), as they join it. A line is a bridge line only with this code byte for byte.
pub const BRIDGE_CODE: &str = concat!(
    "import sys;sys.path.insert(0,sys.argv[1]);from ",
    product_text!(package),
    ".controlcli import main;sys.exit(main(sys.argv[2:]))"
);
/// The folder the windows hand that code (`appSrc`).
const SOURCE: &str = "{home}\\app\\src";

/// Every command a published window's bridge put after the source folder: each tag's controlcli parser's commands
/// (`serve` the Dashboard's long-lived one), less `compat-import`, which no window ever sent.
pub const BRIDGE_COMMANDS: &[&str] = &[
    "cancel",
    "cancel-all",
    "cancel-thread",
    "check-setting",
    "clear-history",
    "compat-refresh",
    "compatibility",
    "conversation-message",
    "dashboard",
    "defaults",
    "demo",
    "describe",
    "detection-check",
    "diagnostics",
    "enabled",
    "failure-seen",
    "history",
    "home-dismiss",
    "home-suggestion",
    "host-app",
    "interruption-recovery",
    "logs",
    "once-words",
    "own-report",
    "pending",
    "pending-all",
    "plugin-copy",
    "postpone",
    "power-action",
    "power-arm",
    "power-disarm",
    "preview-continuation",
    "project-rule",
    "release-hold",
    "rescan",
    "reset-budget",
    "retry-now",
    "serve",
    "settings",
    "start-watcher",
    "startup",
    "state-access",
    "statistics",
    "status",
    "stop-watcher",
    "strings",
    "thread-enabled",
    "thread-tier",
    "timeline",
    "unpostpone",
    "update",
];

/// The commands that take a JSON argument, which a window from v0.6.3 hands on stdin: `<command> -`.
pub const BRIDGE_STDIN_COMMANDS: &[&str] = &[
    "cancel",
    "cancel-thread",
    "check-setting",
    "compat-refresh",
    "compatibility",
    "conversation-message",
    "diagnostics",
    "enabled",
    "home-dismiss",
    "interruption-recovery",
    "logs",
    "once-words",
    "postpone",
    "power-arm",
    "power-disarm",
    "preview-continuation",
    "project-rule",
    "release-hold",
    "reset-budget",
    "retry-now",
    "startup",
    "statistics",
    "thread-enabled",
    "thread-tier",
    "timeline",
    "unpostpone",
    "update",
];

/// The commands whose JSON argument a window of v0.5.2-v0.6.2 put on the command line itself: `<command> {...}`.
pub const BRIDGE_JSON_COMMANDS: &[&str] = &[
    "cancel",
    "cancel-thread",
    "diagnostics",
    "enabled",
    "reset-budget",
    "retry-now",
    "startup",
    "statistics",
    "thread-enabled",
    "timeline",
    "update",
];

/// What follows a bridge line's command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Nothing.
    Nothing,
    /// `-`: the JSON argument is on stdin.
    Stdin,
    /// One JSON object (`{...}`), as one argument.
    Json,
}

/// One form of a window's bridge line: `[-X disable-remote-debug] -c <BRIDGE_CODE> <home>\app\src <command> [after]`.
#[derive(Debug, Clone, Copy)]
pub struct BridgeForm {
    /// `-X disable-remote-debug` first (v0.6.19-beta.3 on).
    pub option: bool,
    pub after: After,
    pub commands: &'static [&'static str],
}

/// Every form a published window's bridges start `runtime\python.exe` with (python.exe only: the windows start no
/// pythonw.exe for them). Handed to `codex-auto-resume.exe bridge` with the words from the command on: the core's
/// bridge is controlcli's main, so the window gets the answers and codes it always read.
pub const BRIDGE: &[BridgeForm] = &[
    BridgeForm {
        option: false,
        after: After::Nothing,
        commands: BRIDGE_COMMANDS,
    },
    BridgeForm {
        option: false,
        after: After::Json,
        commands: BRIDGE_JSON_COMMANDS,
    },
    BridgeForm {
        option: false,
        after: After::Stdin,
        commands: BRIDGE_STDIN_COMMANDS,
    },
    BridgeForm {
        option: true,
        after: After::Nothing,
        commands: BRIDGE_COMMANDS,
    },
    BridgeForm {
        option: true,
        after: After::Stdin,
        commands: BRIDGE_STDIN_COMMANDS,
    },
];

impl BridgeForm {
    /// Its lines as templates, one per command (`{json}` for a JSON object), in the form `ACCEPTED`'s lines take.
    pub fn templates(&self) -> Vec<Vec<&'static str>> {
        self.commands
            .iter()
            .map(|command| {
                let mut words: Vec<&'static str> = Vec::new();
                if self.option {
                    words.extend(["-X", "disable-remote-debug"]);
                }
                words.extend(["-c", BRIDGE_CODE, SOURCE, command]);
                match self.after {
                    After::Nothing => {}
                    After::Stdin => words.push("-"),
                    After::Json => words.push("{json}"),
                }
                words
            })
            .collect()
    }
}

/// Whether `argument` is one JSON object as a window put it on the command line: `{` to `}`, within a command line's
/// length. Reject malformed objects before starting the core.
pub fn json_word(argument: &str) -> bool {
    argument.len() <= 32_768
        && argument.starts_with('{')
        && argument.ends_with('}')
        && car_platform::cmdline::json_object_argument(argument)
}

/// Where the command is in `args` when `args` is a window's bridge line at `home`, or None.
pub fn bridge_for(program: Program, home: &Path, args: &[String]) -> Option<usize> {
    if program != Program::Console {
        return None;
    }
    BRIDGE.iter().find_map(|form| {
        let start = if form.option { 2 } else { 0 };
        let after = usize::from(form.after != After::Nothing);
        if args.len() != start + 4 + after
            || (form.option && args[..2] != ["-X", "disable-remote-debug"])
            || args[start] != "-c"
            || args[start + 1] != BRIDGE_CODE
            || !matches(SOURCE, &args[start + 2], home)
            || !form.commands.contains(&args[start + 3].as_str())
        {
            return None;
        }
        let fits = match form.after {
            After::Nothing => true,
            After::Stdin => args[start + 4] == "-",
            After::Json => json_word(&args[start + 4]),
        };
        fits.then_some(start + 3)
    })
}

#[test]
fn braces_alone_are_not_a_bridge_payload() {
    for malformed in ["{not JSON}", "{}{}", r#"{"enabled":}"#, r#"{"a": 1,}"#] {
        assert!(!json_word(malformed), "{malformed}");
    }
    assert!(json_word(r#"{"enabled":false,"list":[1,2]}"#));
}
