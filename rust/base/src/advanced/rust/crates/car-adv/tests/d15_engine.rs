//! D15 (seat d15a): a panic stands for the Python exception the v0.6.26 reference would have raised at the same place,
//! so the advanced engine's update check, wake timer and window anchor catch it in the span the reference's `except`
//! covers and do what that arm does. Above all, the flag each one sets before its thread starts is cleared after a
//! panic too: before this seat one panic left `running` (update check, anchor) or `watching` (wake timer) set, and the
//! capability never ran again until the watcher restarted (D15-PANIC-PLAN 3.2, REVRACE-FINDINGS F4).
//!
//! Each case forces the panic through a seam the code already takes (the check `run`, the thread `start`/`begin`, the
//! `Timer`, a harness's request) and runs the code's own thread as the product does: on a thread of its own, joined.
//!
//! Run: `cargo test --locked -p car-adv --test d15_engine` (in src/advanced/rust).

#[path = "../examples/advtime/common.rs"]
#[allow(dead_code)]
mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use car_adv::capabilities::{Raised, Said, Spoke};
use car_adv::engine::anchor::{Communicate, RequestBackend, UsageSession, WindowAnchor};
use car_adv::engine::updatecheck::{self, IdleUpdateCheck};
use car_adv::engine::wake::{Timer, WakeForReset};
use car_machine::json::{Map, Value};
use car_policy::plug::{Errand, HookFailed, ReadFailed, View};

use common::{Case, Script, lock};

const NOW: i64 = 1_800_000_000;

fn scratch(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("car-v0627-d15a-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    home
}

fn quoted(text: &str) -> String {
    car_machine::json::to_string(&Value::Str(text.into()), &car_machine::json::Options::new())
        .expect("a text as JSON")
}

/// A case's state in `home` for `capability`, `armed` the capabilities that stand on, `setup` its setup calls.
fn case(home: &std::path::Path, capability: &str, armed: &[&str], setup: &str) -> Case {
    let armed: Vec<String> = armed.iter().map(|name| quoted(name)).collect();
    let text = format!(
        r#"{{"capability": {capability}, "now": {NOW}.0, "home": {home}, "armed": [{armed}], "setup": {setup}}}"#,
        capability = quoted(capability),
        home = quoted(&home.to_string_lossy()),
        armed = armed.join(", "),
    );
    match &car_machine::compat::loads(&text).expect("the case") {
        Value::Object(map) => Case::new(map),
        other => panic!("not an object: {other:?}"),
    }
}

/// Core's view: recovery on, nothing waiting.
struct Quiet;

impl View for Quiet {
    fn settings(&self) -> Result<Value, ReadFailed> {
        let mut settings = Map::new();
        settings.insert("enabled".into(), Value::Bool(true));
        Ok(Value::Object(settings))
    }
    fn records_in(&self, _states: &[&str]) -> Result<Vec<Value>, ReadFailed> {
        Ok(Vec::new())
    }
}

/// The errand a tick answered, or None for anything else.
fn errand_of(spoke: Spoke) -> Option<Box<dyn Errand>> {
    match spoke {
        Ok(Said::Errand(errand)) => Some(errand),
        _ => None,
    }
}

/// An errand run with a guard that always permits.
fn run(errand: &dyn Errand) -> Result<Value, HookFailed> {
    let mut guards = |body: &mut dyn FnMut(bool) -> Value| Ok(body(true));
    errand.run(&Quiet, &mut guards)
}

/// The product's thread start, the handle kept so the case can wait for the thread to end.
type Threads = Arc<Mutex<Vec<JoinHandle<()>>>>;

fn spawner(threads: &Threads) -> impl Fn(Box<dyn FnOnce() + Send>) -> Result<(), Raised> + use<> {
    let threads = threads.clone();
    move |target| {
        lock(&threads).push(std::thread::spawn(target));
        Ok(())
    }
}

/// Every thread started so far waited for; whether each ended without a panic.
fn joined(threads: &Threads) -> Vec<bool> {
    let handles: Vec<JoinHandle<()>> = lock(threads).drain(..).collect();
    handles
        .into_iter()
        .map(|handle| handle.join().is_ok())
        .collect()
}

fn lines(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    lock(log).clone()
}

// ---------------------------------------------------------------------------------------------- idle_update_check
/// The update check over a `run` that panics at its first call, its thread the product's kind.
fn update_check(
    home: &std::path::Path,
    threads: &Threads,
) -> (Case, IdleUpdateCheck, Arc<Mutex<Vec<String>>>) {
    let scripts = home.join("app").join("scripts");
    std::fs::create_dir_all(&scripts).expect("the scripts folder");
    std::fs::write(scripts.join("bootstrap.ps1"), "# stand-in").expect("a stand-in bootstrap");
    let made = case(home, updatecheck::CAPABILITY, &[], "[]");
    let calls = Arc::new(AtomicUsize::new(0));
    let log = Arc::new(Mutex::new(Vec::new()));
    let written = log.clone();
    let code = IdleUpdateCheck::new(
        made.paths.clone(),
        Some(Box::new(move |_script: &std::path::Path, _home: &str| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("IndexError: the check's own fault");
            }
            Ok(None)
        })),
        Box::new(|| Ok(Value::Bool(false))),
        Box::new(spawner(threads)),
        Box::new(|| Ok(Value::Null)),
        Box::new(move |line: &str| {
            lock(&written).push(line.to_owned());
            Ok(())
        }),
    );
    code.bind_to(made.bound());
    (made, code, log)
}

