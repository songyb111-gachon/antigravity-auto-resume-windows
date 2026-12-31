//! Rust twins of what seat amend2 dropped from tests/test_downgrade.py on the Rust core (tests/tag_amendments.json class
//! W-d; DECISIONS.md "Two maintainer answers", 2026-12-01). ConvertedStateUnderTheInstallLockTests holds an install lock of
//! its own name (`homelock.INSTALL_LOCK` patched, so the real installer's is never touched) and catches the cancel's
//! notice at `notifier.deliver`: car-core-stub sees neither - it reads the real lock's name, and its toast is refused and
//! counted by the toast guard. Here car-bin's command line runs in process with the install-lock question answered as
//! held (tests/twin_machine's knob: `windows.install_in_progress()`, what the patched name decided) and the cancel's
//! announcement recorded where car-bin hands it on:
//!
//! * `test_a_notifications_cancel_and_the_commands_under_the_lock_upgrade_nothing`: a notification's cancel and a pause
//!   work through the older (schema 3) store, a status is refused, exactly one notice - the cancel's, of its
//!   conversation - is announced, nothing is upgraded;
//! * `test_the_installers_own_setup_switches_through_the_older_store_and_its_watcher_upgrades`: `enable` under the lock
//!   switches through the older store and upgrades nothing; openers that do not ask for the hold, and the watcher's own
//!   open, upgrade it (one backup), and the switch made through the older store holds.

mod twin_machine;

use std::path::Path;
use std::sync::Arc;

use car_machine::json::{Map, Str, Value};
use car_store::open::{OpenState, Opened, Windows};
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `PRAGMA user_version`, read from the database header (offset 60, big-endian; the store keeps no journal beside it).
fn schema(state: &Path) -> u32 {
    let bytes = std::fs::read(state.join("state.sqlite")).unwrap();
    u32::from_be_bytes(bytes[60..64].try_into().unwrap())
}

/// Every upgrade leaves its own copy of the older state.
fn upgraded(state: &Path) -> Vec<String> {
    std::fs::read_dir(state)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("state.v3-backup-"))
        .collect()
}

fn key() -> String {
    "a".repeat(64)
}

/// A usage limit of the conversation registered as `key`, its turn's id ending in `turn`, `later` seconds after the first.
fn waits(store: &car_store::Store, key: &str, turn: u8, later: f64) {
    let mut row = Map::new();
    let mut put = |name: &str, value: Value| {
        row.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put(
        "turn_id",
        Value::from(format!("0a1b2c3d-0002-7000-8000-{turn:012}")),
    );
    put("completed_at", Value::Float(1_788_628_349.0 + later));
    put("started_at", Value::Float(1_788_627_820.0 + later));
    put("ordinal", Value::from(1));
    put("interruption_id", Value::from(key));
    put("reset_at", Value::Float(1_788_645_827.0 + later));
    put("limit_type", Value::from("codex:primary_hint"));
    put("uncertain", Value::Bool(true));
    let register = car_store::records::Register::default();
    assert!(
        store
            .register(&row, 1_788_628_400.0 + later, &register)
            .unwrap()
    );
}

/// A schema-3 state of a scratch home with one waiting record, made as `-Pick` makes it: `downgrade-state --to 3`.
fn converted(place: &Path, name: &str) -> std::path::PathBuf {
    converted_with(place, name, &|_| ())
}

/// The same with what `more` does to the state before it is converted.
fn converted_with(
    place: &Path,
    name: &str,
    more: &dyn Fn(&car_store::Store),
) -> std::path::PathBuf {
    let home = fresh(place, name);
    let host = Knobs::new();
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "disable"]);
    assert_eq!(code, 0, "{out}");
    {
        let store = car_store::Store::open(&home.join("config"), host.links()).expect("the state");
        waits(&store, &key(), 2, 0.0);
        more(&store);
    }
    let (code, out, _) = cli(
        &asked,
        &[
            "--quiet",
            "--home",
            &text(&home),
            "downgrade-state",
            "--to",
            "3",
        ],
    );
    assert_eq!(code, 0, "{out}");
    assert_eq!(schema(&home.join("config")), 3);
    home
}

