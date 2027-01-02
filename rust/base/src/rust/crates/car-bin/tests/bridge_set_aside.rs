//! Seat guardfix: `bridge serve` - the Dashboard's long-lived bridge - sweeps what an update set aside, as v0.6.26's
//! `controlcli.main` starts `sweep_soon(control)` before `serve` (v0.6.24: an update over a stopped watcher starts no
//! watcher, so the bridge is the only one to remove the renamed `.old-<stamp>` window); the one-shot form starts none.
//! It FAILED while car-bin's serve left the sweep to the watcher. One test in a file of its own: it sets this
//! process's environment first (the guards, a private registry, scratch homes and process list).

use std::path::Path;
use std::sync::Arc;

use car_bin::cli::{Io, Machine};
use car_bin::seam::SystemOutside;
use car_control::host::Host;

fn bridge(words: &[&str]) -> i32 {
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
        plugs: car_bin::cli::Plugs::null(),
    };
    let words: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    car_bin::roles::bridge(&machine, &words, &mut io, &mut std::io::empty())
}

#[test]
fn the_long_lived_bridge_sweeps_what_an_update_set_aside_and_the_one_shot_form_does_not() {
    let place =
        std::env::temp_dir().join(format!("car-v0627-guardfix-sweep-{}", std::process::id()));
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
            car_config::names::ENV_CAR_NO_REAL_REGISTRY,
            place.join("registry"),
        );
        std::env::set_var(
            "CODEX_AUTO_RESUME_CODEX_EXE",
            place.join("no-codex").join("codex.exe"),
        );
        for name in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"] {
            std::env::set_var(name, &place);
        }
        std::env::set_var("CODEX_HOME", place.join("codex"));
    }
    assert_eq!(car_platform::registry::private_for_this_process(), Ok(true));
    let home = place.join("home");
    std::fs::create_dir_all(&home).unwrap();
    // The home is ours (its marker), as an installation's is.
    let paths = car_config::Paths::new(
        Some(&home.to_string_lossy()),
        &home.to_string_lossy(),
        &|_: &str| None,
        car_config::Os::here(false, Arc::new(car_control::host::Probe)),
    )
    .unwrap();
    assert!(paths.claim_home());
    let old = home.join("CodexAutoResumeSettings.exe.old-20261201010203");
    let home_text = home.to_string_lossy().into_owned();

    // The one-shot form: no sweep, even after the first look's wait.
    std::fs::write(&old, b"the old window").unwrap();
    assert_eq!(bridge(&["--home", &home_text, "status"]), 0);
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(old.exists(), "a one-shot command swept");

    // serve: its input ends at once, and the sweep it started takes the copy after its first wait (3 s).
    assert_eq!(bridge(&["--home", &home_text, "serve"]), 0);
    std::thread::sleep(std::time::Duration::from_secs(6));
    let left = old.exists();
    let _ = std::fs::remove_dir_all(&place);
    assert!(
        !left,
        "the long-lived bridge left what the update set aside"
    );
}
