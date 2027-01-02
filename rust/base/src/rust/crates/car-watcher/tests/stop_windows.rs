//! REVRACE F1: the host's one stop (`car_stop`, HostPump's moved-aside image) ends the watcher whenever it comes - while
//! the launcher waits, after the watcher's state is known but before its stop event exists, after that event was made
//! but before the watcher's reset of it, and once the watcher runs. The real launcher and watcher (`Watcher::start`) on
//! scratch homes, as tests/watcher_api.rs runs them: every home variable points at the scratch folder, so the mutex
//! and the events are named from the test's own state folders and its Codex home lock is the test's own; nothing of
//! the real installation, CODEX_HOME or registry is touched. No window is made: the icon's two waits are answered here.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use car_machine::json::{Map, Value};
use car_watcher::api::{Act, Watcher};

const ENDS_WITHIN: Duration = Duration::from_secs(30);

fn scratch() -> PathBuf {
    // SAFETY: this binary's one test sets the environment, before any watcher starts.
    unsafe { std::env::set_var(car_platform::powerdown::NO_POWER_ACTION, "1") };
    car_platform::powerdown::refuse_power_actions();
    let base = std::env::temp_dir().join(format!("car-stop-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("codex")).expect("scratch");
    // SAFETY: as above; nothing else reads the environment while it is set.
    unsafe {
        for name in ["USERPROFILE", "HOME", "LOCALAPPDATA", "APPDATA"] {
            std::env::set_var(name, &base);
        }
        std::env::set_var("CODEX_HOME", base.join("codex"));
        std::env::set_var(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1");
        std::env::remove_var("CODEX_AUTO_RESUME_HOME");
        std::env::remove_var("CODEX_AUTO_RESUME_RELAUNCHED");
        std::env::remove_var("CODEX_AUTO_RESUME_AFTER_STOP");
    }
    base
}

fn host_image(home: &Path) -> PathBuf {
    home.join("app").join("bin").join("CodexAutoResume.exe")
}

fn start(home: &Path) -> Watcher {
    std::fs::create_dir_all(home.join("app").join("bin")).expect("home");
    std::fs::write(host_image(home), b"").expect("host");
    let named = car_machine::json::to_string(
        &Value::from(home.to_string_lossy().as_ref()),
        &car_machine::json::Options::new(),
    )
    .expect("text");
    std::fs::write(home.join("runtime.json"), format!("{{\"home\": {named}}}")).expect("runtime");
    let mut request = Map::new();
    request.insert(
        "argv".into(),
        Value::Array(vec![
            Value::from("--home"),
            Value::from(home.to_string_lossy().as_ref()),
            Value::from("run"),
        ]),
    );
    request.insert(
        "image".into(),
        Value::from(host_image(home).to_string_lossy().as_ref()),
    );
    Watcher::start(
        &Value::Object(request),
        car_watcher::api::null,
        &home.join("app").to_string_lossy(),
    )
    .expect("started")
}

fn state_dir(home: &Path) -> String {
    car_watcher::app::paths(
        Some(&home.to_string_lossy()),
        &home.join("app").to_string_lossy(),
    )
    .expect("paths")
    .state_dir
}

fn kind(event: &Value) -> String {
    match event {
        Value::Object(map) => match map.get("kind") {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn exit_code(event: &Value) -> Option<i64> {
    match event {
        Value::Object(map) => match map.get("exit_code") {
            Some(Value::Int(code)) => code.as_i64(),
            _ => None,
        },
        _ => None,
    }
}

/// The host's side until `ended`, while `act` does what the test does at each pull (once it says true, it is not asked
/// again): the ended code, or None where the watcher ran on past ENDS_WITHIN.
fn pump(watcher: &Watcher, mut act: impl FnMut(&Watcher) -> bool) -> Option<i64> {
    let until = Instant::now() + ENDS_WITHIN;
    let mut done = false;
    while Instant::now() < until {
        if !done {
            done = act(watcher);
        }
        let Some(event) = watcher.next_event(Duration::from_millis(50)) else {
            continue;
        };
        match kind(&event).as_str() {
            "surfaces" => {
                watcher.act(Act::TrayStarted(&Map::new()));
            }
            "close" => {
                watcher.act(Act::Closed);
            }
            "ended" => {
                watcher.join();
                return exit_code(&event);
            }
            _ => {}
        }
    }
    None
}

/// The stop asked at once.
fn stop_now(watcher: &Watcher) -> bool {
    watcher.stop();
    true
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The watcher's state folder appears (App made: its state is known) while the test holds the watcher's mutex, so
/// the watcher waits in `enter_mutex`'s retry with no stop event made yet. `before_reset` also makes that stop event
/// here first and signals it - the host's signal landing between the watcher's CreateEvent and its reset. The stop is
/// asked, then the mutex let go. A watcher that came to its second try before the mutex was let go ends busy (3): the
/// window was missed, and the round is run again.
fn stop_before_enter(base: &Path, name: &str, before_reset: bool) {
    for round in 0..5 {
        let home = base.join(format!("{name}-{round}"));
        let state = state_dir(&home);
        let mut mutex = car_platform::sync::Mutex::new(&state, 0.0).expect("mutex");
        mutex.enter().expect("the test holds the watcher's mutex");
        let watcher = start(&home);
        let mut held = Some(mutex);
        let mut early = None;
        let code = pump(&watcher, |watcher| {
            if !Path::new(&state).is_dir() {
                return false;
            }
            if before_reset {
                let mut stop = car_platform::sync::StopEvent::new(&state).expect("stop event");
                stop.enter().expect("made");
                assert!(stop.signal());
                early = Some(stop);
            }
            watcher.stop();
            if let Some(mut mutex) = held.take() {
                mutex.exit();
            }
            true
        });
        drop(early);
        if code == Some(i64::from(car_watcher::watchloop::EXIT_BUSY)) {
            continue;
        }
        assert_eq!(
            code,
            Some(0),
            "{name}: the stop was lost; log: {}",
            read(home.join("logs").join("auto-resume.log"))
        );
        return;
    }
    panic!("{name}: every round missed the window");
}

#[test]
fn a_stop_ends_the_watcher_whenever_the_host_asks_it() {
    if !car_config::names::IS_CODEX {
        assert!(matches!(
            Watcher::start(&Value::Null, car_watcher::api::null, ""),
            Err(car_watcher::api::Refused::WrongProduct)
        ));
        return;
    }
    let base = scratch();

    // 1. Before run_watcher: the launcher sits in the relaunch mark's 2 s wait; the stop ends it, and no watcher runs.
    let home = base.join("before-run");
    // SAFETY: as in `scratch`.
    unsafe { std::env::set_var("CODEX_AUTO_RESUME_RELAUNCHED", "1") };
    let watcher = start(&home);
    let asked_at = Instant::now();
    let code = pump(&watcher, stop_now);
    unsafe { std::env::remove_var("CODEX_AUTO_RESUME_RELAUNCHED") };
    assert_eq!(code, Some(0), "before run_watcher: the stop was lost");
    assert!(
        asked_at.elapsed() < Duration::from_millis(1500),
        "the launcher's wait did not end at the stop"
    );
    let launched = read(home.join("logs").join("launcher.log"));
    assert!(
        launched.contains(car_watcher::launcher::STOPPED_BEFORE_START),
        "{launched}"
    );
    assert!(
        !read(home.join("logs").join("auto-resume.log")).contains("watcher started (pid"),
        "a watcher ran after the stop"
    );

    // 2. The watcher's state known, its stop event not made yet.
    stop_before_enter(&base, "before-event", false);

    // 3. The stop event made, its reset not done yet (a signal there is cleared by `enter`).
    stop_before_enter(&base, "before-reset", true);

    // 4. Once the watcher runs: the stop event signalled, as before.
    let home = base.join("running");
    let watcher = start(&home);
    let log = home.join("logs").join("auto-resume.log");
    let code = pump(&watcher, |watcher| {
        read(log.clone()).contains("watcher started (pid") && stop_now(watcher)
    });
    assert_eq!(code, Some(0), "a running watcher's stop was lost");
    assert!(read(log).contains("stop requested; watcher exiting"));

    let _ = std::fs::remove_dir_all(&base);
}
