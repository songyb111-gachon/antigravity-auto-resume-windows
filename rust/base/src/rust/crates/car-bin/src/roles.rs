//! `codex-auto-resume.exe`'s first word: which program of the reference it stands in for.
//!
//! | first word | the reference | here |
//! |---|---|---|
//! | a role of the edition's own (the advanced build's, P7) | its entry point | [`Role`] in the table the edition's `main` hands [`dispatch`] |
//! | `bridge` | `controlcli.main(argv)` (the window's bridges, PLAN 6.9) | [`bridge`] |
//! | `mcp` | `mcpserver.main(argv)` (the MCP launcher, D18) | [`mcp`] |
//! | `engine-trusted`, `setup-answers` | none: an installer's questions | [`engine_trusted`], [`setup_answers`] |
//! | `prepare-change` | none: settle the outgoing installation | [`crate::edition::prepare`] |
//! | `enter-edition` | none: an installer's first step of an edition change | [`crate::edition::enter`] |
//! | a `plugin_setup.py` command | `plugin_setup.main(argv)` | [`crate::setup`] |
//! | anything else | `cli.main(argv)` (`auto_resume.py`) | [`crate::cli`] |
//!
//! The role registry is the seam the other edition fills (P7-DESIGN): that edition's binary passes its own roles,
//! and they are looked at first; the standard build passes none, so no advanced role's name is in its binary.

use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use car_control::host::Host;
use car_machine::json::Value;
use car_watcher::parts::AppParts;

use crate::argparse::{self, Exit};
use crate::cli::{Io, Machine};
use crate::parsers_gen::{BRIDGE, CLI, MCP, PARSERS, SETUP};

/// What a role is handed: the machine, the words after its own, the streams.
pub type RoleFn = fn(&Machine, &[String], &mut Io, &mut dyn Read) -> i32;

/// One entry of the role registry: the first word, and what runs it.
#[derive(Clone, Copy)]
pub struct Role {
    pub word: &'static str,
    pub run: RoleFn,
}

/// The standard edition's own roles.
pub const STANDARD: &[Role] = &[
    Role {
        word: "bridge",
        run: bridge,
    },
    Role {
        word: "mcp",
        run: mcp,
    },
    Role {
        word: "engine-trusted",
        run: engine_trusted,
    },
    Role {
        word: "setup-answers",
        run: setup_answers,
    },
    Role {
        word: "prepare-change",
        run: crate::edition::prepare,
    },
    Role {
        word: "enter-edition",
        run: crate::edition::enter,
    },
];

/// What [`setup_answers`] says instead of the claim's lines where there is nothing to claim for.
pub const NO_CODEX: &str = car_config::product_text!(setup_no_app, "no-codex");

#[test]
fn setup_product_no_app() {
    if matches!(
        car_config::product_text!(report_version, ""),
        "sample_version"
    ) {
        assert_eq!(NO_CODEX, "no-example");
    } else if car_config::names::IS_CODEX {
        assert_eq!(NO_CODEX, "no-codex");
    }
}

/// `setup-answers` (v0.6.28-beta.2): what the setup program asks this core before install.ps1 starts, in the one start
/// that also shows this PC runs it ([`crate::answers`]). Codex is looked for first, as install.ps1 does, and `claim-home`
/// follows only where there is one that takes plugins: the claim makes the home's folder, which a PC without Codex must
/// not be left with. Here, and not in the setup program, because everything it needs is in this program already.
pub fn setup_answers(machine: &Machine, argv: &[String], io: &mut Io, stdin: &mut dyn Read) -> i32 {
    if !argv.is_empty() {
        io.warn(concat!(
            "usage: ",
            car_config::product_text!(slug),
            " setup-answers"
        ));
        return 2;
    }
    if !machine.outside.setup_finds_app() {
        io.say(NO_CODEX);
        return crate::setup::EXIT_OK;
    }
    dispatch(machine, &[], &["claim-home".to_owned()], io, stdin)
}