#[test]
fn an_update_check_that_panicked_says_it_could_not_check_and_runs_again_a_week_later() {
    let home = scratch("update");
    let threads: Threads = Arc::default();
    let (made, code, log) = update_check(&home, &threads);
    let errand = errand_of(code.ticked(&Quiet)).expect("a check is due at the first look");
    assert!(run(errand.as_ref()).is_ok());
    assert_eq!(
        joined(&threads),
        vec![true],
        "the check's thread ends without a panic"
    );
    *lock(&made.clock) = (NOW + updatecheck::WEEK + 61) as f64;
    let again = errand_of(code.ticked(&Quiet));
    // The reference's `except Exception` arm: the word "unanswered" and its one line.
    assert_eq!(
        lines(&log),
        vec![format!(
            "{}could not check: {}",
            updatecheck::LOG_PREFIX,
            updatecheck::english("failed")
        )]
    );
    let again = again.expect("the next check starts a week later: `running` was cleared");
    assert!(run(again.as_ref()).is_ok());
    assert_eq!(joined(&threads), vec![true]);
    made.close();
}

#[test]
fn an_update_check_whose_start_panicked_starts_again_a_week_later() {
    let home = scratch("update-start");
    let threads: Threads = Arc::default();
    let made = case(&home, updatecheck::CAPABILITY, &[], "[]");
    let scripts = home.join("app").join("scripts");
    std::fs::create_dir_all(&scripts).expect("the scripts folder");
    std::fs::write(scripts.join("bootstrap.ps1"), "# stand-in").expect("a stand-in bootstrap");
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    let spawn = spawner(&threads);
    let code = IdleUpdateCheck::new(
        made.paths.clone(),
        Some(Box::new(|_: &std::path::Path, _: &str| Ok(None))),
        Box::new(|| Ok(Value::Bool(false))),
        Box::new(move |target| {
            if counted.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("RuntimeError: can't start new thread");
            }
            spawn(target)
        }),
        Box::new(|| Ok(Value::Null)),
        Box::new(|_: &str| Ok(())),
    );
    code.bind_to(made.bound());
    let errand = errand_of(code.ticked(&Quiet)).expect("a check is due at the first look");
    // The reference's `except Exception` around `self._start(...)`: `running` back to False, nothing raised.
    assert!(run(errand.as_ref()).is_ok());
    *lock(&made.clock) = (NOW + updatecheck::WEEK + 61) as f64;
    let again =
        errand_of(code.ticked(&Quiet)).expect("the next check is due: `running` was cleared");
    assert!(run(again.as_ref()).is_ok());
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert_eq!(joined(&threads), vec![true]);
    made.close();
}

// ---------------------------------------------------------------------------------------------- wake_for_reset
/// A timer that takes every time and whose first cancel panics before it forgets its time.
struct PanickyTimer {
    due: Option<f64>,
    cancels: Arc<AtomicUsize>,
}

impl Timer for PanickyTimer {
    fn due(&self) -> Option<f64> {
        self.due
    }
    fn set(&mut self, at: f64) -> Result<bool, Raised> {
        self.due = Some(at);
        Ok(true)
    }
    fn cancel(&mut self) -> Result<bool, Raised> {
        if self.cancels.fetch_add(1, Ordering::SeqCst) == 0 {
            panic!("OSError: the timer's own fault");
        }
        let had = self.due.is_some();
        self.due = None;
        Ok(had)
    }
    fn allowed(&mut self) -> Result<bool, Raised> {
        Ok(true)
    }
}

