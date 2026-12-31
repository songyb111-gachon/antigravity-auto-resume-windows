//! Rust twins of what seat amend2 dropped from tests/test_cli.py on the Rust core (tests/tag_amendments.json class W-d;
//! DECISIONS.md "Two maintainer answers", 2026-12-01). Each tag test below hands the command line a Python object the stub
//! cannot see (a FakeWinreg read back, `App.watcher_running`, `startup.aumid_registration` / `unregister_aumid`,
//! `shortcut.uninstall`, `edition.plug`, the logging module's handlers, `compat_probes.source_checks`, `notify.show`).
//! Here car-bin's command line runs in process on tests/twin_machine's host and outside, over this process's private
//! registry, and the same behaviour is asked of it:
//!
//! * StartupTests `test_cli_install_startup_registers_once`, `test_registered_command_always_pins_the_effective_home`;
//! * UninstallSafetyTests `test_uninstall_aborts_when_watcher_state_is_unknown`,
//!   `test_an_aborted_uninstall_removes_no_registration_either`, `test_uninstall_keeps_a_notification_identity_that_is_not_ours`,
//!   `test_uninstall_removes_a_notification_identity_that_is_ours`;
//! * CliTests `test_logs_command_and_rotation_setup`, `test_the_watcher_loop_reads_only_this_tests_codex_home`,
//!   `test_a_power_stop_from_a_toast_writes_the_stop_and_raises_the_stopped_toast`.
//!
//! Not twinned, as they are not the patch's alone (docs/rust/GROUNDWORK.md "Seat amend" -> "Round 5"): CliTests
//! `test_switching_a_conversation_off_...` and UninstallSafetyTests `test_an_uninstall_that_keeps_the_state_says_which_
//! edition_it_took_away` [advanced] are port gaps, DiscoveryTests reads the seats' own CODEX_AUTO_RESUME_CODEX_EXE.

mod twin_machine;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use car_machine::json::{Map, Str, Value};
use car_policy::settings::managed::Managed;
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine, registry};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn held() -> std::sync::MutexGuard<'static, ()> {
    twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn run_value() -> Option<String> {
    car_platform::startup::current_value(&registry()).expect("the private Run key reads")
}

fn clear_registrations() {
    let registry = registry();
    let _ = car_platform::startup::uninstall(&registry);
    let _ = car_platform::startup::unregister_aumid(&registry);
    let _ = car_platform::startup::uninstall_protocol(&registry);
}