/// `engine-trusted <path>` (S8.2's install.ps1, the Store engine's signature): 0 only where `codex.pairing`'s
/// `official_engine(path)` trusts it by its signature - `(True, "openai_signature")`, or (v0.6.27 beta.2, seat nufix,
/// REVIEW-nu NUR-7) `(True, "package_signer")`, the watcher's NU8 trust through the same function - 1 otherwise, 2 for a
/// command line without one path.
pub fn engine_trusted(
    machine: &Machine,
    argv: &[String],
    io: &mut Io,
    _stdin: &mut dyn Read,
) -> i32 {
    let [path] = argv else {
        io.warn(concat!(
            "usage: ",
            car_config::product_text!(slug),
            " engine-trusted PATH"
        ));
        return 2;
    };
    trusted_answer(machine.outside.official_engine(Path::new(path)))
}

/// The answers `official_engine` gives by a file's signature: the exact OpenAI name (#58) and, since v0.6.27 beta.2,
/// the signer of the installed Codex app's own Store package (NU8; car-codex `pairing::PACKAGE_SIGNER`).
pub const SIGNATURE_TRUSTS: [&str; 2] = ["openai_signature", "package_signer"];

/// `engine-trusted`'s exit code for `official_engine`'s answer: 0 for an engine trusted by its signature, 1 for
/// anything else - the official folder's answer included (the Store engine install.ps1 asks of is never there).
pub fn trusted_answer(answer: Option<(bool, String)>) -> i32 {
    match answer {
        Some((true, reason)) if SIGNATURE_TRUSTS.contains(&reason.as_str()) => 0,
        _ => 1,
    }
}

/// The commands `plugin_setup.py` has (its parser's choices): a first word that is one of these is `plugin_setup`'s.
pub fn setup_commands() -> Vec<&'static str> {
    PARSERS[SETUP]
        .actions
        .iter()
        .flat_map(|action| action.commands.iter().map(|(word, _)| *word))
        .collect()
}

/// An ended parse, written as argparse writes it: the help on stdout, or the usage and the error on stderr.
pub fn shown(exit: Exit, io: &mut Io) -> i32 {
    let code = exit.code();
    match exit {
        Exit::Help(text) => {
            let _ = io.out.write_all(text.replace('\n', "\r\n").as_bytes());
            let _ = io.out.flush();
        }
        Exit::Error(text) => {
            let _ = io.err.write_all(text.replace('\n', "\r\n").as_bytes());
            let _ = io.err.flush();
        }
    }
    code
}

/// `codex-auto-resume.exe <argv>`: the edition's roles first, then the standard ones, then plugin_setup's commands,
/// then the command line.
pub fn dispatch(
    machine: &Machine,
    extra: &[Role],
    argv: &[String],
    io: &mut Io,
    stdin: &mut dyn Read,
) -> i32 {
    if let Some(first) = argv.first() {
        if let Some(role) = extra.iter().chain(STANDARD).find(|role| role.word == first) {
            return (role.run)(machine, &argv[1..], io, stdin);
        }
        if setup_commands().contains(&first.as_str()) {
            return match argparse::parse_args(PARSERS, SETUP, argv) {
                Ok(args) => crate::setup::run(machine, &args, io),
                Err(exit) => shown(exit, io),
            };
        }
    }
    match argparse::parse_args(PARSERS, CLI, argv) {
        Ok(args) => crate::cli::run(machine, &args, io),
        Err(exit) => shown(exit, io),
    }
}

/// `config.installed_home()` of this program: the folder above `app`, or None for a program run from elsewhere.
fn installed_home(machine: &Machine) -> Option<String> {
    car_config::paths::installed_home(&machine.project_root)
}

/// The argparse lines of the bridge and the MCP server end with `\n`, not `\r\n`: their streams say UTF-8 and LF
/// (`controlcli.use_utf8`), and argparse's own messages go through the same streams.
fn shown_lf(exit: Exit, io: &mut Io) -> i32 {
    let code = exit.code();
    match exit {
        Exit::Help(text) => {
            let _ = io.out.write_all(text.as_bytes());
        }
        Exit::Error(text) => {
            let _ = io.err.write_all(text.replace('\n', "\r\n").as_bytes());
        }
    }
    code
}

