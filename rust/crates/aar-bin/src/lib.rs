//! Standard product entry points for the console and the watcher's DLL.
#![forbid(unsafe_code)]

mod diagnostics;
mod finder;
mod mcp;
#[cfg(test)]
mod tests;

use aar_product::Antigravity;
use car_bin::{
    argparse::{self, Got, Namespace},
    cli::{self, Io},
    parsers_gen::{CLI, PARSERS},
    roles::{self, Role},
};
use car_watcher::{api::null, parts::AppParts};
use host_proc::apart;
use std::{env, io, path::PathBuf, sync::Arc};

const EXTRA: &[Role] = &[
    Role {
        word: "mcp",
        run: mcp::serve,
    },
    // The middle copy that starts the watcher and ends, so that Antigravity's quitting does not reach it.
    Role {
        word: apart::ROLE,
        run: |_, args, _, _| apart::middle(args),
    },
];

pub fn parts() -> Arc<dyn AppParts> {
    Arc::new(Antigravity::with_quota(finder::approved(None)))
}

// The core checks setup words before CLI words. In particular, setup's
// "enable" would also start a watcher and use the installer's home.
fn cli_word(word: &str) -> bool {
    word.starts_with('-')
        || matches!(
            word,
            "status"
                | "doctor"
                | "compat"
                | "diagnostics"
                | "pending"
                | "logs"
                | "enable"
                | "disable"
                | "cancel"
                | "stop"
                | "activate"
                | "run"
        )
}

pub fn run() -> i32 {
    // The comparison runs with empty, process-private hives. Never fall through
    // to registered commands if Windows could not isolate them.
    #[cfg(debug_assertions)]
    if car_platform::registry::private_for_this_process().is_err() {
        eprintln!("could not isolate registry");
        return 1;
    }
    let Ok(args) = env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect::<Result<Vec<_>, _>>()
    else {
        return 2;
    };
    if args.first().is_none_or(|arg| !cli_word(arg)) {
        return roles::main_for_app(EXTRA, null, parts());
    }
    // Only the CLI takes global options before its first word. Leave bridge
    // payloads, setup arguments and MCP messages untouched.
    std::panic::catch_unwind(move || {
        car_machine::stack::run_deep(move || {
            let mut streams = Io {
                out: &mut io::stdout().lock(),
                err: &mut io::stderr().lock(),
                silent: false,
            };
            let parsed = match parse(&args) {
                Ok(parsed) => parsed,
                Err(exit) => return roles::shown(exit, &mut streams),
            };
            command(parsed, &mut streams)
        })
    })
    .unwrap_or(1)
}

// The shared capability switch hides the marketplace compatibility command.
// Keep the desktop command local, using the same parser for its three options.
// A word used as an option value must never select a different command.
fn parse(args: &[String]) -> Result<Namespace, argparse::Exit> {
    let original = argparse::parse_args(PARSERS, CLI, args).map_err(|exit| match exit {
        argparse::Exit::Help(text) if text.contains(",doctor,activate,") => {
            let text = text.replace(",doctor,activate,", ",doctor,compat,activate,")
                .replace("\n    activate ", "\n    compat              show compatibility data for Antigravity\n    activate ");
            argparse::Exit::Help(text)
        }
        other => other,
    });
    if !matches!(original, Err(argparse::Exit::Error(_))) {
        return original;
    }
    let Some(index) = PARSERS
        .get(CLI)
        .into_iter()
        .flat_map(|p| p.actions)
        .flat_map(|a| a.commands)
        .find_map(|(word, i)| (*word == "compat").then_some(*i))
    else {
        return original;
    };
    for (pos, word) in args.iter().enumerate() {
        if word != "compat" {
            continue;
        }
        let Some((before, tail)) = args.split_at_checked(pos) else {
            continue;
        };
        let Some((_, after)) = tail.split_first() else {
            continue;
        };
        // Parse the globals with a visible command that takes no arguments.
        let mut globals = before.to_vec();
        globals.push("status".into());
        let Ok(mut parsed) = argparse::parse_args(PARSERS, CLI, &globals) else {
            continue;
        };
        if parsed.commands != ["status"] {
            continue;
        }
        let options = argparse::parse_args(PARSERS, index, after)?;
        parsed.values.extend(options.values);
        parsed.commands = vec!["compat"];
        parsed.values.insert("command", Got::Text("compat".into()));
        if parsed.get("json").on() {
            // Only a local CLI report may include the folder and relay identity.
            parsed.values.insert("live", Got::Bool(true));
        }
        return Ok(parsed);
    }
    original
}

fn absolute(value: &str) -> Option<String> {
    let path = PathBuf::from(value);
    let expanded = match path.strip_prefix("~") {
        Ok(tail) => PathBuf::from(env::var_os("USERPROFILE")?).join(tail),
        Err(_) => path,
    };
    std::path::absolute(expanded)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

fn command(mut args: Namespace, streams: &mut Io) -> i32 {
    for key in ["codex_home", "codex_exe"] {
        if let Some(value) = args.get(key).text() {
            if value.is_empty() {
                args.values.remove(key);
                continue;
            }
            let Some(path) = absolute(value) else {
                streams.warn("error: the path could not be resolved");
                return 1;
            };
            if key == "codex_exe" && !std::path::Path::new(&path).is_file() {
                streams.warn("error: Configured agy.exe does not exist");
                return 1;
            }
            args.values.insert(key, Got::Text(path));
        }
    }
    let named = args.get("codex_exe").text().map(PathBuf::from);
    let mut product =
        Antigravity::with_quota(finder::approved(named.clone())).with_command_program(named);
    if let Some(home) = args.get("codex_home").text() {
        product = product.with_desktop(home.into());
    }
    let exporting = args.get("command").text() == Some("diagnostics");
    if exporting {
        product = product.observing_history();
    }
    let product = Arc::new(product);
    let machine = roles::system_machine_for_app(null, product.clone());
    if exporting {
        return diagnostics::run(&machine, &product, &args, streams);
    }
    cli::run(&machine, &args, streams)
}
