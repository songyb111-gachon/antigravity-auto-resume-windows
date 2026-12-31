//! Rust twin of tests/test_app_server_surfaces.py CommandLineTests (seat core5; tests/tag_amendments.json, class W-d): the
//! tag test stands in for the engine the command line finds (`patch.object(App, "backend", lambda _self: Stand())`) and
//! for the look its `app_identity()` takes, which car-core-stub cannot see. Here car-bin's command line runs in process
//! with tests/twin_machine's Recording standing in for the same: an engine found (a scratch codex.exe, "codex-cli
//! 0.166.0") whose app look is "unmatched", "closed" or none, no identity; `status` and `doctor` say the ChatGPT app's
//! line from that look as v0.6.26's commands/status.py says it (`UNMATCHED_APP`, "not running / not paired", "not
//! running or not paired with the configured engine", `CLOSED_APP`), on the guarded machine.

mod twin_machine;

use car_bin::seam::Backend;
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine, nothing_else_reached};

/// The `ChatGPT app` line `words` printed (the tag test's `next(...)`): there must be one.
fn app_line(machine: &car_bin::cli::Machine, home: &str, command: &str) -> String {
    let (_code, out, err) = cli(machine, &["--home", home, command]);
    out.lines()
        .find(|line| line.starts_with("ChatGPT app"))
        .unwrap_or_else(|| panic!("no ChatGPT app line from {command}: {out}{err}"))
        .to_owned()
}

#[test]
fn the_app_line_says_the_look_the_engine_took() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let place = guards("appserver");
    let scratch = fresh(&place, "appserver");
    let exe = scratch.join("codex.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    let home = scratch.join("home").to_string_lossy().into_owned();
    let outside = Recording::new();
    let on = machine(Knobs::new(), outside.clone(), car_watcher::api::null, &[]);
    let looks = |look: &str| {
        *outside.backend.lock().unwrap() = Some((
            Backend {
                codex_exe: exe.to_string_lossy().into_owned(),
                engine_version: "codex-cli 0.166.0".to_owned(),
            },
            look.to_owned(),
        ));
    };

    // test_an_open_app_with_no_server_matched_is_said_as_that
    looks("unmatched");
    for command in ["status", "doctor"] {
        let line = app_line(&on, &home, command);
        assert!(
            line.contains("running, but its Codex server could not be matched"),
            "{command}: {line}"
        );
        assert!(!line.contains("not running"), "{command}: {line}");
    }

    // test_any_other_look_says_what_it_always_said
    for look in ["closed", ""] {
        looks(look);
        let line = app_line(&on, &home, "status");
        assert!(
            line.contains("not running / not paired"),
            "{look:?}: {line}"
        );
    }
    looks("");
    let line = app_line(&on, &home, "doctor");
    assert!(
        line.contains("not running or not paired with the configured engine"),
        "{line}"
    );
    // v0.6.26 (update resilience, proposal 8): an app the look found closed is no failure of the health check.
    looks("closed");
    let line = app_line(&on, &home, "doctor");
    assert!(line.contains("not running (not a problem"), "{line}");

    *outside.backend.lock().unwrap() = None;
    nothing_else_reached(&place);
}