/// `controlcli.main(argv)`: `serve`, or one command per process.
pub fn bridge(machine: &Machine, argv: &[String], io: &mut Io, stdin: &mut dyn Read) -> i32 {
    let args = match argparse::parse_args(PARSERS, BRIDGE, argv) {
        Ok(args) => args,
        Err(exit) => return shown_lf(exit, io),
    };
    let home = args
        .get("home")
        .text()
        .filter(|each| !each.is_empty())
        .map(str::to_owned)
        .or_else(|| installed_home(machine));
    let paths = match machine.paths(home.as_deref()) {
        Ok(paths) => paths,
        Err(message) => {
            let _ = io.err.write_all(format!("{message}\r\n").as_bytes());
            return 1;
        }
    };
    let command = args.get("command").text().unwrap_or_default().to_owned();
    if command == "serve" {
        // `sweep_soon(control)` (v0.6.24): the long-lived bridge sweeps what an update set aside - an update over a
        // stopped watcher starts none, so the Dashboard's bridge is the only one to take the renamed window (seat
        // guardfix; car-watcher setaside's own sweep, every gate it has). The one-shot form starts none.
        let _ = car_watcher::setaside::sweep_soon(
            paths.clone(),
            car_watcher::setaside::ThisMachine,
            |seconds| std::thread::sleep(std::time::Duration::from_secs_f64(seconds)),
        );
        let control = machine.control(paths);
        return car_control::bridge::serve(&control, stdin, io.out);
    }
    let control = machine.control(paths);
    let mut words = vec![command];
    if let Some(json) = args.get("json").text().filter(|each| !each.is_empty()) {
        words.push(json.to_owned());
    }
    if let Some(file) = args.get("file").text() {
        words.push("--file".into());
        words.push(file.to_owned());
    }
    if let Some(origin) = args.get("origin").text() {
        words.push("--origin".into());
        words.push(origin.to_owned());
    }
    car_control::bridge::one_shot(&control, &words, stdin, io.out)
}

/// `mcpserver.main(argv)`: the server over this process's streams, and the start with Codex beside the handshake.
pub fn mcp(machine: &Machine, argv: &[String], io: &mut Io, stdin: &mut dyn Read) -> i32 {
    // `mcpserver.main` parses before it says UTF-8 and LF on its streams: argparse's own lines end CRLF.
    let args = match argparse::parse_args(PARSERS, MCP, argv) {
        Ok(args) => args,
        Err(exit) => return shown(exit, io),
    };
    let home = args
        .get("home")
        .text()
        .filter(|each| !each.is_empty())
        .map(str::to_owned)
        .or_else(|| installed_home(machine));
    let paths = match machine.paths(home.as_deref()) {
        Ok(paths) => paths,
        Err(message) => {
            let _ = io.err.write_all(format!("{message}\r\n").as_bytes());
            return 1;
        }
    };
    let control = machine.control(paths.clone());
    // v0.6.9's start with Codex: only for an installation (a home), at once, beside the handshake, and given
    // STARTER_GRACE_SECONDS once the server is done - never more (the reference's daemon thread, named as the reference
    // names it). A thread that cannot be had leaves the channel closed: the wait ends at once.
    let home = home.filter(|_| car_config::names::IS_CODEX);
    let finished = home.is_some().then(|| {
        let (told, heard) = std::sync::mpsc::channel::<()>();
        let starter = machine.control(paths);
        let _ = car_machine::stack::try_spawn_deep("start-for-codex", move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                starter.start_for_codex(car_control::codexstart::CONFIRM_SECONDS);
            }));
            let _ = told.send(());
        });
        heard
    });
    let code = car_control::mcp::Server::new(&control).serve(stdin, io.out);
    if let Some(heard) = finished {
        let _ = heard.recv_timeout(std::time::Duration::from_secs_f64(
            car_control::mcp::server::STARTER_GRACE_SECONDS,
        ));
    }
    code
}

/// The real machine this program runs on: car-control's SystemHost and this crate's SystemOutside, with the
/// installation found from where this program is.
pub fn system_machine() -> Machine {
    system_machine_for(car_watcher::api::null)
}

/// The machine of an edition whose plug `factory` makes (`edition.load`): the other edition's binary hands its own.
pub fn system_machine_for(factory: car_watcher::api::Factory) -> Machine {
    system_machine_for_app(factory, car_watcher::parts::codex::parts())
}

