//! The advanced edition's car-core-stub (seat coreharness): the program the CODEX_AR_CORE=rust shim starts in the
//! advanced lane (CODEX_AR_EDITION=advanced, tests/rustdiff/shim.py `executable`), with the plug the advanced edition's
//! codex-auto-resume.exe hands car-bin (src/main.rs: car-adv's `product::plug`, Windows' UI languages for its words) -
//! where the standard workspace's stub hands the NULL plug. Its body is the standard stub's own source
//! (src/rust/crates/car-harness/src/corestub.rs), included by path: an example of this workspace, so no standard program
//! changes with or without the advanced tree (src/advanced/rust/tools/check_rebuild.sh).
//!
//! The plug's installation: an installed advanced edition holds both packages in `app\src` and car-adv's
//! `product::plug` finds its own there, above the program. In the repository the advanced package is `src/advanced/src`
//! (the Python lane's PYTHONPATH="src;src/advanced/src"), so the plug is made over `src/advanced/` - `product::plug_in`, the
//! same factory with that root - and the core's own installation stays the repository (plugin.json, `src/`).
//!
//! What the advanced plug reaches outside this process is never this PC's (seat guardfix, REVIEW-gate2 FIX 3): the
//! Python tests stand in for `credentials.Secrets`' backend, the report's gh and the cards' hands with patches this
//! program cannot see. So before anything runs, CAR_NO_REAL_SECRETS and CAR_NO_REAL_NETWORK are set where the shim did
//! not name a file for them (car-platform's Credential Manager reads, writes and deletes nothing - its targets are not
//! per home, so a scratch home's secret would be the installed advanced edition's -; WinHTTP reaches nothing but
//! 127.0.0.1; gh and Codex's sign-in and sign-out are not started: each refused and recorded), and the cards' world is
//! the product's with every hand that acts outside answered as car-adv's bare world answers it ([`stub_world`]): the
//! courier's start and run, the account's read, switch and Add, a saved account's read and put-in, the restart, and
//! the measurements.

#[path = "../../../../../rust/crates/car-harness/src/corestub.rs"]
mod corestub;

use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The source overlay shares the same repository discovery as the standard stub.
fn advanced_root() -> PathBuf {
    corestub::project_root().join("src").join("advanced")
}

/// The cards' world of this stub: the product's (`product::surfaces::world`), with each hand that acts outside this
/// process - a program started, Codex asked, an account switched, Codex restarted, a measurement run - answered as
/// car-adv's bare world answers it. Its Credential Manager is the product's, refused by CAR_NO_REAL_SECRETS (`main`).
fn stub_world(paths: &car_config::Paths, root: &Path) -> car_adv_control::surfaces::World {
    let bare = car_adv_control::surfaces::World::bare();
    car_adv_control::surfaces::World {
        start: bare.start,
        run: bare.run,
        account_read: bare.account_read,
        account_switch: bare.account_switch,
        restart_run: bare.restart_run,
        accounts_add: bare.accounts_add,
        accounts_read_one: bare.accounts_read_one,
        accounts_put_in: bare.accounts_put_in,
        measuring: bare.measuring,
        ..car_adv::product::surfaces::world(paths, root)
    }
}

/// Which plug the test's own `edition.plug` answers, as the shim (tests/rustdiff/shim.py `stub_environment`) tells
/// it: "installation" - not patched, so the reference loads the installation's (`edition.load` over the core's
/// `src`: NULL in the repository, whose `src` has no advanced package, as the Python advanced lane's) -, "null" - a
/// test's NULL -, anything else or nothing (a test's advanced plug, or a run outside the shim) the advanced package's.
const STUB_PLUG: &str = "CAR_STUB_PLUG";

fn advanced_plug(paths: &car_config::Paths) -> car_policy::plug::Guarded {
    match std::env::var(STUB_PLUG).as_deref() {
        Ok("null") => return car_policy::plug::Guarded::null(),
        Ok("installation") => {
            // The installation is the core's (the repository, or the overlay the shim made): `plug_in` takes the
            // package only where it sits beside the core's in `src`, and is NULL elsewhere.
            let installation = corestub::project_root();
            if !car_policy::plug::edition::beside(&installation.join("src")) {
                return car_policy::plug::Guarded::null();
            }
            let _ = car_adv_control::surfaces::install_world(stub_world(paths, &installation));
            return car_adv::product::plug_in(paths, &installation);
        }
        _ => {}
    }
    let root = advanced_root();
    // Installed first, so the plug's own `surfaces::install` (the product's world) finds the world already given.
    let _ = car_adv_control::surfaces::install_world(stub_world(paths, &root));
    car_adv::product::plug_in(paths, &root)
}

fn advanced_plugs() -> Arc<car_bin::cli::Plugs> {
    car_adv::product::install_windows_languages(car_platform::languages::preferred_ui_languages);
    Arc::new(car_bin::cli::Plugs::new(advanced_plug))
}

/// The guards the advanced plug's reach needs, set where the environment did not name them (the shim names a file for
/// each, where the refusals are kept): "1" refuses without recording.
const GUARDS: [&str; 2] = [
    car_platform::realworld::NO_REAL_SECRETS,
    car_platform::realworld::NO_REAL_NETWORK,
];

fn main() {
    for name in GUARDS {
        if std::env::var_os(name).is_none_or(|value| value.is_empty()) {
            // SAFETY: the first thing this program does, before any thread is started.
            unsafe { std::env::set_var(name, "1") };
        }
    }
    corestub::main_with(advanced_plugs);
}
