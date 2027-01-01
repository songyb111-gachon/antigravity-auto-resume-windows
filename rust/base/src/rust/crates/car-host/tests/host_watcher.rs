//! The six exports over a real watcher, as the C# host drives them (P6-DESIGN 1.2, 1.5), on a scratch home: start,
//! the `surfaces` event with the catalog's locale and letters, a snapshot carrying the popup's view and the icon's
//! three answers, the in-process bridge, a popup call and a seen failure through `car_post_action`, a second start
//! refused, the stop, `close` and `ended` last.

mod common;

use std::os::windows::process::CommandExt;

use car_machine::json::Value;
use common::*;

const GUARD_CHILD: &str = "CAR_HOST_POWER_GUARD_CHILD";
const GUARD_TEST: &str = "this_harness_refuses_every_power_action";

/// REVIEW-std F3: the harness's own setup holds the power-action guard, whatever the runner's environment says. Asked
/// of the guard's own query (`powerdown::refuses`); no power action is armed or taken. The check runs in a child of
/// this test binary with the variable removed, so neither the outer runner nor the other test of this file sets it.
#[test]
fn this_harness_refuses_every_power_action() {
    if std::env::var_os(GUARD_CHILD).is_some() {
        assert!(
            !car_platform::powerdown::refuses(),
            "the child starts unguarded"
        );
        let _scratch = scratch("guard", None);
        assert!(
            car_platform::powerdown::refuses(),
            "the harness set no power-action guard"
        );
        assert!(std::env::var_os(car_platform::powerdown::NO_POWER_ACTION).is_some());
        return;
    }
    let done = std::process::Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", GUARD_TEST, "--test-threads=1", "--quiet"])
        .env(GUARD_CHILD, "1")
        .env_remove(car_platform::powerdown::NO_POWER_ACTION)
        .creation_flags(car_platform::spawn::CREATE_NO_WINDOW)
        .output()
        .expect("the child test");
    assert!(
        done.status.success(),
        "{}{}",
        String::from_utf8_lossy(&done.stdout),
        String::from_utf8_lossy(&done.stderr)
    );
}