/// The same machine for the app whose parts these are.
pub fn system_machine_for_app(
    factory: car_watcher::api::Factory,
    parts: Arc<dyn AppParts>,
) -> Machine {
    let exe = std::env::current_exe().unwrap_or_default();
    let project_root = crate::setup::project_root_of(&exe)
        .to_string_lossy()
        .into_owned();
    // S6.2b4: Diagnostics' check and Rescan's judge are the watcher's own rules (car-watcher `checkhost`), with the
    // edition's plug of the home they are asked for (the same one the CLI's Controls take).
    let plugs = Arc::new(crate::cli::Plugs::new(factory));
    let for_host = Arc::clone(&plugs);
    let host: Arc<dyn Host> = Arc::new(
        car_watcher::checkhost::WatcherHost::system(
            Arc::new(car_control::host::SystemHost::for_app(
                &project_root,
                parts.clone(),
            )),
            Arc::new(car_policy::plug::Guarded::null()),
            &project_root,
        )
        .with_plugs(Arc::new(move |paths: &car_config::Paths| {
            for_host.get(paths)
        }))
        .with_parts(Arc::clone(&parts)),
    );
    Machine {
        host,
        outside: Arc::new(crate::seam::SystemOutside::for_app(parts)),
        project_root,
        env: Arc::new(|name: &str| std::env::var(name).ok()),
        plugs,
    }
}

/// `main()`: this process's arguments and streams; the exit code. Panics end as an uncaught exception does (D15).
pub fn main_with(extra: &[Role]) -> i32 {
    main_for(extra, car_watcher::api::null)
}

/// `main()` of an edition: its own roles, and the factory of its plug (`edition.load(paths)`).
pub fn main_for(extra: &[Role], factory: car_watcher::api::Factory) -> i32 {
    main_for_app(extra, factory, car_watcher::parts::codex::parts())
}

/// `main()` of a program for another app: everything it asks of that app goes to `parts`, beside the edition's plug.
pub fn main_for_app(
    extra: &[Role],
    factory: car_watcher::api::Factory,
    parts: Arc<dyn AppParts>,
) -> i32 {
    if !car_watcher::parts::accepts(&*parts) {
        return 1;
    }
    // A thread with the stack for a deeply nested document (car_machine::stack); a panic ends as it did on this one.
    let extra = extra.to_vec();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        car_machine::stack::run_deep(move || main_on_this_thread(&extra, factory, parts))
    }))
    .unwrap_or(1)
}

fn main_on_this_thread(
    extra: &[Role],
    factory: car_watcher::api::Factory,
    parts: Arc<dyn AppParts>,
) -> i32 {
    let argv: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|each| each.to_string_lossy().into_owned())
        .collect();
    let machine = system_machine_for_app(factory, parts);
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    // Not locked for the process's life: a role that reads standard input on a thread of its own (the advanced
    // edition's Stop hook handler, within its budget) takes `std::io::stdin()` there, and each read here locks it.
    let mut input = std::io::stdin();
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        dispatch(&machine, extra, &argv, &mut io, &mut input)
    })) {
        Ok(code) => code,
        Err(payload) => {
            // An exception nothing caught ends the process as Python's does: its traceback on stderr, code 1. What
            // the port raised ([`car_machine::caught::Raised`]) has a class and a text; any other panic is silent.
            if let Some(raised) = car_machine::caught::raised(&*payload) {
                let _ = writeln!(
                    io.err,
                    "Traceback (most recent call last):\n{}: {}",
                    raised.class, raised.message
                );
            }
            1
        }
    }
}

/// The value a role's answer says nothing with (for tests of the table).
pub fn none() -> Value {
    Value::Null
}

/// Whether a path is this program's own installation's (for tests).
pub fn under(path: &Path, home: &Path) -> bool {
    path.starts_with(home)
}

#[cfg(test)]
mod nufix_tests {
    use super::*;

    /// Seat nufix (REVIEW-nu NUR-7): setup accepts the watcher's package_signer trust; nothing else changes.
    #[test]
    fn engine_trusted_accepts_both_signature_trusts_and_nothing_else() {
        let said =
            |official: bool, reason: &str| trusted_answer(Some((official, reason.to_owned())));
        assert_eq!(said(true, "openai_signature"), 0);
        assert_eq!(said(true, "package_signer"), 0);
        assert_eq!(said(true, "official_location"), 1);
        assert_eq!(said(true, "Package_Signer"), 1);
        assert_eq!(said(false, "package_signer"), 1);
        assert_eq!(said(false, "wrong_signer"), 1);
        assert_eq!(said(false, "openai_signature"), 1);
        assert_eq!(trusted_answer(None), 1);
    }
}
