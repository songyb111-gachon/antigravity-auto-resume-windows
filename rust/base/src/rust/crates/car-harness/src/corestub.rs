//! car-core-stub's body, one source for both editions' stubs (seat coreharness): the standard workspace's
//! `car-core-stub` (src/bin/car-core-stub.rs, the NULL plug) and the other workspace's example of the same name (with
//! the advanced edition's own plug), each of which includes this file by path. Not a module of the car-harness library,
//! and naming nothing of the other workspace: no standard program changes with it there or not.
//!
//! The program the CODEX_AR_CORE=rust shim starts (tests/rustdiff/shim.py): the Python entry point's name, then its own
//! argv - `bridge <controlcli argv>`, `mcp <mcpserver argv>`, `cli <cli argv>` - run by car-bin exactly as
//! `codex-auto-resume.exe` runs them (S5.2). `cli` is the command line itself, never `plugin_setup.py`'s commands of
//! the same names (`codex-auto-resume.exe status` is plugin_setup's; `cli.main(["status"])` is the CLI's).
//!
//! The installation it answers for is the repository the shim runs from: `CODEX_AR_PROJECT_ROOT`, else the folder
//! `depth` above this program (`main_with`), where `.codex-plugin/plugin.json` gives the version and `src/` the
//! package.
//!
//! It runs on a registry of its own (seat corefix): the test that starts it stands in for `winreg` in Python, which
//! this program cannot see, so before anything else HKEY_CURRENT_USER and HKEY_LOCAL_MACHINE are private hives
//! (car-platform `registry::private_for_this_process`), and it refuses to run where they cannot be made.

use std::path::PathBuf;
use std::sync::Arc;

use car_bin::cli::{Io, Machine};
use car_control::host::Host;

pub fn project_root() -> PathBuf {
    if let Ok(named) = std::env::var("CODEX_AR_PROJECT_ROOT")
        && !named.is_empty()
    {
        return PathBuf::from(named);
    }
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors()
        .find(|folder| {
            folder.join("src/auto_resume.py").is_file()
                && folder.join(".codex-plugin/plugin.json").is_file()
        })
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Run the stub with the edition's plug factory, reading from the project named by the shim
/// or identified above the executable.
pub fn main_with(plugs: fn() -> Arc<car_bin::cli::Plugs>) {
    // The real-engine guard (car-platform `realengine`): a test-only binary never finds, lists or starts this PC's
    // installed Codex engine or app. SAFETY: the first statement of main, before any thread exists.
    unsafe { std::env::set_var(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1") };
    // The real-registry guard (seat corefix): the test that started this program stands in for `winreg` in Python,
    // which this program cannot see, so its registry is a private one (car-platform `registry::private_for_this_process`):
    // the folder the shim names, else one of this program's own under %TEMP% (its older hives swept first).
    if std::env::var_os(car_platform::registry::NO_REAL_REGISTRY)
        .is_none_or(|value| value.is_empty())
    {
        let folder = std::env::temp_dir().join("car-core-stub-registry");
        sweep(&folder);
        // SAFETY: still the first statements of main, before any thread exists.
        unsafe { std::env::set_var(car_platform::registry::NO_REAL_REGISTRY, &folder) };
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|entry| entry == "cli")
    {
        learn_the_shells_folders();
    }
    if let Err(reason) = car_platform::registry::private_for_this_process() {
        eprintln!("car-core-stub: {reason}; nothing is run, as the real registry would be next");
        std::process::exit(3);
    }
    // A thread with the stack for a deeply nested document (car_machine::stack).
    car_machine::stack::run_deep(move || run(plugs));
}

/// The shell reads what its known folders are from HKEY_LOCAL_MACHINE once, the first time it meets a path in one. With
/// the empty hive in place by then it knows none, and a shortcut into the profile (the tests' %TEMP%) has no target. So it
/// meets one before: it is asked for a shortcut in a folder that is not there, which it cannot save, and nothing is written.
/// The program itself never replaces that key.
fn learn_the_shells_folders() {
    use car_platform::shortcut::{Ask, Contents, Shell, SystemShell};
    let known = std::env::temp_dir();
    let link = known.join("car-core-stub-no-such-folder").join("none.lnk");
    let ask = Ask::Make(Contents {
        link: link.to_string_lossy().into_owned(),
        target: known.to_string_lossy().into_owned(),
        arguments: String::new(),
        working_folder: String::new(),
        icon: String::new(),
        aumid: String::new(),
        description: String::new(),
    });
    let _ = SystemShell.ask(&ask, std::time::Duration::from_secs(60));
}

/// The hives an earlier run of this program left in `folder` an hour ago or more (one still loaded cannot be removed,
/// and is left).
fn sweep(folder: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let hour = std::time::Duration::from_secs(3600);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|found| found.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= hour);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn run(plugs: fn() -> Arc<car_bin::cli::Plugs>) {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|each| each.to_string_lossy().into_owned())
        .collect();
    let root = project_root().to_string_lossy().into_owned();
    let host: Arc<dyn Host> = Arc::new(car_control::host::SystemHost::new(&root));
    let machine = Machine {
        host,
        outside: Arc::new(car_bin::seam::SystemOutside),
        project_root: root,
        env: Arc::new(|name: &str| std::env::var(name).ok()),
        plugs: plugs(),
    };
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let (mut out, mut err) = (stdout.lock(), stderr.lock());
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let code = match arguments.split_first() {
        Some((entry, rest)) if entry == "bridge" => {
            car_bin::roles::bridge(&machine, rest, &mut io, &mut input)
        }
        Some((entry, rest)) if entry == "mcp" => {
            car_bin::roles::mcp(&machine, rest, &mut io, &mut input)
        }
        Some((entry, rest)) if entry == "cli" => {
            match car_bin::argparse::parse_args(
                car_bin::parsers_gen::PARSERS,
                car_bin::parsers_gen::CLI,
                rest,
            ) {
                Ok(args) => car_bin::cli::run(&machine, &args, &mut io),
                Err(exit) => car_bin::roles::shown(exit, &mut io),
            }
        }
        _ => {
            eprintln!("car-core-stub: an entry point is bridge, mcp or cli");
            3
        }
    };
    std::process::exit(code);
}
