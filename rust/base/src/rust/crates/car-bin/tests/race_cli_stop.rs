//! Seat stopfix (plans/v0627-rust/REVIEW-b6.md, finding 1; REVRACE inherited 3 beyond Stop watcher): a watcher in its
//! first moments holds its mutex before it makes its stop event (car-watcher `watchloop::run`: `enter_mutex`, then
//! `with_stop`'s `enter_stop`), so a stop asked then finds no event to open. Seat auditbugs had Stop watcher ask again
//! while the mutex is held; the command line's three stops signalled once: `stop` (an update's stop of the old watcher
//! through it) said "no running watcher found", `uninstall` said "a watcher is still running" and removed nothing, and
//! `downgrade-state --stop-watcher` waited for a mutex the watcher kept - and the watcher never got the stop. All three
//! now ask through car-control's `StopAsking`.
//!
//! The watcher here is a thread of this test with the real mutex and stop event of a scratch home's state folder: it
//! takes the mutex, makes its stop event a moment later, and waits for a stop. Nothing outside the scratch place is
//! named (twin_machine's guards).

mod twin_machine;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use twin_machine::{Knobs, Recording, cli, fresh, guards, machine};

/// How long the stand-in watcher waits for a stop once its event is made: past every wait the commands make before
/// they answer, so a stop that never came is seen as one.
const WAITS_FOR_A_STOP: f64 = 8.0;

/// A scratch home, spelled as the command line spells it (the names of the mutex and the event come from it).
fn home(name: &str) -> String {
    let place = guards("stopfix");
    let folder = fresh(&place, name);
    let long = std::fs::canonicalize(&folder).unwrap();
    let long = long.to_string_lossy().into_owned();
    long.strip_prefix(r"\\?\").unwrap_or(&long).to_owned()
}

/// The watcher in its first moments on `home`: once the returned receiver hears, its mutex is held and its stop event
/// not made yet (made `delay` later). The thread answers whether a stop reached it.
fn first_moments(home: &str, delay: Duration) -> (mpsc::Receiver<()>, JoinHandle<bool>) {
    let state = Path::new(home)
        .join("config")
        .to_string_lossy()
        .into_owned();
    let (entered, wait_entered) = mpsc::channel::<()>();
    let watcher = std::thread::spawn(move || {
        let mut mutex = car_platform::sync::Mutex::new(&state, 0.0).unwrap();
        mutex.enter().expect("the watcher's mutex is free");
        entered.send(()).unwrap();
        std::thread::sleep(delay);
        let mut stop = car_platform::sync::StopEvent::new(&state).unwrap();
        stop.enter().unwrap();
        let stopped = stop.wait(WAITS_FOR_A_STOP);
        stop.exit();
        mutex.exit();
        stopped
    });
    (wait_entered, watcher)
}

/// `words` (after `--home <home>`) run against a watcher in its first moments: (code, stdout, whether it was stopped).
fn against_a_starting_watcher(name: &str, words: &[&str]) -> (i32, String, bool) {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = home(name);
    let (entered, watcher) = first_moments(&home, Duration::from_millis(600));
    entered.recv().unwrap();
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let mut all = vec!["--home", home.as_str()];
    all.extend_from_slice(words);
    let (code, out, _) = cli(&asked, &all);
    let stopped = watcher.join().unwrap();
    (code, out, stopped)
}

#[test]
fn stop_stops_a_watcher_that_had_not_made_its_stop_event() {
    let (code, out, stopped) = against_a_starting_watcher("stop", &["stop"]);
    assert!(stopped, "the watcher never got the stop: {out}");
    assert_eq!(
        (code, out.as_str()),
        (0, "stop requested; watcher exited\n")
    );
}

#[test]
fn uninstall_stops_a_watcher_that_had_not_made_its_stop_event() {
    let (code, out, stopped) =
        against_a_starting_watcher("uninstall", &["uninstall", "--keep-state", "--keep-logs"]);
    assert!(stopped, "the watcher never got the stop: {out}");
    assert!(!out.contains("a watcher is still running"), "{out}");
    assert_eq!(code, 0, "{out}");
}

#[test]
fn downgrade_state_stops_a_watcher_that_had_not_made_its_stop_event() {
    let (code, out, stopped) = against_a_starting_watcher(
        "downgrade",
        &["downgrade-state", "--to", "4", "--stop-watcher"],
    );
    assert!(stopped, "the watcher never got the stop: {out}");
    assert!(!out.contains("watcher-running"), "{out}");
    assert_ne!(code, car_bin::cli::EXIT_WATCHER_RUNNING, "{out}");
}

/// Where no watcher holds the mutex, `stop` answers at once as before: one signal, one look.
#[test]
fn stop_without_a_watcher_answers_at_once() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home: PathBuf = home("none").into();
    let asked = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
    let started = std::time::Instant::now();
    let (code, out, _) = cli(&asked, &["--home", &home.to_string_lossy(), "stop"]);
    assert_eq!((code, out.as_str()), (0, "no running watcher found\n"));
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// A watcher that keeps its mutex and makes no stop event for as long as `stop` asks runs on: that is a failure, and so is
/// a mutex that could not be looked at. Neither is "no running watcher found".
#[test]
fn stop_does_not_say_there_is_no_watcher_while_one_runs() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = home("runs-on");
    for (running, said) in [
        (Some(true), "a watcher is still running\n"),
        (None, "watcher state could not be verified\n"),
    ] {
        let host = Knobs::new();
        *host.watcher_running.lock().unwrap() = Some(running);
        let asked = machine(host, Recording::new(), car_watcher::api::null, &[]);
        let (code, out, _) = cli(&asked, &["--home", &home, "stop"]);
        assert_eq!((code, out.as_str()), (1, said));
    }
}
