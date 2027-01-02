//! Standard product entry points for the console and the watcher's DLL.
#![forbid(unsafe_code)]

mod diagnostics;
mod finder;
mod mcp;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod window_tests;

use aar_product::Antigravity;
use car_bin::{
    argparse::{self, Got, Namespace},
    cli::{self, Io},
    parsers_gen::{CLI, PARSERS},
    roles::{self, Role},
    setup,
};
use car_watcher::{api::null, parts::AppParts};
use host_proc::apart;
use std::{
    env, io,
    path::{Path, PathBuf},
    sync::Arc,
};

const OWN: &[Role] = &[
    Role {
        word: "mcp",
        run: mcp::serve,
    },
    // The middle copy that starts the watcher and ends, so that Antigravity's quitting does not reach it.
    Role {
        word: apart::ROLE,
        run: |_, args, _, _| {
            if own_program(args) {
                apart::middle(args)
            } else {
                1
            }
        },
    },
];

/// Ours, and the four steps of the plugin that the installer asks for.
fn extra() -> Vec<Role> {
    [OWN, aar_setup::roles()].concat()
}

/// The middle copy starts a program of this installation and no other (`win/apart.py`: its own `pythonw.exe`).
fn own_program(args: &[String]) -> bool {
    let folder = |exe: &Path| exe.parent()?.canonicalize().ok();
    let (Some(named), Ok(own)) = (args.get(1), env::current_exe()) else {
        return false;
    };
    folder(named.as_ref()).is_some_and(|there| folder(&own) == Some(there))
}

pub fn parts() -> Arc<dyn AppParts> {
    Arc::new(Antigravity::with_quota(finder::approved(None)).with_rows())
}

// The installation this program belongs to. A build in a source tree has none.
fn installation() -> Option<String> {
    let root = setup::project_root_of(&env::current_exe().ok()?);
    car_config::paths::installed_home(root.to_str()?)
}

// The core checks setup words before CLI words, and setup's are about the
// installation in the account: an installed program answers them so. In a
// source tree they would reach past the tree to the real installation.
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
    // `uninstall` is the installer's word too. With one of the command line's own options it is the command line's.
    let removal = args.first().is_some_and(|word| word == "uninstall")
        && args.iter().any(|word| word.starts_with("--keep-"));
    let installed = installation();
    let setup_word = |word: &str| {
        !cli_word(word) || installed.is_some() && roles::setup_commands().contains(&word)
    };
    if !removal && args.first().is_none_or(|word| setup_word(word)) {
        return roles::main_for_app(&extra(), null, parts());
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
            let mut parsed = match parse(&args) {
                Ok(parsed) => parsed,
                Err(exit) => return roles::shown(exit, &mut streams),
            };
            // Without this the folder of the program files would be taken for the product's.
            if let Some(home) = installed
                && parsed.get("home").text().is_none_or(str::is_empty)
                && env::var_os(car_config::paths::ENV_HOME).is_none_or(|home| home.is_empty())
            {
                parsed.values.insert("home", Got::Text(home));
            }
            command(parsed, &mut streams)
        })
    })
    .unwrap_or(1)
}

fn parse(args: &[String]) -> Result<Namespace, argparse::Exit> {
    let mut parsed = argparse::parse_args(PARSERS, CLI, args)?;
    if parsed.get("command").text() == Some("compat") && parsed.get("json").on() {
        // Only a local CLI report may include the folder and relay identity.
        parsed.values.insert("live", Got::Bool(true));
    }
    Ok(parsed)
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

fn prepare_named(args: &mut Namespace) -> Result<bool, &'static str> {
    let mut refused_home = false;
    for key in ["codex_home", "codex_exe"] {
        if let Some(value) = args.get(key).text() {
            if value.is_empty() {
                args.values.remove(key);
                continue;
            }
            if key == "codex_home" && !aar_product::valid_desktop_home(Path::new(value)) {
                // Refuse UNC and legacy foreign paths before any filesystem resolution or account fallback.
                let expanded =
                    absolute(value).filter(|p| aar_product::valid_desktop_home(Path::new(p)));
                match expanded {
                    Some(path) => {
                        args.values.insert(key, Got::Text(path));
                    }
                    None => {
                        args.values.remove(key);
                        refused_home = true;
                    }
                }
                continue;
            }
            let Some(path) = absolute(value) else {
                return Err("error: the path could not be resolved");
            };
            if key == "codex_exe" && !std::path::Path::new(&path).is_file() {
                return Err("error: Configured agy.exe does not exist");
            }
            args.values.insert(key, Got::Text(path));
        }
    }
    Ok(refused_home)
}

fn command(mut args: Namespace, streams: &mut Io) -> i32 {
    let refused_home = match prepare_named(&mut args) {
        Ok(refused) => refused,
        Err(message) => {
            streams.warn(message);
            return 1;
        }
    };
    let named = args.get("codex_exe").text().map(PathBuf::from);
    let mut product =
        Antigravity::with_quota(finder::approved(named.clone())).with_command_program(named);
    if refused_home {
        product = product.with_desktop(PathBuf::new());
    } else if let Some(home) = args.get("codex_home").text() {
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