#[test]
fn a_wake_watch_that_panicked_is_started_again_at_the_next_tick() {
    let home = scratch("wake");
    // wake_for_reset not standing on: the watch's first look takes the timer back, and that cancel panics.
    let made = case(&home, "wake_for_reset", &[], "[]");
    let threads: Threads = Arc::default();
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    let spawn = spawner(&threads);
    let code = WakeForReset::new(
        made.paths.clone(),
        Some(Box::new(PanickyTimer {
            due: None,
            cancels: Arc::new(AtomicUsize::new(0)),
        })),
        Some(Box::new(move |target| {
            counted.fetch_add(1, Ordering::SeqCst);
            spawn(target)
        })),
    );
    code.bind_to(made.bound());
    let due = Some((NOW + 3600) as f64);
    assert!(code.apply(due).is_ok());
    assert_eq!(
        starts.load(Ordering::SeqCst),
        1,
        "the timer set, its watch started"
    );
    assert_eq!(
        joined(&threads),
        vec![true],
        "the watch's thread ends without a panic"
    );
    // The timer kept its time (the cancel panicked before it forgot it): the next tick finds it set and watches again.
    assert!(code.apply(due).is_ok());
    assert_eq!(
        starts.load(Ordering::SeqCst),
        2,
        "`watching` was cleared: the watch starts again"
    );
    assert_eq!(joined(&threads), vec![true]);
    assert_eq!(code.due(), None, "the second watch took the timer back");
    made.close();
}

#[test]
fn a_wake_watch_whose_start_panicked_is_started_again_at_the_next_tick() {
    let home = scratch("wake-start");
    let made = case(&home, "wake_for_reset", &["wake_for_reset"], "[]");
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    let code = WakeForReset::new(
        made.paths.clone(),
        Some(Box::new(PanickyTimer {
            due: None,
            cancels: Arc::new(AtomicUsize::new(1)),
        })),
        Some(Box::new(move |_target| {
            counted.fetch_add(1, Ordering::SeqCst);
            panic!("RuntimeError: can't start new thread");
        })),
    );
    code.bind_to(made.bound());
    let due = Some((NOW + 3600) as f64);
    // The reference's `except Exception` around `self._start(self._loop)`: `watching` back to False, nothing raised.
    assert!(code.apply(due).is_ok());
    assert!(code.apply(due).is_ok());
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    made.close();
}

// ---------------------------------------------------------------------------------------------- window_anchor
struct Session(Arc<Script>);

impl UsageSession for Session {
    fn call(&mut self, method: &str, _params: &Value) -> Result<Value, Raised> {
        self.0
            .answer(&format!("call:{method}"), Value::Null, vec![])
    }
}

/// A Codex home of the case's own, with no config.toml.
struct Backend(String);

impl RequestBackend for Backend {
    fn argv(&self) -> Vec<String> {
        vec!["codex.exe".into()]
    }
    fn environment(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        Vec::new()
    }
    fn codex_home(&self) -> String {
        self.0.clone()
    }
}

/// How a harness's request ends: it panics while waited for, or raises something other than TimeoutExpired.
#[derive(Clone, Copy)]
enum Ends {
    Panics,
    Raises,
}

struct Request(Ends);

impl Communicate for Request {
    fn communicate(&mut self, _timeout: f64) -> Result<(i64, Vec<u8>, Vec<u8>), bool> {
        match self.0 {
            Ends::Panics => panic!("ValueError: the request's own fault"),
            Ends::Raises => Err(false),
        }
    }
    fn kill(&mut self) -> bool {
        true
    }
}

fn limits(used: f64, reset: i64) -> String {
    format!(
        r#"{{"rateLimitsByLimitId": {{"codex": {{"primary": {{"usedPercent": {used:.1}, "windowDurationMins": 300, "resetsAt": {reset}}}, "secondary": {{"usedPercent": 40.0, "windowDurationMins": 10080, "resetsAt": {week}}}}}}}}}"#,
        week = NOW + 500_000
    )
}

/// How the anchor's waiting thread is begun.
enum Begun {
    /// On a thread of its own, as the product begins it.
    Thread,
    /// Not at all: the begin panics before the thread starts.
    Panics,
}

