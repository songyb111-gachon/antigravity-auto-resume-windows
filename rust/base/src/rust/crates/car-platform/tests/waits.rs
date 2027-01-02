//! Seat R2's properties of the blocking waits (RUSTIFY-DESIGN 3.3, "car-platform (R2)"): a child's end is seen
//! within 20 ms by [`spawn::wait_child`], the wait spends no CPU while it waits, and a timeout answers as the old
//! 10 ms poll did. The child is this test binary itself, started through the one starter with a variable that makes
//! its `sleeper` test sleep and exit; nothing else is started. Like `tests/inherit.rs`, these start a real program on
//! purpose, so they run without `CAR_NO_REAL_LAUNCH` (they are skipped, saying so, where it is set).
//!
//! `wake-ups per idle minute`, the benchmark of the row, is printed by `an_idle_wait_spends_no_cycles` (`--nocapture`):
//! the cycles a 10 s wait on a child costs this thread, against the cycles of the same 10 s spent as the old loop
//! spent it (a `try_wait` and a 10 ms sleep, about 100 wake-ups a second).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use car_platform::spawn::{Spawn, Stream, SystemStarter, wait_child};
use car_platform::win;

const SLEEP_VARIABLE: &str = "CAR_PLATFORM_WAITS_SLEEP_MS";
/// One timed test at a time: two children and a 10 ms poll beside a 20 ms bound measure the scheduler, not the wait.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The child: where the variable is set it sleeps that long and exits with 7; in the ordinary run it does nothing.
#[test]
fn sleeper() {
    if let Some(millis) = std::env::var(SLEEP_VARIABLE)
        .ok()
        .and_then(|value| value.parse().ok())
    {
        std::thread::sleep(Duration::from_millis(millis));
        std::process::exit(7);
    }
}

fn launch_guarded() -> bool {
    if std::env::var_os(car_brand::names::ENV_CAR_NO_REAL_LAUNCH)
        .is_some_and(|value| !value.is_empty())
    {
        eprintln!(
            "skipped: CAR_NO_REAL_LAUNCH is set (this test starts a program on purpose, as tests/inherit.rs)"
        );
        return true;
    }
    false
}

fn sleeping_child(millis: u64) -> car_platform::spawn::Child {
    let exe = std::env::current_exe().unwrap();
    let mut env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
    env.push((SLEEP_VARIABLE.into(), millis.to_string().into()));
    let spawn = Spawn::new([
        exe.to_string_lossy().into_owned(),
        "--exact".to_owned(),
        "sleeper".to_owned(),
        "--test-threads=1".to_owned(),
    ])
    .with_env(env)
    .with_streams(Stream::Null, Stream::Null, Stream::Null);
    SystemStarter
        .start_listed(&spawn)
        .expect("the test binary starts")
}

/// The FILETIME of now, as `GetProcessTimes` gives an exit.
fn filetime_now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    (since.as_nanos() / 100) as u64 + 116_444_736_000_000_000
}

#[test]
fn a_childs_end_is_seen_within_20_ms() {
    if launch_guarded() {
        return;
    }
    use std::os::windows::io::AsRawHandle;
    let _alone = alone();
    let mut lates = Vec::new();
    for _ in 0..5 {
        let mut child = sleeping_child(300);
        assert!(wait_child(&child, Duration::from_secs(30)).unwrap());
        let seen = filetime_now();
        let [_, exited, _, _] =
            win::process_times(windows::Win32::Foundation::HANDLE(child.as_raw_handle())).unwrap();
        lates.push(seen.saturating_sub(exited) as f64 / 10_000.0);
        assert_eq!(child.wait().unwrap().code(), Some(7));
    }
    // The median of five, so one run the busy PC's scheduler held back does not decide it.
    lates.sort_by(f64::total_cmp);
    eprintln!("ends seen after (ms): {lates:?}");
    assert!(
        lates[2] <= 20.0,
        "the end was seen {} ms after it (median of {lates:?})",
        lates[2]
    );
}

#[test]
fn a_wait_that_runs_out_answers_false_and_the_run_kills_it() {
    if launch_guarded() {
        return;
    }
    let _alone = alone();
    let mut child = sleeping_child(5_000);
    let started = Instant::now();
    assert!(!wait_child(&child, Duration::from_millis(200)).unwrap());
    let waited = started.elapsed();
    // A Windows wait may end up to one timer tick (15.6 ms) early; `Starter::run` waits again for what is left.
    assert!(
        waited >= Duration::from_millis(184) && waited < Duration::from_millis(2_000),
        "{waited:?}"
    );
    child.kill().unwrap();
    assert!(wait_child(&child, Duration::from_secs(10)).unwrap());
    let _ = child.wait();
}

#[test]
fn an_idle_wait_spends_no_cycles() {
    if launch_guarded() {
        return;
    }
    let _alone = alone();
    let mut child = sleeping_child(25_000);
    let before = win::thread_cycles().unwrap();
    assert!(!wait_child(&child, Duration::from_secs(10)).unwrap());
    let waited = win::thread_cycles().unwrap() - before;
    let before = win::thread_cycles().unwrap();
    let started = Instant::now();
    let mut wakeups = 0u64;
    while started.elapsed() < Duration::from_secs(10) {
        assert!(child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(10));
        wakeups += 1;
    }
    let polled = win::thread_cycles().unwrap() - before;
    eprintln!(
        "10 s idle on a child: wait_child {waited} cycles, 0 wake-ups; the 10 ms poll {polled} cycles, {wakeups} \
         wake-ups ({} a minute)",
        wakeups * 6
    );
    child.kill().unwrap();
    let _ = child.wait();
    // One wake-up at the end of the wait is a few thousand cycles; the poll's thousand cost far more.
    assert!(waited < 2_000_000, "the wait spent {waited} cycles");
    assert!(
        waited * 10 < polled,
        "the wait ({waited}) is not far below the poll ({polled})"
    );
}
