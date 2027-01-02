//! An installation whose edition changes: the new edition's plug is told which one it replaces, once it can be.
//!
//! Told twice by an installer that enters the advanced edition over advanced settings kept from before, and the same
//! both times. First by `enter-edition`, which install.ps1 asks of the archive's own core before it moves a file: from
//! the moment the advanced files are in place the sign-in value starts them, and features left armed would run in a PC
//! restarted before setup (REV-INST-2, REV-INST-3, REV-INST-4). Then by `install --edition-from`, as in v0.6.26.

use std::io::Read;

use car_config::Paths;
use car_watcher::handover::Reader;

use crate::cli::{CliError, Io, Machine};
use crate::setup::{EXIT_ERROR, EXIT_OK, runtime_home};

/// The plug of `paths` told that this edition replaces `previous`: this edition's name, and whether it is another one.
/// A plug that could not be loaded refuses the change rather than leaving it half made.
pub fn tell(
    machine: &Machine,
    paths: &Paths,
    previous: &str,
) -> Result<(&'static str, bool), CliError> {
    let plug = machine.plugs.get(paths);
    let held = plug.held();
    if let Some(reason) = held.damaged() {
        return Err(CliError(format!(
            "the advanced package could not be loaded ({}); the edition change was not completed",
            reason.as_str()
        )));
    }
    let edition = held.edition().as_str();
    if edition == previous {
        return Ok((edition, false));
    }
    let told = car_policy::plug::Edition::parse(previous).map(|from| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| held.edition_changed(from)))
    });
    if !matches!(told, Some(Ok(Ok(())))) {
        return Err(CliError(format!(
            "the {edition} edition could not be set up after the change"
        )));
    }
    Ok((edition, true))
}

/// `enter-edition <previous>`: [`tell`] for the runtime home alone, before any of this edition's files are in it. No
/// registration is written, no watcher is asked for and no note is taken away: `setup` follows and does those.
pub fn enter(machine: &Machine, argv: &[String], io: &mut Io, _stdin: &mut dyn Read) -> i32 {
    let [previous] = argv else {
        io.warn(concat!(
            "usage: ",
            car_config::product_text!(slug),
            " enter-edition EDITION"
        ));
        return 2;
    };
    match entered(machine, previous) {
        Ok(edition) => {
            io.say(&format!("entered: {edition}"));
            EXIT_OK
        }
        Err(CliError(message)) => {
            io.warn(&format!("error: {message}"));
            EXIT_ERROR
        }
    }
}

fn entered(machine: &Machine, previous: &str) -> Result<&'static str, CliError> {
    let home = runtime_home(machine)?;
    let paths = machine.paths(Some(&home)).map_err(CliError)?;
    if !matches!(paths.owns_home(), Ok(true)) {
        return Err(CliError(format!("{home} is not this program's")));
    }
    tell(machine, &paths, previous).map(|(edition, _)| edition)
}

/// The installed core is asked under the installation lock, after its watcher has stopped.
/// An unknown argument, an unverified home or a concurrent watcher vetoes replacement.
pub fn prepare(machine: &Machine, argv: &[String], io: &mut Io, _stdin: &mut dyn Read) -> i32 {
    let reader = match argv {
        [mode] if mode == "older" || mode == "schema5" => Reader::Older,
        [mode] if mode == "edition" => Reader::Edition,
        [mode] if mode == "stops" => Reader::Stops,
        [mode] if mode == "edition-stops" => Reader::EditionStops,
        _ => return 2,
    };
    let Ok(home) = runtime_home(machine) else {
        return EXIT_ERROR;
    };
    let Ok(paths) = machine.paths(Some(&home)) else {
        return EXIT_ERROR;
    };
    if !matches!(paths.owns_home(), Ok(true)) {
        return EXIT_ERROR;
    }
    let Ok(_held) = machine
        .outside
        .watcher_mutex(std::path::Path::new(&paths.state_dir), 0.0)
    else {
        return EXIT_ERROR;
    };
    let prepare = || {
        ready(
            machine,
            paths.clone(),
            reader,
            &machine.host.codex_home(),
            None,
        )
    };
    // The installer's word for the schema without folders of its records, whatever number it has here.
    if argv[0] == "schema5" {
        let Ok(report) = car_store::downgrade::downgrade_after(
            std::path::Path::new(&paths.state_dir),
            car_store::SCHEMA_VERSION,
            car_store::session::wall_clock(),
            &car_control::host::Probe,
            true,
            prepare,
        ) else {
            return EXIT_ERROR;
        };
        if car_machine::pyval::truthy(&report["changed"]) {
            let car_machine::json::Value::Int(rows) = &report["rows"] else {
                return EXIT_ERROR;
            };
            io.say(&format!(
                "downgrade: converted {} 0 0 0 0",
                rows.as_i64().unwrap_or_default()
            ));
        } else {
            io.say("downgrade: nothing");
        }
    } else if !prepare() {
        return EXIT_ERROR;
    }
    EXIT_OK
}

fn ready(
    machine: &Machine,
    paths: Paths,
    reader: Reader,
    codex_home: &str,
    codex_exe: Option<&str>,
) -> bool {
    let plug = machine.plugs.get(&paths);
    car_watcher::handover::prepare(
        paths,
        &machine.project_root,
        codex_home,
        codex_exe,
        plug,
        machine.host.clone(),
        machine.outside.engine_maker(),
        reader,
    )
}

fn has_manifest(home: &std::path::Path) -> bool {
    home.join(concat!("app/", car_config::product_text!(manifest_path)))
        .is_file()
}

#[test]
fn product_manifest() {
    let root = std::env::temp_dir().join(format!("car-manifest-{}", std::process::id()));
    let path = root.join("app").join(car_config::names::MANIFEST_PATH);
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    assert!(!has_manifest(&root));
    std::fs::write(path, "{}").unwrap();
    assert!(has_manifest(&root));
    std::fs::remove_dir_all(root).unwrap();
}

/// Also protect a direct downgrade-state, which already holds the watcher mutex.
pub(crate) fn downgrade(app: &crate::cli::App, target: i64) -> car_store::Result<car_store::Row> {
    car_store::downgrade::downgrade_after(
        std::path::Path::new(&app.paths.state_dir),
        target,
        car_store::session::wall_clock(),
        &car_control::host::Probe,
        // Opening the CLI already marked config and logs. Only the installer
        // claims the root or puts a program manifest in it.
        app.paths.owns(&app.paths.home) || has_manifest(std::path::Path::new(&app.paths.home)),
        || {
            ready(
                &app.machine,
                app.paths.clone(),
                Reader::Older,
                &app.codex_home,
                app.codex_exe_override.as_deref(),
            )
        },
    )
}