#[test]
fn a_notifications_cancel_and_the_commands_under_the_lock_upgrade_nothing() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("downgrade");
    let home = converted(&place, "cancel");
    let state = home.join("config");
    let host = Knobs::new();
    *host.install_in_progress.lock().unwrap() = Some(Some(true));
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let outside = Recording::new();
    let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
    let toasts = twin_machine::toasts_refused(&place);
    let words = |more: &[&str]| {
        let home = text(&home);
        let mut all = vec!["--home", home.as_str(), "--quiet"];
        all.extend_from_slice(more);
        cli(&asked, &all)
    };
    let cancel = car_surface::notice_uris::cancel_uri(&Value::from(key()));
    let (cancelled, out, _) = words(&["activate", &cancel]);
    let (status, _, _) = words(&["status"]);
    let (paused, _, _) = words(&["disable"]);
    assert_eq!(
        outside.called("announce_cancelled"),
        vec![format!("announce_cancelled\t{THREAD}")],
        "exactly one notice, the cancel's: {out}"
    );
    assert_eq!(
        twin_machine::toasts_refused(&place),
        toasts + 1,
        "the notice went to Windows once"
    );
    assert_eq!(
        (cancelled, paused),
        (0, 0),
        "both work through the older watcher's store"
    );
    assert_ne!(status, 0, "a status is refused, as under an older watcher");
    assert_eq!(
        (schema(&state), upgraded(&state)),
        (3, Vec::<String>::new())
    );

    // The notice that announcement is: the cancel's, keyed by its conversation.
    let environ = |name: &str| std::env::var(name).ok();
    let windows = Vec::new;
    let clock = car_platform::localclock::Crt;
    let speech =
        car_surface::speech::Speech::new(car_words::l10n::current(&environ, &windows), &clock);
    let notice = car_surface::notifier::build_cancelled(
        &speech,
        &Value::from(THREAD),
        &Value::Array(Vec::new()),
    )
    .unwrap();
    assert_eq!(
        (notice.kind.as_str(), &notice.key),
        ("cancelled", &Value::from(THREAD))
    );
    twin_machine::nothing_else_reached(&place);
}

/// A notification's Cancel names one exact recovery (A28), over an older state too: pressed for one that has finished it
/// changes nothing, however often, and pressed for the waiting one it stops that one and leaves the conversation on.
#[test]
fn a_notifications_cancel_over_an_older_state_stops_the_one_it_names() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("downgrade");
    let (finished, waiting) = (key(), "b".repeat(64));
    let home = converted_with(&place, "exact", &|store| {
        store
            .cancel_interruption(&finished, 1_788_628_500.0, "gui")
            .unwrap();
        waits(store, &waiting, 3, 9_000.0);
    });
    let state = home.join("config");
    let host = Knobs::new();
    *host.install_in_progress.lock().unwrap() = Some(Some(true));
    let outside = Recording::new();
    let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
    let press = |key: &str| {
        let uri = car_surface::notice_uris::cancel_uri(&Value::from(key));
        cli(
            &asked,
            &["--home", &text(&home), "--quiet", "activate", &uri],
        )
    };
    let now = || {
        let store =
            car_store::LegacyStore::open(&state, &car_control::host::Probe).expect("the state");
        let counts = store.status_counts().unwrap();
        (
            counts.get("cancelled").cloned(),
            counts.get("waiting_reset").cloned(),
            store.thread_enabled(THREAD).unwrap(),
        )
    };
    let one = Some(Value::from(1));
    assert_eq!(now(), (one.clone(), one.clone(), true));
    for _ in 0..2 {
        let (code, out, _) = press(&finished);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("had already finished"), "{out}");
        assert_eq!(now(), (one.clone(), one.clone(), true));
    }
    assert!(outside.called("announce_cancelled").is_empty());
    let (code, out, _) = press(&waiting);
    assert_eq!(code, 0, "{out}");
    assert_eq!(now(), (Some(Value::from(2)), None, true));
    assert_eq!(outside.called("announce_cancelled").len(), 1);
    assert_eq!(press(&"c".repeat(64)).0, 1, "no such record");
    twin_machine::nothing_else_reached(&place);
}

