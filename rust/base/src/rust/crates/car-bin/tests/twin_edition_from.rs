//! Rust twin of what seat amend dropped from tests/test_edition.py on the Rust core (tests/tag_amendments.json class W-d;
//! DECISIONS.md "Two maintainer answers", 2026-12-01): EditionFromTests hand `install --edition-from` a Python Plug of the
//! test's own through a patch of `edition.plug`, which car-core-stub cannot see (it has no pipe to the test; seat
//! coreharness round 3). Here car-bin's command line runs in process with plugs of this file's own, through the
//! factory an edition hands car-bin: the standard edition notes the change and does nothing - its NULL told once with the
//! edition it replaced, seen through a plug whose answers are all NULL's and whose `edition_changed` is written down,
//! the tag's patch of `Plug.edition_changed` (seat heldfix); the new edition's plug is
//! told which edition it replaced, once; a package that cannot be loaded refuses the change; a plug that fails to set
//! itself up fails the install without saying why. One test in a file of its own: it sets this process's guards first
//! (a private registry, scratch homes, every refusal recorded), as tests/bridge_set_aside.rs does.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_bin::cli::{Io, Machine, Plugs};
use car_bin::seam::SystemOutside;
use car_control::host::Host;
use car_policy::plug::{DamagedPlug, Edition, Guarded, HookFailed, Plug, PlugFailure};

static TOLD: Mutex<Vec<Edition>> = Mutex::new(Vec::new());

struct Entered {
    fails: bool,
}

impl Plug for Entered {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
    fn badge(&self) -> &'static str {
        "Advanced"
    }
    fn edition_changed(&self, previous: Edition) -> Result<(), HookFailed> {
        if self.fails {
            return Err(HookFailed);
        }
        TOLD.lock().unwrap().push(previous);
        Ok(())
    }
}

/// NULL with its `edition_changed` written down - the tag test's `patch.object(Plug, "edition_changed")` over the
/// standard edition's NULL: every other answer is the trait's default, which is NULL's own (car-policy `NullPlug` is
/// `impl Plug for NullPlug {}`), its edition the standard one.
struct NullNoted;

static NULL_TOLD: Mutex<Vec<Edition>> = Mutex::new(Vec::new());

impl Plug for NullNoted {
    fn edition_changed(&self, previous: Edition) -> Result<(), HookFailed> {
        NULL_TOLD.lock().unwrap().push(previous);
        Ok(())
    }
}

fn null_noted(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(NullNoted))
}

fn entered(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(Entered { fails: false }))
}

fn failing(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(Entered { fails: true }))
}

fn damaged(_paths: &car_config::Paths) -> Guarded {
    Guarded::new(Box::new(DamagedPlug {
        reason: PlugFailure::ImportFailed,
    }))
}

/// `codex-auto-resume --quiet install <words>` in process with the plugs `factory` makes: (code, stdout, stderr).
fn install(
    factory: car_watcher::api::Factory,
    home: &Path,
    words: &[&str],
) -> (i32, String, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(4)
        .expect("the repository")
        .to_string_lossy()
        .into_owned();
    let host: Arc<dyn Host> = Arc::new(car_control::host::SystemHost::new(&root));
    let machine = Machine {
        host,
        outside: Arc::new(SystemOutside),
        project_root: root,
        env: Arc::new(|name: &str| std::env::var(name).ok()),
        plugs: Arc::new(Plugs::new(factory)),
    };
    let home = home.to_string_lossy().into_owned();
    let mut all = vec!["--home", home.as_str(), "--quiet", "install"];
    all.extend_from_slice(words);
    let all: Vec<String> = all.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        match car_bin::argparse::parse_args(
            car_bin::parsers_gen::PARSERS,
            car_bin::parsers_gen::CLI,
            &all,
        ) {
            Ok(args) => car_bin::cli::run(&machine, &args, &mut io),
            Err(exit) => car_bin::roles::shown(exit, &mut io),
        }
    };
    (
        code,
        String::from_utf8_lossy(&out).replace("\r\n", "\n"),
        String::from_utf8_lossy(&err).replace("\r\n", "\n"),
    )
}

fn scratch() -> PathBuf {
    let place = std::env::temp_dir().join(format!("car-v0627-amend-from-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(place.join("codex")).unwrap();
    // SAFETY: this file's one test, before anything else runs.
    unsafe {
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1");
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_IPC, "1");
        std::env::set_var(car_config::names::ENV_CAR_NO_POWER_ACTION, "1");
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_POWER,
            place.join("power.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_LAUNCH,
            place.join("launches.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_TOAST,
            place.join("toasts.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_PROCESSES,
            place.join("processes.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_SECRETS,
            place.join("secrets.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_NETWORK,
            place.join("network.txt"),
        );
        std::env::set_var(
            car_config::names::ENV_CAR_NO_REAL_REGISTRY,
            place.join("registry"),
        );
        std::env::set_var(
            "CODEX_AUTO_RESUME_CODEX_EXE",
            place.join("no-codex").join("codex.exe"),
        );
        std::env::set_var("CODEX_AUTO_RESUME_DESKTOP", place.join("Desktop"));
        for name in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"] {
            std::env::set_var(name, &place);
        }
        std::env::set_var("CODEX_HOME", place.join("codex"));
    }
    assert_eq!(car_platform::registry::private_for_this_process(), Ok(true));
    place
}

#[test]
fn install_edition_from_tells_the_new_editions_plug_and_refuses_what_it_cannot_set_up() {
    let place = scratch();
    let home = |name: &str| place.join(name);

    // The standard edition: noted, nothing to do (the tag's NULL told, which does nothing).
    let (code, out, _) = install(
        car_watcher::api::null,
        &home("standard"),
        &["--edition-from", "advanced"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("edition               : standard (was advanced)"),
        "{out}"
    );
    // NULL is told, like any plug, once, with the edition it replaced, and has nothing to do (seat heldfix).
    NULL_TOLD.lock().unwrap().clear();
    let (code, out, _) = install(
        null_noted,
        &home("standard-noted"),
        &["--edition-from", "advanced"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("edition               : standard (was advanced)"),
        "{out}"
    );
    assert_eq!(*NULL_TOLD.lock().unwrap(), vec![Edition::Advanced]);
    let (code, out, _) = install(
        car_watcher::api::null,
        &home("same"),
        &["--edition-from", "standard"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("edition               : standard (unchanged)"),
        "{out}"
    );
    let (code, out, _) = install(car_watcher::api::null, &home("plain"), &[]);
    assert_eq!(code, 0, "{out}");
    assert!(
        !out.contains("edition"),
        "without it install says what it always said: {out}"
    );

    // The new edition's plug is told which edition it replaced, once.
    TOLD.lock().unwrap().clear();
    let (code, out, _) = install(entered, &home("entered"), &["--edition-from", "standard"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(*TOLD.lock().unwrap(), vec![Edition::Standard]);
    assert!(
        out.contains("edition               : advanced (was standard)"),
        "{out}"
    );

    // A package that cannot be loaded refuses the change.
    let (code, _, err) = install(damaged, &home("damaged"), &["--edition-from", "standard"]);
    assert_eq!(code, 1);
    assert!(err.contains("import_failed"), "{err}");

    // A plug that fails to set itself up fails the install, and says no more than that.
    let (code, _, err) = install(failing, &home("failing"), &["--edition-from", "standard"]);
    assert_eq!(code, 1);
    assert!(err.contains("could not be set up"), "{err}");
    let _ = std::fs::remove_dir_all(&place);
}