#[test]
fn install_startup_registers_once_and_always_pins_the_effective_home() {
    let _one = held();
    let place = guards("cli");
    clear_registrations();
    let home = fresh(&place, "startup");
    let standard = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(
        &standard,
        &["--quiet", "--home", &text(&home), "install", "--startup"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("login autostart       : registered\n"),
        "{out}"
    );
    let first = run_value().expect("the Run value was written");
    let (code, out, _) = cli(
        &standard,
        &["--quiet", "--home", &text(&home), "install", "--startup"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("login autostart       : already registered (unchanged)\n"),
        "{out}"
    );
    assert_eq!(
        run_value().as_deref(),
        Some(first.as_str()),
        "registered once"
    );
    // The Run key holds that one value and nothing else (the tag test: `len(fake.values) == 1`).
    assert_eq!(
        registry()
            .value_names(
                car_platform::registry::Root::CurrentUser,
                car_platform::startup::RUN_KEY
            )
            .expect("the private Run key is there"),
        vec![car_platform::startup::VALUE_NAME.to_owned()],
        "the Run key holds one value"
    );
    assert!(
        first.ends_with("\"run\"") || first.ends_with(" run"),
        "{first}"
    );

    // CODEX_AUTO_RESUME_HOME set and no --home: the Run value still carries the home the command used.
    clear_registrations();
    let pinned = fresh(&place, "envhome");
    let by_environment = machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[(car_config::paths::ENV_HOME, &text(&pinned))],
    );
    let (code, out, _) = cli(&by_environment, &["--quiet", "install", "--startup"]);
    assert_eq!(code, 0, "{out}");
    let registered = run_value().expect("the Run value was written");
    assert!(registered.contains("\"--home\""), "{registered}");
    let resolved = std::fs::canonicalize(&pinned).unwrap();
    let resolved = text(&resolved);
    let resolved = resolved.trim_start_matches(r"\\?\");
    assert!(
        registered.to_lowercase().contains(&resolved.to_lowercase()),
        "{registered} names {resolved}"
    );
    clear_registrations();
    twin_machine::nothing_else_reached(&place);
}

/// An installation of the twin's own: state, the Run value, the notification identity (its icon in the home, so ours),
/// the Start Menu entry and the protocol handler.
fn installed(place: &Path, name: &str) -> PathBuf {
    clear_registrations();
    let home = fresh(place, name);
    std::fs::write(home.join("codex-auto-resume.ico"), b"\0\0\x01\0").unwrap();
    let standard = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(
        &standard,
        &["--quiet", "--home", &text(&home), "install", "--startup"],
    );
    assert_eq!(code, 0, "{out}");
    assert!(home.join("config").join("state.sqlite").is_file());
    home
}

#[test]
fn an_uninstall_aborts_on_an_unknown_or_running_watcher_and_removes_no_registration() {
    let _one = held();
    let place = guards("cli");
    let home = installed(&place, "aborted");
    let registry = registry();
    let before = (
        run_value(),
        car_platform::startup::protocol_value(&registry).unwrap(),
        car_platform::startup::aumid_registration(&registry).unwrap(),
    );
    assert!(
        before.0.is_some() && before.1.is_some() && before.2.is_some(),
        "{before:?}"
    );
    for (answer, label) in [(None, "unknown"), (Some(true), "running")] {
        let host = Knobs::new();
        *host.watcher_running.lock().unwrap() = Some(answer);
        let outside = Recording::new();
        let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
        let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "uninstall"]);
        assert_eq!(code, 1, "{label}: {out}");
        assert!(out.contains("uninstall aborted"), "{label}: {out}");
        assert!(
            home.join("config").join("state.sqlite").is_file(),
            "state must survive an aborted uninstall ({label})"
        );
        for call in [
            "unregister_aumid",
            "shortcut_uninstall",
            "uninstall_protocol",
            "desktop_uninstall",
            "addremove_unregister",
        ] {
            assert!(
                outside.called(call).is_empty(),
                "{label}: {call} was called"
            );
        }
        let after = (
            run_value(),
            car_platform::startup::protocol_value(&registry).unwrap(),
            car_platform::startup::aumid_registration(&registry).unwrap(),
        );
        assert_eq!(after, before, "{label}: a registration went");
    }
    // A watcher really holding its mutex (no knob), on a thread of its own as a watcher process would: the same.
    // Its state folder as a watcher spells it: the home resolved (`Path.resolve()` in v0.6.26, the long spelling the
    // command line also names its mutex from), never TEMP's 8.3 one such as a runner's RUNNER~1.
    let long = std::fs::canonicalize(&home).unwrap();
    let long = long.to_string_lossy();
    let state = text(&Path::new(long.strip_prefix(r"\\?\").unwrap_or(&long)).join("config"));
    let (entered, release) = (
        std::sync::mpsc::channel::<()>(),
        std::sync::mpsc::channel::<()>(),
    );
    let (tell_entered, wait_entered) = entered;
    let (tell_release, wait_release) = release;
    let holder = std::thread::spawn(move || {
        let mut mutex = car_platform::sync::Mutex::new(&state, 0.0).unwrap();
        mutex.enter().expect("the watcher's mutex is free");
        tell_entered.send(()).unwrap();
        let _ = wait_release.recv();
        mutex.exit();
    });
    wait_entered.recv().unwrap();
    let outside = Recording::new();
    let asked = machine(Knobs::new(), outside.clone(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "uninstall"]);
    tell_release.send(()).unwrap();
    holder.join().unwrap();
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("a watcher is still running"), "{out}");
    assert!(outside.called("unregister_aumid").is_empty());
    assert_eq!(run_value(), before.0);
    clear_registrations();
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn the_notification_identity_and_start_menu_entry_go_only_when_they_are_ours() {
    let _one = held();
    let place = guards("cli");
    let registry = registry();

    // Another installation's identity (its icon elsewhere): kept, and the Start Menu entry with it.
    let home = installed(&place, "theirs");
    let elsewhere = place.join("other-install").join("codex-auto-resume.ico");
    car_platform::startup::register_aumid(&registry, Some(&elsewhere)).unwrap();
    let host = Knobs::new();
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let outside = Recording::new();
    let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "uninstall"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("different installation"), "{out}");
    assert!(outside.called("unregister_aumid").is_empty(), "{out}");
    assert!(outside.called("shortcut_uninstall").is_empty(), "{out}");
    assert!(
        car_platform::startup::aumid_registration(&registry)
            .unwrap()
            .is_some(),
        "another's identity was removed"
    );

    // Ours (its icon in this home): both removed, once.
    let home = installed(&place, "ours");
    let host = Knobs::new();
    *host.watcher_running.lock().unwrap() = Some(Some(false));
    let outside = Recording::new();
    let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "uninstall"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(outside.called("unregister_aumid").len(), 1, "{out}");
    assert_eq!(outside.called("shortcut_uninstall").len(), 1, "{out}");
    assert!(
        car_platform::startup::aumid_registration(&registry)
            .unwrap()
            .is_none(),
        "{out}"
    );
    clear_registrations();
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn the_command_lines_log_is_the_rotating_one() {
    let _one = held();
    let place = guards("cli");
    let home = fresh(&place, "logs");
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let at = |words: &[&str]| {
        let mut all = vec!["--quiet", "--home"];
        let home = text(&home);
        all.push(&home);
        all.extend_from_slice(words);
        cli(&asked, &all)
    };
    at(&["enable"]);
    at(&["disable"]);
    let (code, out, _) = at(&["logs", "-n", "5"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("kill switch"), "{out}");

    // RotatingFileHandler(maxBytes=1_000_000, backupCount=5): a line that would reach the cap rolls the files down.
    let log = home.join("logs").join("auto-resume.log");
    let backup = |n: u32| home.join("logs").join(format!("auto-resume.log.{n}"));
    for n in 1..=5 {
        std::fs::write(backup(n), format!("backup {n}\n")).unwrap();
    }
    let full = "x".repeat(car_config::logbook::MAX_BYTES as usize - 20);
    std::fs::write(&log, &full).unwrap();
    let (code, out, _) = at(&["enable"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(
        std::fs::read_to_string(backup(1)).unwrap(),
        full,
        "the full log is .1 now"
    );
    for n in 2..=5 {
        assert_eq!(
            std::fs::read_to_string(backup(n)).unwrap(),
            format!("backup {}\n", n - 1),
            "each backup moved down one"
        );
    }
    assert!(!backup(6).exists(), "five backups at most");
    let fresh_log = std::fs::read_to_string(&log).unwrap();
    assert!(
        fresh_log.len() < 1000 && fresh_log.contains("auto-resume enabled by user"),
        "{fresh_log}"
    );
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn the_watcher_loop_reads_the_codex_home_it_is_given() {
    let _one = held();
    let place = guards("cli");
    // This process's CODEX_HOME (twin_machine::guards) is planted with a sessions folder; the profile's own
    // `.codex`, the default a mistake would read, does not exist (USERPROFILE is the scratch folder).
    let codex = place.join("codex");
    std::fs::create_dir_all(codex.join("sessions")).unwrap();
    assert!(!place.join(".codex").exists());
    let home = fresh(&place, "loop");
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "enable"]);
    assert_eq!(code, 0, "{out}");
    let (code, _, _) = cli(
        &asked,
        &["--quiet", "--home", &text(&home), "run", "--once"],
    );
    assert_eq!(code, 1, "no engine: run --once fails closed");
    let report = std::fs::read_to_string(home.join("config").join("compatibility.json"))
        .expect("the loop evaluated compatibility (its report)");
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    let checks = &report["checks"];
    assert_eq!(
        checks["sessions_directory"], "PASS",
        "the planted home's sessions folder was read: {checks}"
    );
    assert_ne!(checks["state_schema"], serde_json::Value::Null, "{checks}");
    twin_machine::nothing_else_reached(&place);
}

fn power_file(home: &Path) -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(home.join("config").join("power-action.json")).unwrap(),
    )
    .unwrap()
}

fn pending_record(home: &Path, host: &Knobs) {
    use car_store::open::Windows;
    let mut row = Map::new();
    let mut put = |name: &str, value: Value| {
        row.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put(
        "turn_id",
        Value::from("0a1b2c3d-0002-7000-8000-000000000002"),
    );
    put("completed_at", Value::Float(1_788_628_349.0));
    put("started_at", Value::Float(1_788_627_820.0));
    put("ordinal", Value::from(1));
    put("interruption_id", Value::from("a".repeat(64)));
    put("reset_at", Value::Float(1_788_645_827.0));
    put("limit_type", Value::from("codex:primary_hint"));
    put("uncertain", Value::Bool(true));
    let store = car_store::Store::open(&home.join("config"), host.links()).expect("the state");
    assert!(
        store
            .register(
                &row,
                1_788_628_400.0,
                &car_store::records::Register::default()
            )
            .unwrap()
    );
}

fn record_state(home: &Path, host: &Knobs) -> Value {
    use car_store::open::Windows;
    let store = car_store::Store::open(&home.join("config"), host.links()).expect("the state");
    let record = store.get(&"a".repeat(64)).unwrap().expect("the record");
    record.get("state").cloned().unwrap_or(Value::Null)
}

#[test]
fn a_power_stop_from_a_toast_writes_the_stop_and_raises_the_stopped_toast() {
    let _one = held();
    let place = guards("cli");
    let home = fresh(&place, "power");
    let host = Knobs::new();
    let outside = Recording::new();
    let asked = machine(host.clone(), outside.clone(), car_watcher::api::null, &[]);
    let (code, out, _) = cli(&asked, &["--quiet", "--home", &text(&home), "disable"]);
    assert_eq!(code, 0, "{out}");
    pending_record(&home, &host);
    let pending = record_state(&home, &host);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let nonce = "0123456789abcdef";
    let armed = serde_json::json!({"format": "codex-auto-resume/power-action/1", "armed": {
        "nonce": nonce, "action": "shut_down", "after": "any_end", "repeat": "always", "grace_seconds": 300,
        "armed_at": now - 60.0, "since": now - 60.0, "carried": [], "stop_at": null}, "shown": null, "last": null});
    std::fs::write(
        home.join("config").join("power-action.json"),
        armed.to_string(),
    )
    .unwrap();
    let toasts = twin_machine::toasts_refused(&place);

    // A nonce of a batch that is over, and one that is not a nonce: nothing changes, nothing is raised.
    for uri in [
        car_surface::notice_uris::power_stop_uri(&Value::from("f".repeat(16))),
        format!("codex-auto-resume:power-stop?n={}", nonce.to_uppercase()),
    ] {
        let (code, out, _) = cli(
            &asked,
            &["--quiet", "--home", &text(&home), "activate", &uri],
        );
        assert_eq!(code, 1, "{uri}: {out}");
        assert_eq!(
            power_file(&home)["armed"]["stop_at"],
            serde_json::Value::Null,
            "{uri}"
        );
    }
    assert_eq!(
        twin_machine::toasts_refused(&place),
        toasts,
        "a refused URI raised a toast"
    );

    // The batch's own: the stop is written for the watcher, and one toast is raised (refused here by the guard).
    let uri = car_surface::notice_uris::power_stop_uri(&Value::from(nonce));
    let (code, out, _) = cli(
        &asked,
        &["--quiet", "--home", &text(&home), "activate", &uri],
    );
    assert_eq!(code, 0, "{out}");
    assert!(
        power_file(&home)["armed"]["stop_at"].is_f64(),
        "{}",
        power_file(&home)
    );
    assert_eq!(
        twin_machine::toasts_refused(&place),
        toasts + 1,
        "exactly one toast"
    );
    assert_eq!(record_state(&home, &host), pending, "nothing was cancelled");
    let log = std::fs::read_to_string(home.join("logs").join("auto-resume.log")).unwrap();
    assert!(
        log.contains("power action stopped from a notification"),
        "{log}"
    );
    assert!(log.contains("named a batch that is over"), "{log}");
    assert!(!log.contains(nonce), "{log}");

    // What that one toast says: the notice notifier.activate hands to the announcer is the stopped one, in the
    // interface language (`notify.l10n.message("toast_power_stopped")`).
    let control = asked.control(asked.paths(Some(&text(&home))).unwrap());
    std::fs::write(
        home.join("config").join("power-action.json"),
        armed.to_string(),
    )
    .unwrap();
    let raised: Mutex<Vec<car_surface::notifier::Notice>> = Mutex::new(Vec::new());
    let announce =
        |notice: car_surface::notifier::Notice| -> Result<(), car_surface::seam::Raised> {
            raised.lock().unwrap().push(notice);
            Ok(())
        };
    let environ = |name: &str| std::env::var(name).ok();
    let windows = Vec::new;
    let locale = car_words::l10n::current(&environ, &windows);
    let clock = car_platform::localclock::Crt;
    let speech = car_surface::speech::Speech::new(locale, &clock);
    let buttons = car_watcher::surface::CardButtons(&control);
    let with = car_surface::notifier::Activation {
        control: Some(&buttons),
        open_dashboard: None,
        announce: Some(&announce),
        log: None,
        open_link: None,
        stay: Value::Array(Vec::new()),
        open_chat: None,
    };
    let word = car_surface::notifier::activate(&speech, &Value::from(uri.as_str()), &with).unwrap();
    assert_eq!(word, "stopped");
    // Card, then history. Success is idempotent, the announcement is not repeated.
    let history = || {
        cli(
            &asked,
            &["--quiet", "--home", &text(&home), "activate", &uri],
        )
        .0
    };
    let before = twin_machine::toasts_refused(&place);
    assert_eq!(history(), 0);
    assert_eq!(twin_machine::toasts_refused(&place), before);
    // History, then card, on another countdown.
    std::fs::write(home.join("config/power-action.json"), armed.to_string()).unwrap();
    assert_eq!(history(), 0);
    assert_eq!(twin_machine::toasts_refused(&place), before + 1);
    assert_eq!(
        car_surface::notifier::activate(&speech, &Value::from(uri.as_str()), &with).unwrap(),
        "stopped"
    );
    let raised = raised.into_inner().unwrap();
    assert_eq!(raised.len(), 1);
    let expected = speech.message("toast_power_stopped").unwrap();
    assert_eq!(raised[0].title, Value::from(expected.as_str()));
    assert_eq!(record_state(&home, &host), pending, "nothing was cancelled");
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn unreadable_policy_does_not_enable_recovery_or_prevent_a_pause() {
    let _one = held();
    let place = guards("cli");
    let home = fresh(&place, "unreadable");
    let standard = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    std::fs::create_dir_all(home.join("config")).unwrap();
    std::fs::write(home.join("config/settings.json"), "{").unwrap();
    let run = |command: &str| cli(&standard, &["--quiet", "--home", &text(&home), command]);
    assert_ne!(run("enable").0, 0);
    assert_eq!(run("disable").0, 0);
    // An update runs `install` alone over what is there: a damaged file must not leave it half done.
    assert_eq!(run("install").0, 0);
    assert_eq!(
        std::fs::read(home.join("config/settings.json")).unwrap(),
        b"{",
        "the damaged file is the person's to mend, not ours to replace"
    );
}

/// An `enable` that is refused changes nothing: the lookback it carried is every conversation's, and stays.
#[test]
fn an_enable_that_is_refused_leaves_the_lookback() {
    let _one = held();
    let place = guards("cli");
    let home = fresh(&place, "lookback");
    let host = Knobs::new();
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    let at = |words: &[&str]| {
        let home = text(&home);
        let mut all = vec!["--quiet", "--home", &home];
        all.extend_from_slice(words);
        cli(&asked, &all)
    };
    assert_eq!(at(&["enable", "--lookback-hours", "2"]).0, 0);
    let file = home.join("config").join("settings.json");
    let stored = std::fs::read(&file).unwrap();
    let (code, _, err) = at(&["enable", "not-a-thread", "--lookback-hours", "3"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), stored, "{err}");
    // A state that does not open.
    let state = home.join("config").join("state.sqlite");
    let whole = std::fs::read(&state).unwrap();
    std::fs::write(&state, b"not a database".repeat(40)).unwrap();
    let (code, _, err) = at(&["enable", THREAD, "--lookback-hours", "3"]);
    assert_eq!(code, 1, "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), stored, "{err}");
    std::fs::write(&state, whole).unwrap();
    assert_eq!(at(&["enable", THREAD, "--lookback-hours", "3"]).0, 0);
    assert_ne!(std::fs::read(&file).unwrap(), stored);
}

/// An administrator's DisableAutoResume holds recovery off whatever the stored switch says, and `status` and `install`
/// say so, as the window and the panel do.
#[test]
fn recovery_an_administrator_holds_off_is_not_said_to_be_enabled() {
    let _one = held();
    let place = guards("cli");
    clear_registrations();
    let home = fresh(&place, "managed");
    let host = Knobs::new();
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    let at = |word: &str| cli(&asked, &["--quiet", "--home", &text(&home), word]);
    assert_eq!(at("enable").0, 0);
    let (_, status, _) = at("status");
    assert!(status.contains("auto-resume      : ENABLED"), "{status}");
    assert!(at("install").1.contains("auto-resume is enabled"));
    *host.managed.lock().unwrap() = Some(Managed {
        disable_auto_resume: true,
        ..Managed::default()
    });
    let (_, status, _) = at("status");
    assert!(status.contains("auto-resume      : disabled"), "{status}");
    assert!(!status.contains("enabled since"), "{status}");
    assert!(at("install").1.contains("auto-resume is disabled"));
    clear_registrations();
}

#[test]
fn busy_notification_buttons_raise_one_retry_each() {
    use std::os::windows::fs::OpenOptionsExt;
    let _one = held();
    let place = guards("cli");
    let home = fresh(&place, "busy-notices");
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let home_name = text(&home);
    assert_eq!(
        cli(&asked, &["--quiet", "--home", &home_name, "disable"]).0,
        0
    );
    let cancel = car_surface::notice_uris::cancel_uri(&Value::from("a".repeat(64)));
    let stop = car_surface::notice_uris::power_stop_uri(&Value::from("0123456789abcdef"));
    let before = twin_machine::toasts_refused(&place);
    let mut counts = Vec::new();
    for (file, uri) in [("power-action.json", stop), ("state.sqlite", cancel)] {
        let path = home.join("config").join(file);
        let _busy = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(path)
            .unwrap();
        assert_eq!(
            cli(&asked, &["--quiet", "--home", &home_name, "activate", &uri]).0,
            1
        );
        counts.push(twin_machine::toasts_refused(&place) - before);
    }
    assert_eq!(counts, [1, 2]);
}

#[test]
fn notification_history_reports_a_request_after_submission() {
    use car_store::open::Windows;
    let _one = held();
    let place = guards("cli");
    let host = Knobs::new();
    let asked = machine(host.clone(), Recording::new(), car_watcher::api::null, &[]);
    for state in ["waiting_reset", "queued", "turn_started"] {
        let home = fresh(&place, state);
        let name = text(&home);
        assert_eq!(cli(&asked, &["--quiet", "--home", &name, "disable"]).0, 0);
        pending_record(&home, &host);
        let id = "a".repeat(64);
        let sent = state != "waiting_reset";
        if sent {
            let store = car_store::Store::open(&home.join("config"), host.links()).unwrap();
            store.set_enabled(true, 1788645828.).unwrap();
            assert!(
                store
                    .reserve(&id, 1788645828., &Default::default())
                    .unwrap()
            );
            store
                .update(
                    &id,
                    &Map::from([
                        ("state".into(), state.into()),
                        (
                            "recovery_turn_id".into(),
                            if state == "turn_started" {
                                "0a1b2c3d-0003-7000-8000-000000000003".into()
                            } else {
                                Value::Null
                            },
                        ),
                        ("submitted_at".into(), Value::Float(1788645828.)),
                    ]),
                    &Default::default(),
                )
                .unwrap();
        }
        let uri = car_surface::notice_uris::cancel_uri(&id.into());
        let before = twin_machine::toasts_refused(&place);
        let (code, out, _) = cli(&asked, &["--home", &name, "activate", &uri]);
        assert_eq!(code, 0);
        assert_eq!(
            out.contains("cancellation requested"),
            sent,
            "{state}: {out}"
        );
        assert_eq!(twin_machine::toasts_refused(&place), before + 1);
        assert_eq!(
            record_state(&home, &host),
            Value::from(if sent { state } else { "cancelled" })
        );
    }
}