/// While an older watcher holds its mutex over its older state, only what reduces automation works (E4): a switch on is
/// refused, for everything and for one conversation, on the command line and through the control layer; off is not.
#[test]
fn nothing_is_switched_on_while_an_older_watcher_owns_its_state() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("downgrade");
    let home = converted(&place, "older-watcher");
    let state = home.join("config");
    let host = Knobs::new();
    *host.install_in_progress.lock().unwrap() = Some(Some(true));
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    let control = asked.control(asked.paths(Some(&text(&home))).unwrap());
    let thread = Value::from(THREAD);
    let words = |more: &[&str]| {
        let home = text(&home);
        let mut all = vec!["--home", home.as_str(), "--quiet"];
        all.extend_from_slice(more);
        cli(&asked, &all)
    };
    let switches = || {
        let store =
            car_store::LegacyStore::open(&state, &car_control::host::Probe).expect("the state");
        (
            store.settings().unwrap().get("enabled").cloned(),
            store.thread_enabled(THREAD).unwrap(),
        )
    };
    let refused = |failure: car_control::Failure| match failure {
        car_control::Failure::Control(error) => error.code.to_string(),
        _ => "not a refusal".to_owned(),
    };
    for running in [Some(true), None] {
        *host.watcher_running.lock().unwrap() = Some(running);
        assert_eq!(words(&["disable"]).0, 0);
        assert_eq!(words(&["disable", THREAD]).0, 0);
        for more in [&["enable"][..], &["enable", THREAD]] {
            let (code, _, err) = words(more);
            assert_eq!(code, 1, "{more:?}: {err}");
            assert!(err.contains("Upgrade pending"), "{more:?}: {err}");
        }
        let code = refused(control.set_enabled(true).unwrap_err());
        assert_eq!(code, "upgrade_pending");
        let code = refused(
            control
                .set_thread_enabled(&thread, true, "gui")
                .unwrap_err(),
        );
        assert_eq!(code, "upgrade_pending");
        assert_eq!(switches(), (Some(Value::Bool(false)), false));
        control.set_enabled(false).unwrap();
        control.set_thread_enabled(&thread, false, "gui").unwrap();
    }
    // No watcher left, an installation's own hold: its setup switches through the older store.
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    assert_eq!(words(&["enable"]).0, 0);
    control.set_thread_enabled(&thread, true, "gui").unwrap();
    assert_eq!(switches(), (Some(Value::Bool(true)), true));
    assert_eq!(schema(&state), 3);
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn the_installers_own_setup_switches_through_the_older_store_and_its_watcher_upgrades() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("downgrade");
    let home = converted(&place, "setup");
    let state = home.join("config");
    let host = Knobs::new();
    *host.install_in_progress.lock().unwrap() = Some(Some(true));
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    let (enabled, out, _) = cli(&asked, &["--home", &text(&home), "--quiet", "enable"]);
    assert_eq!(enabled, 0, "{out}");
    assert_eq!(
        (schema(&state), upgraded(&state)),
        (3, Vec::<String>::new())
    );

    // An opener that does not ask for the hold upgrades under the lock, whichever legacy rule it reads by.
    for legacy in ["always", "never"] {
        let copy = place.join(format!("setup-{legacy}"));
        let _ = std::fs::remove_dir_all(&copy);
        std::fs::create_dir_all(&copy).unwrap();
        for entry in std::fs::read_dir(&state).unwrap().flatten() {
            std::fs::copy(entry.path(), copy.join(entry.file_name())).unwrap();
        }
        let opened = car_store::open::open_state(
            &copy,
            &*host,
            &OpenState {
                legacy,
                hold_while_installing: false,
                ..Default::default()
            },
        )
        .expect("it opens");
        assert!(matches!(opened, Opened::Store(_)), "{legacy}");
        drop(opened);
        assert_eq!(schema(&copy), car_store::SCHEMA_VERSION as u32, "{legacy}");
    }

    // The watcher's own open (car-watcher App::open_store: migrate, check) upgrades it under its mutex, once.
    let mut options = car_store::Options::new(Arc::new(car_control::host::Probe));
    options.migrate = true;
    options.check = true;
    let store = car_store::Store::open_with(&state, options).expect("the watcher's open");
    let settings = store.settings().unwrap();
    assert_eq!(
        settings.get("enabled"),
        Some(&Value::Bool(true)),
        "the switch made through the older store holds"
    );
    drop(store);
    assert_eq!(schema(&state), car_store::SCHEMA_VERSION as u32);
    assert_eq!(upgraded(&state).len(), 1);
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn both_the_installer_and_a_direct_conversion_require_a_readable_outgoing_ledger() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = fresh(&guards("downgrade"), "outgoing");
    let state = home.join("config");
    let host = Knobs::new();
    let here = text(&home);
    let asked = machine(
        host.clone(),
        Recording::new(),
        car_watcher::api::null,
        &[("CODEX_AUTO_RESUME_PLUGIN_HOME", &here)],
    );
    assert!(asked.paths(Some(&here)).unwrap().claim_home());
    drop(car_store::Store::open(&state, host.links()).unwrap());
    let ready = |mode: &str| {
        let mut io = car_bin::cli::Io {
            out: &mut Vec::new(),
            err: &mut Vec::new(),
            silent: false,
        };
        car_bin::roles::dispatch(
            &asked,
            &[],
            &["prepare-change".into(), mode.into()],
            &mut io,
            &mut std::io::empty(),
        )
    };
    assert_eq!(ready("wrong"), 2);
    assert_eq!(ready("older"), 0);
    assert_eq!(ready("edition"), 0);
    let folder = state.join("advanced");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("advanced.sqlite"), b"not a ledger").unwrap();
    assert_eq!(ready("older"), 1);
    assert_eq!(ready("edition"), 1);
    let (code, out, _) = cli(
        &asked,
        &[
            "--quiet",
            "--home",
            &here,
            "downgrade-state",
            "--to",
            "3",
            "--stop-watcher",
        ],
    );
    assert_eq!(code, 1);
    assert_eq!(out.trim(), "downgrade: failed");
    assert_eq!(schema(&state), 5);
}

#[path = "twin_downgrade/notice.rs"]
mod notice;

#[path = "twin_downgrade/prepare.rs"]
mod prepare;