#[test]
fn the_exports_drive_one_watcher_from_start_to_ended() {
    let scratch = scratch("watcher", None);
    assert!(car_platform::powerdown::refuses());
    let home = scratch.home.clone();
    assert_eq!(
        start(&start_request(&home)),
        r#"{"abi": 1, "ok": true}"#,
        "the watcher starts"
    );
    assert_eq!(
        start(&start_request(&home)),
        r#"{"abi": 1, "ok": false, "error": "bad_request"}"#,
        "one process hosts one watcher"
    );
    let seen = pump(
        |seen| seen.iter().any(|event| kind(event) == "snapshot"),
        60,
    );
    let surfaces = seen.first().expect("an event");
    assert_eq!(kind(surfaces), "surfaces", "{seen:?}");
    assert_eq!(
        keys(surfaces),
        [
            "kind", "icon", "strings", "settings", "edition", "demo", "locale", "letters"
        ]
    );
    // The catalog this PC's `system` choice speaks: Windows' preferred UI language first (car-platform `languages`, as
    // v0.6.26's l10n), the scratch environment's LANG (en_US) only where Windows gives none.
    let expected = car_watcher::surface::catalog();
    assert_eq!(text(surfaces, "locale"), expected.locale);
    assert_eq!(
        text(surfaces, "letters"),
        car_watcher::surface::letters_of(&expected.locale)
    );
    assert_eq!(text(surfaces, "edition"), "standard");
    let snapshot = seen.last().expect("a snapshot");
    assert_eq!(keys(snapshot), ["kind", "snapshot", "popup"]);
    let tray = get(snapshot, "snapshot");
    for key in [
        "failure_unseen",
        "unconfirmed_unseen",
        "power_armed",
        "blocked",
    ] {
        assert!(keys(tray).contains(&key.to_owned()), "{key}: {tray:?}");
    }
    assert_eq!(get(tray, "failure_unseen"), &Value::Bool(false));
    assert_eq!(get(tray, "power_armed"), &Value::Null);
    let popup = get(snapshot, "popup");
    assert_eq!(keys(popup), ["view", "menus", "read", "attention"]);
    assert_eq!(get(popup, "read"), &Value::Bool(true));
    assert!(matches!(get(popup, "view"), Value::Object(_)), "{popup:?}");

    // The in-process bridge answers as `bridge serve` does.
    let reply = bridge(r#"{"id": 7, "command": "get_status"}"#);
    assert!(reply.starts_with(r#"{"id": 7, "reply": "#), "{reply}");

    // A popup call and a seen failure, each followed at once by a snapshot.
    let answer = post(r#"{"action": "popup", "call": "set_enabled", "args": [false]}"#);
    assert_eq!(get(&answer, "ok"), &Value::Bool(true), "{answer:?}");
    // Off stays off: a text is neither true nor false.
    for request in [
        r#"{"action": "toggle", "paused": "false"}"#,
        r#"{"action": "popup", "call": "set_enabled", "args": ["false"]}"#,
    ] {
        assert_eq!(text(&post(request), "error"), "bad_request", "{request}");
    }
    let answer = post(r#"{"action": "failure_seen"}"#);
    assert_eq!(get(&answer, "ok"), &Value::Bool(true), "{answer:?}");
    let after = pump(
        |seen| {
            seen.iter()
                .filter(|event| kind(event) == "snapshot")
                .count()
                >= 2
        },
        30,
    );
    let first = after
        .iter()
        .find(|event| kind(event) == "snapshot")
        .expect("a snapshot after the click");
    assert_eq!(
        get(get(get(first, "popup"), "view"), "paused"),
        &Value::Bool(true),
        "the click's outcome is drawn: {first:?}"
    );
    // `open_chat`: a value that is not a conversation's UUID is refused before anything is started; a UUID with no
    // Dashboard beside this scratch home starts nothing either; the card stack attaches and detaches, and
    // `notice_complete` of an id the core never gave ends nothing.
    let answer = post(r#"{"action": "open_chat", "thread": "t"}"#);
    // the ValueError's class, as the reference's perform answers ("failed", type(exc).__name__)
    assert_eq!(text(&answer, "error"), "ValueError");
    let answer =
        post(r#"{"action": "open_chat", "thread": "123e4567-e89b-12d3-a456-426614174000"}"#);
    assert_eq!(get(&answer, "ok"), &Value::Bool(false));
    assert_eq!(get(&answer, "error"), &Value::Null);
    let answer = post(r#"{"action": "open_dashboard", "page": "nowhere"}"#);
    assert_eq!(text(&answer, "error"), "ValueError");
    assert_eq!(
        get(&post(r#"{"action": "cards_attached"}"#), "ok"),
        &Value::Bool(true)
    );
    let answer = post(r#"{"action": "notice_complete", "id": 1, "shown": true}"#);
    assert_eq!(get(&answer, "ok"), &Value::Bool(false));
    assert_eq!(get(&answer, "error"), &Value::Null);
    assert_eq!(
        get(&post(r#"{"action": "cards_detached"}"#), "ok"),
        &Value::Bool(true)
    );

    // The stop: close, then ended last.
    // SAFETY: no argument.
    assert_eq!(car_core::car_stop(), 0);
    let end = pump(|seen| seen.iter().any(|event| kind(event) == "ended"), 60);
    let names: Vec<String> = end.iter().map(kind).collect();
    assert!(names.contains(&"close".to_owned()), "{names:?}");
    assert_eq!(names.last().map(String::as_str), Some("ended"), "{names:?}");
    assert_eq!(
        get(end.last().expect("ended"), "exit_code"),
        &Value::from(0)
    );
    assert!(next_event(50).is_none(), "nothing after ended");
    let log = log(&home);
    assert!(log.contains("watcher started (pid"), "{log}");
    // The engine join: the product's maker reached discovery, which refused the named codex.exe that is not there.
    assert!(
        log.contains(&format!(
            "{} failed (ConfigError)",
            car_watcher::watchloop::log::LOG_ADAPTER
        )),
        "{log}"
    );
    assert!(!log.contains("EngineNotJoined"), "{log}");
    assert!(log.contains("stop requested; watcher exiting"), "{log}");
}