/// window_anchor from a reset seen gone by through two idle reads to its request (fix72's path, no core store), the
/// request ending as `ends` says and its waiting thread begun as `begun` says. The case's log, every line said.
fn anchor_through_its_request(
    name: &str,
    ends: Ends,
    begun: Begun,
) -> (Case, WindowAnchor, Arc<Mutex<Vec<String>>>) {
    let home = scratch(name);
    let setup = format!(
        r#"[["stamp", ["window_anchor", "anchor_seen_reset", {}], {{}}]]"#,
        NOW - 120
    );
    let made = case(&home, "window_anchor", &["window_anchor"], &setup);
    let script = format!(
        r#"{{"call:account/read": [{{"account": {{"type": "chatgpt"}}}}],
            "call:account/rateLimits/read": [{a}, {b}]}}"#,
        a = limits(0.0, NOW + 18000),
        b = limits(0.0, NOW + 18025),
    );
    let script = Arc::new(Script::new(
        &car_machine::compat::loads(&script).expect("the script"),
        made.log.clone(),
    ));
    let threads: Threads = Arc::default();
    let spawn = spawner(&threads);
    let log = Arc::new(Mutex::new(Vec::new()));
    let said = log.clone();
    let told = home.join("codex").to_string_lossy().into_owned();
    let codex_home = told.clone();
    let code = WindowAnchor::new(
        made.paths.clone(),
        Some(Box::new(move || {
            Ok(Box::new(Session(script.clone())) as Box<dyn UsageSession>)
        })),
        Box::new(move || Some(("codex.exe".to_owned(), told.clone()))),
        Box::new(move || Ok(Box::new(Backend(codex_home.clone())) as Box<dyn RequestBackend>)),
        Box::new(move |target| match begun {
            Begun::Thread => spawn(target),
            Begun::Panics => panic!("RuntimeError: can't start new thread"),
        }),
        Box::new(move |line: &str| {
            lock(&said).push(line.to_owned());
            Ok(())
        }),
        Box::new(car_platform::localclock::Crt),
    )
    .starting_with(Box::new(move |_, _, _| {
        Ok(Box::new(Request(ends)) as Box<dyn Communicate>)
    }));
    code.bind_to(made.bound());
    let first = errand_of(code.ticked()).expect("the reset seen gone by is due");
    assert!(run(first.as_ref()).is_ok(), "the first read");
    *lock(&made.clock) = (NOW + 25) as f64;
    let second = errand_of(code.ticked()).expect("the second read is due");
    assert!(
        run(second.as_ref()).is_ok(),
        "the second read and the request"
    );
    assert!(
        joined(&threads).into_iter().all(|ended| ended),
        "the waiting thread ends without a panic"
    );
    (made, code, log)
}

/// What the anchor does at the tick after its request ended as the reference's `except` arm in `wait` records it: the
/// request settled as one that exited with no code.
fn settles_as_exited(made: &Case, code: &WindowAnchor, log: &Arc<Mutex<Vec<String>>>) {
    let settle = errand_of(code.ticked())
        .expect("the request ended: `running` was cleared and the end is settled");
    assert!(run(settle.as_ref()).is_ok());
    let said = lines(log);
    assert!(
        said.iter()
            .any(|line| line.ends_with("the request ended with exit code unknown")),
        "the end said as the reference says it: {said:?}"
    );
    made.close();
}

#[test]
fn an_anchor_request_whose_wait_panicked_is_settled_and_the_anchor_goes_on() {
    let (made, code, log) = anchor_through_its_request("anchor-panic", Ends::Panics, Begun::Thread);
    settles_as_exited(&made, &code, &log);
}

#[test]
fn an_anchor_request_whose_wait_raised_is_settled_and_the_anchor_goes_on() {
    let (made, code, log) = anchor_through_its_request("anchor-raise", Ends::Raises, Begun::Thread);
    settles_as_exited(&made, &code, &log);
}

#[test]
fn an_anchor_request_whose_thread_could_not_begin_is_waited_for_in_place() {
    let (made, code, log) = anchor_through_its_request("anchor-begin", Ends::Raises, Begun::Panics);
    settles_as_exited(&made, &code, &log);
}

#[test]
fn a_wake_already_armed_for_this_instant_is_cancelled() {
    let home = scratch("wake-due-now");
    let made = case(&home, "wake_for_reset", &[], "[]");
    let cancels = Arc::new(AtomicUsize::new(1));
    let code = WakeForReset::new(
        made.paths.clone(),
        Some(Box::new(PanickyTimer {
            due: Some(NOW as f64),
            cancels: cancels.clone(),
        })),
        Some(Box::new(|_| Ok(()))),
    );
    code.bind_to(made.bound());
    let answer = code.apply(Some((NOW + 120) as f64));
    let due = code.due();
    drop(code);
    made.close();
    std::fs::remove_dir_all(&home).unwrap();
    assert!(answer.is_ok());
    assert_eq!(due, None);
    assert_eq!(cancels.load(Ordering::SeqCst), 2);
}
