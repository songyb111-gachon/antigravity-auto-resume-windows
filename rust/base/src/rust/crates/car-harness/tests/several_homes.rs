//! What one watcher does once for every Codex home it recovers in (FLOW-1, CORE-6): a person's usage requests and a sleep.
//! Scratch databases and stand-ins only: no lock of Windows', no Codex, no clock but the test's.

#[path = "repeat/world.rs"]
mod world;

mod meter {
    pub fn passed(_: &str) {}
}

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use car_machine::json::Value;
use car_policy::plug::Guarded;
use car_store::Store;
use car_watcher::fail::{Fault, Res};
use car_watcher::homes::{EveryHome, HeldLock, HomeBackend, HomeRun, Homes, HomesApp};
use car_watcher::join::engine::Driven;
use car_watcher::waking::Sleeper;
use car_watcher::watchloop::{Adapter, TickEngine};
use world::{BASE, Side, World};

struct Held;
impl HeldLock for Held {
    fn identity(&self) -> Option<String> {
        None
    }
    fn held(&self) -> bool {
        true
    }
    fn exit(&mut self) {}
}

struct Asked;
impl HomeBackend for Asked {
    fn app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
}

/// The run of another home over `side`, its recoveries kept in `store`.
fn run(side: &Side, store: &Rc<Store>, key: &str) -> HomeRun {
    let mut engine = side.engine(
        store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    engine.home_key = key.to_owned();
    HomeRun {
        key: key.to_owned(),
        path: String::new(),
        alias: Value::Null,
        lock: Rc::new(RefCell::new(Box::new(Held))),
        backend: Box::new(Asked),
        engine: Box::new(Driven(engine)),
        retiring: false,
        other_home: false,
        asked_at: f64::NEG_INFINITY,
    }
}

/// One usage limit in `side`'s conversation number `thread`, found by `look`.
fn limit(side: &Side, thread: u64, reset: f64) -> String {
    let thread = format!("00000000-0000-4000-9000-{thread:012x}");
    side.sim.home().fail_usage(&thread, side.clock.now(), reset);
    side.clock.turn(1.0);
    thread
}

fn field(store: &Store, thread: &str, name: &str) -> String {
    let rows = store.all_records().unwrap();
    let row = rows
        .iter()
        .find(|row| row.get("thread_id") == Some(&Value::from(thread)))
        .expect("a record");
    match row.get(name) {
        Some(Value::Str(text)) => text.as_str().unwrap().to_owned(),
        _ => String::new(),
    }
}

/// Three homes, each with a recovery a person asked about. Each engine answers for its own, and the home no engine looks
/// at is said not checked, once, after the homes watched had their look.
#[test]
fn each_home_answers_its_own_retry_and_an_unwatched_home_is_said() {
    let mut w = World::new("several-asked", &|_, _, _| Arc::new(Guarded::null()));
    let store = w.store.clone();
    let folder = store.state_dir.clone();
    let (extra, left) = (
        Side::at(&folder.join("extra"), BASE),
        Side::at(&folder.join("left"), BASE),
    );
    let mut homes = Homes::new();
    homes.runs.push(run(&extra, &store, &"a".repeat(64)));
    let threads = [
        w.conversation(),
        limit(&extra, 1, BASE + 3600.0),
        limit(&left, 2, BASE + 3600.0),
    ];
    w.codex(|home| home.fail_usage(&threads[0], BASE, BASE + 3600.0));
    w.tick(1.0);
    homes.runs[0].engine.tick().unwrap();
    run(&left, &store, &"b".repeat(64)).engine.tick().unwrap();
    let asked = threads
        .each_ref()
        .map(|thread| field(&store, thread, "interruption_id"));
    for key in &asked {
        assert!(store.ask_usage_check(key, BASE + 1.0, "rescan").unwrap());
    }
    let standing = || {
        asked
            .each_ref()
            .map(|key| store.usage_check_asked(key).is_some())
    };

    w.tick(1.0);
    assert_eq!(standing(), [false, true, true]);
    // Before its engine has looked, a watched home's request is nobody else's to answer.
    homes.requests_left(&store, BASE + 2.0).unwrap();
    assert_eq!(standing(), [false, true, false]);
    homes.runs[0].engine.tick().unwrap();
    homes.requests_left(&store, BASE + 2.0).unwrap();
    assert_eq!(standing(), [false; 3]);

    let shown = store.usage_checks_shown(BASE).unwrap();
    let said = asked.each_ref().map(|key| match shown.get(key.as_str()) {
        Some(Value::Object(entry)) => (
            entry.get("read").cloned().unwrap(),
            entry.get("why").cloned().unwrap(),
        ),
        other => panic!("{other:?}"),
    });
    let read = (Value::from("available"), Value::Null);
    let unread = (Value::from("not_checked"), Value::from("held"));
    assert_eq!(said, [read.clone(), read, unread]);
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
    assert_eq!(left.sim.sends.load(Ordering::SeqCst), 0);
}

/// A long sleep in which a reset of the default home and two of another fell due: all three wait for a person, and
/// one notice says so of them together.
#[test]
fn one_notice_holds_what_fell_due_in_every_home() {
    let mut w = World::new("several-slept", &|_, _, _| Arc::new(Guarded::null()));
    let store = w.store.clone();
    let extra = Side::at(&store.state_dir.join("extra"), BASE);
    let mut homes = Homes::new();
    homes.runs.push(run(&extra, &store, &"a".repeat(64)));
    let own = w.conversation();
    w.codex(|home| home.fail_usage(&own, BASE, BASE + 600.0));
    let threads = [
        own,
        limit(&extra, 1, BASE + 600.0),
        limit(&extra, 2, BASE + 900.0),
        limit(&extra, 3, BASE + 9000.0),
    ];
    w.tick(3.0);
    homes.runs[0].engine.tick().unwrap();
    let told = Rc::new(RefCell::new(Vec::new()));
    let telling = Rc::clone(&told);
    w.engine.notify_sink = Box::new(move |event, payload| {
        telling
            .borrow_mut()
            .push((event.to_owned(), payload.get("count").cloned()));
        Ok(())
    });
    let mut settings = car_policy::settings::defaults();
    settings.insert("ask_after_sleep_minutes".into(), Value::from("m30"));
    w.engine.policy_values = settings;
    let since = w.clock.now();
    w.clock.turn(3600.0);
    extra.clock.turn(3600.0);
    let mut default = Told(&mut w.engine);
    EveryHome {
        default: &mut default,
        homes: &mut homes,
    }
    .after_sleep(since, 3600.0, since + 3600.0)
    .unwrap();
    assert_eq!(
        *told.borrow(),
        [("after_sleep".to_owned(), Some(Value::from(3)))]
    );
    let holds = threads
        .each_ref()
        .map(|thread| field(&store, thread, "hold"));
    assert_eq!(holds, ["after_sleep", "after_sleep", "after_sleep", ""]);
    w.tick(1.0);
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 0);
    // Let go by a person, the other home's recovery is its own engine's to continue.
    let key = field(&store, &threads[1], "interruption_id");
    assert!(
        store
            .release_hold(&key, &threads[1], extra.clock.now(), "gui")
            .unwrap()
            .0
    );
    extra.clock.turn(61.0);
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
}

struct Told<'a>(&'a mut car_engine::Engine);
impl Sleeper for Told<'_> {
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.0.after_sleep(since, slept, woke).unwrap();
        Ok(())
    }
}

/// The watcher as `Homes::tick` asks it: nothing but a failure, and there is none.
struct App;
impl HomesApp for App {
    fn values(&self) -> Value {
        Value::Null
    }
    fn info(&self, _: &str) {}
    fn record_failure(&self, label: &str, failed: &Fault) {
        panic!("{label}: {}", failed.class());
    }
    fn now(&mut self) -> f64 {
        BASE + 1500.0
    }
    fn monotonic(&mut self) -> f64 {
        1500.0
    }
    fn path_os(&self) -> Arc<dyn car_policy::settings::os::Os + Send + Sync> {
        Arc::new(car_control::host::PlatformOs)
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        None
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        unreachable!()
    }
    fn default_lock_identity(&self) -> Option<String> {
        unreachable!()
    }
    fn codex_home(&self) -> String {
        unreachable!()
    }
    fn extra_home_lock(&mut self, _: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        unreachable!()
    }
    fn home_backend(&mut self, _: &str, _: &str) -> Res<Box<dyn HomeBackend>> {
        unreachable!()
    }
    fn home_engine(
        &mut self,
        _: &Rc<Store>,
        _: &str,
        _: &str,
        _: &str,
        _: Rc<RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>> {
        unreachable!()
    }
}

/// The PC sleeps while one home is looked at: the home after it holds what fell due then, before it can send it.
#[test]
fn a_sleep_between_two_homes_is_told_before_the_second_looks() {
    let mut w = World::new("several-between", &|_, _, _| Arc::new(Guarded::null()));
    let store = w.store.clone();
    let mut settings = car_policy::settings::defaults();
    settings.insert("ask_after_sleep_minutes".into(), Value::from("m30"));
    w.engine.policy_values = settings;
    let sides = ["one", "two"].map(|name| Side::at(&store.state_dir.join(name), BASE));
    let mut homes = Homes::new();
    for (side, key) in sides.iter().zip(["a", "b"]) {
        homes.runs.push(run(side, &store, &key.repeat(64)));
    }
    let due = limit(&sides[1], 1, BASE + 600.0);
    for run in &mut homes.runs {
        run.engine.tick().unwrap();
    }
    let since = sides[1].clock.now();
    let mut looks = 0;
    homes
        .tick(&mut App, &mut |_, homes| {
            looks += 1;
            if looks == 1 {
                return Ok(()); // awake until here: the first home's look is the one the PC sleeps in
            }
            w.clock.turn(3600.0);
            sides[1].clock.turn(3600.0);
            let mut default = Told(&mut w.engine);
            EveryHome {
                default: &mut default,
                homes,
            }
            .after_sleep(since, 3600.0, since + 3600.0)
        })
        .unwrap();
    assert_eq!(looks, 2);
    assert_eq!(field(&store, &due, "hold"), "after_sleep");
    assert_eq!(sides[1].sim.sends.load(Ordering::SeqCst), 0);
    // Without the look between them it would have been sent: let go, it is.
    let key = field(&store, &due, "interruption_id");
    let now = sides[1].clock.now();
    assert!(store.release_hold(&key, &due, now, "gui").unwrap().0);
    sides[1].clock.turn(61.0);
    homes.tick(&mut App, &mut |_, _| Ok(())).unwrap();
    assert_eq!(sides[1].sim.sends.load(Ordering::SeqCst), 1);
}

#[test]
fn removal_cancels_a_recovery_that_pause_returned_to_waiting() {
    let w = World::new("car-hunt-withdraw", &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut homes = Homes::new();
    let thread = limit(&extra, 1, BASE + 60.0);
    homes.runs.push(run(&extra, &w.store, &"c".repeat(64)));
    extra.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    homes.runs[0].engine.tick().unwrap();
    extra.clock.turn(130.0);
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
    w.store.set_enabled(false, extra.clock.now()).unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    extra.clock.turn(1200.0);
    homes.runs[0].engine.tick().unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
    assert!(homes.runs.is_empty());
}

#[test]
fn a_failed_removal_is_retried_before_the_lock_is_released() {
    let w = World::new("car-hunt-retry", &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut homes = Homes::new();
    homes.sync(&mut App, &w.store).unwrap();
    let thread = limit(&extra, 1, BASE + 3600.0);
    homes.runs.push(run(&extra, &w.store, &"c".repeat(64)));
    homes.runs[0].engine.tick().unwrap();
    let db = car_store::session::connect(&w.store.path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER busy BEFORE UPDATE ON interruptions BEGIN SELECT RAISE(ABORT,'busy'); END",
    )
    .unwrap();
    assert!(homes.sync(&mut App, &w.store).is_err());
    assert!(homes.runs[0].retiring);
    db.execute_batch("DROP TRIGGER busy").unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
    assert!(homes.runs.is_empty());
}

/// A home that is let go of while something it sent still runs: nothing is written for it at every look, so another
/// program that writes the state just then is in nobody's way.
#[test]
fn a_retiring_home_with_nothing_waiting_writes_nothing() {
    let w = World::new("engfix-retiring", &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut homes = Homes::new();
    limit(&extra, 1, BASE + 60.0);
    homes.runs.push(run(&extra, &w.store, &"c".repeat(64)));
    extra.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    homes.runs[0].engine.tick().unwrap();
    extra.clock.turn(130.0);
    homes.runs[0].engine.tick().unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    assert!(homes.runs[0].retiring);
    let writer = car_store::session::connect(&w.store.path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    homes.sync(&mut App, &w.store).unwrap();
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(homes.runs.len(), 1);
}

/// Settings with these homes, whose folders are read as they are.
struct With(Vec<std::path::PathBuf>);

impl HomesApp for With {
    fn values(&self) -> Value {
        let entry = |(i, path): (usize, &std::path::PathBuf)| {
            let path = Value::from(path.to_str().unwrap());
            let pairs = [
                ("path".into(), path),
                ("alias".into(), Value::from(format!("Home {i}"))),
            ];
            Value::Object(pairs.into_iter().collect())
        };
        let homes = Value::Array(self.0.iter().enumerate().map(entry).collect());
        Value::Object([("codex_homes".into(), homes)].into_iter().collect())
    }
    fn info(&self, _: &str) {}
    fn record_failure(&self, label: &str, failed: &Fault) {
        panic!("{label}: {failed:?}");
    }
    fn now(&mut self) -> f64 {
        BASE
    }
    fn monotonic(&mut self) -> f64 {
        BASE
    }
    fn path_os(&self) -> Arc<dyn car_policy::settings::os::Os + Send + Sync> {
        Arc::new(car_control::host::PlatformOs)
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        None
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
    fn default_lock_identity(&self) -> Option<String> {
        None
    }
    fn codex_home(&self) -> String {
        String::new()
    }
    fn extra_home_lock(&mut self, _: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        unreachable!()
    }
    fn home_backend(&mut self, _: &str, _: &str) -> Res<Box<dyn HomeBackend>> {
        unreachable!()
    }
    fn home_engine(
        &mut self,
        _: &Rc<Store>,
        _: &str,
        _: &str,
        _: &str,
        _: Rc<RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>> {
        unreachable!()
    }
}

fn folder_key(path: &std::path::Path) -> String {
    let path = path.to_str().unwrap().into();
    car_policy::settings::homes::key(&car_control::host::PlatformOs, &path).unwrap()
}

/// A home of `extra`'s folder with one waiting recovery, watched under the path `named`.
fn watched(homes: &mut Homes, w: &World, extra: &Side, named: &std::path::Path) -> String {
    let thread = limit(extra, 1, BASE + 3600.0);
    let mut one = run(extra, &w.store, &folder_key(named));
    one.path = named.to_str().unwrap().to_owned();
    homes.runs.push(one);
    homes.runs[0].engine.tick().unwrap();
    thread
}

/// Taking a home out of Settings cancels what waits there. A state that was busy just then puts that off and changes
/// nothing of it, not even where the home is back by then: it is watched again, for what fails from now on.
#[test]
fn a_removal_a_busy_state_put_off_is_carried_out_though_the_home_is_back() {
    for running in [true, false] {
        let name = format!("engfix-back-{running}");
        let w = World::new(&name, &|_, _, _| Arc::new(Guarded::null()));
        let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
        let mut homes = Homes::new();
        let mut settings = With(vec![extra.codex()]);
        let thread = watched(&mut homes, &w, &extra, &extra.codex());
        homes.sync(&mut settings, &w.store).unwrap();
        if !running {
            homes.runs.clear(); // a home whose Codex could not be opened has no run
        }
        let writer = car_store::session::connect(&w.store.path).unwrap();
        writer
            .execute_batch(
                "CREATE TRIGGER busy BEFORE UPDATE ON interruptions BEGIN SELECT RAISE(ABORT,'busy'); END",
            )
            .unwrap();
        let there = std::mem::take(&mut settings.0);
        assert!(homes.sync(&mut settings, &w.store).is_err());
        assert_eq!(
            homes.runs.iter().filter(|run| run.retiring).count(),
            usize::from(running)
        );
        writer.execute_batch("DROP TRIGGER busy").unwrap();
        settings.0 = there;
        homes.sync(&mut settings, &w.store).unwrap();
        homes.sync(&mut settings, &w.store).unwrap();
        assert_eq!(field(&w.store, &thread, "state"), "cancelled");
        assert_eq!(homes.runs.len(), usize::from(running));
        assert!(homes.runs.iter().all(|run| !run.retiring));
    }
}

/// A junction, which needs no right a person's PC does not give.
fn junction(at: &std::path::Path, to: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let done = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([at, to])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output()
        .unwrap();
    assert!(done.status.success());
}

/// The configured path goes through a junction that leads to another folder now: the folder it led to is let go. One
/// that is only away - a drive that is not there - is still the person's home.
#[test]
fn a_path_that_leads_elsewhere_lets_the_old_folder_go_and_one_that_is_away_does_not() {
    for elsewhere in [true, false] {
        let name = format!("engfix-junction-{elsewhere}");
        let w = World::new(&name, &|_, _, _| Arc::new(Guarded::null()));
        let base = w.store.state_dir.clone();
        let (one, two) = (
            Side::at(&base.join("one"), BASE),
            Side::at(&base.join("two"), BASE),
        );
        let link = base.join("link");
        junction(&link, &one.base);
        let path = link.join("codex");
        let mut homes = Homes::new();
        let mut settings = With(vec![path.clone()]);
        let thread = watched(&mut homes, &w, &one, &path);
        homes.sync(&mut settings, &w.store).unwrap();
        assert_eq!(homes.runs.len(), 1);
        std::fs::remove_dir(&link).unwrap();
        if elsewhere {
            junction(&link, &two.base);
        }
        homes.sync(&mut settings, &w.store).unwrap();
        let state = field(&w.store, &thread, "state");
        let _ = std::fs::remove_dir(&link);
        assert_eq!(homes.runs.is_empty(), elsewhere);
        assert_eq!(
            state,
            if elsewhere {
                "cancelled"
            } else {
                "waiting_reset"
            }
        );
    }
}

/// Restore defaults over settings nobody could read empties the list of homes, and no person took one out: what waits in
/// another home is neither sent nor cancelled - by the watcher that runs, or by one started later - and goes on once the
/// home is back. A list a person saves without it is a removal again.
#[test]
fn homes_lost_with_an_unreadable_settings_file_are_not_removed() {
    for restarted in [false, true] {
        for back in [true, false] {
            let name = format!("engfix-lost-{restarted}-{back}");
            let w = World::new(&name, &|_, _, _| Arc::new(Guarded::null()));
            let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
            let mut homes = Homes::new();
            let mut settings = With(vec![extra.codex()]);
            let thread = watched(&mut homes, &w, &extra, &extra.codex());
            homes.sync(&mut settings, &w.store).unwrap();
            let lost = w.store.state_dir.join(car_policy::settings::homes::LOST);
            std::fs::write(&lost, "lost").unwrap();
            let there = std::mem::take(&mut settings.0);
            if restarted {
                homes = Homes::new();
            }
            for _ in 0..3 {
                homes.sync(&mut settings, &w.store).unwrap();
            }
            extra.clock.turn(4000.0);
            for run in &mut homes.runs {
                run.engine.tick().unwrap();
            }
            assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 0);
            assert_eq!(field(&w.store, &thread, "state"), "waiting_reset");
            // A person saves a list: the watcher may look before the note of the loss is gone, and after.
            if back {
                settings.0 = there;
            }
            homes.sync(&mut settings, &w.store).unwrap();
            std::fs::remove_file(&lost).unwrap();
            homes.sync(&mut settings, &w.store).unwrap();
            let state = field(&w.store, &thread, "state");
            assert_eq!(state, if back { "waiting_reset" } else { "cancelled" });
            if back {
                homes.runs.clear();
                homes
                    .runs
                    .push(run(&extra, &w.store, &folder_key(&extra.codex())));
                homes.runs[0].engine.tick().unwrap();
                assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
                homes.runs.clear();
            }
        }
    }
}

/// After such a loss is over, taking a home out of Settings cancels what waits there, as ever.
#[test]
fn a_removal_after_the_homes_were_found_again_cancels() {
    let w = World::new("engfix-lost-over", &|_, _, _| Arc::new(Guarded::null()));
    let extra = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut homes = Homes::new();
    let mut settings = With(vec![extra.codex()]);
    let thread = watched(&mut homes, &w, &extra, &extra.codex());
    homes.sync(&mut settings, &w.store).unwrap();
    let lost = w.store.state_dir.join(car_policy::settings::homes::LOST);
    std::fs::write(&lost, "lost").unwrap();
    let there = std::mem::take(&mut settings.0);
    homes.sync(&mut settings, &w.store).unwrap();
    settings.0 = there;
    std::fs::remove_file(&lost).unwrap();
    homes.sync(&mut settings, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "waiting_reset");
    settings.0.clear();
    homes.sync(&mut settings, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
}

#[path = "../../car-control/tests/twin_common/mod.rs"]
mod twin_common;

#[test]
fn restoring_two_homes_one_save_at_a_time_keeps_both_recoveries() {
    let m = twin_common::made("restore-two");
    let w = World::at(&m.folder, BASE, &|_, _, _| Arc::new(Guarded::null()));
    let sides = ["B", "C"].map(|name| Side::at(&m.folder.join(name), BASE));
    let mut all = Vec::new();
    for (i, side) in sides.iter().enumerate() {
        let path = side.codex();
        limit(side, i as u64 + 1, BASE + 3600.);
        run(side, &w.store, &folder_key(&path))
            .engine
            .tick()
            .unwrap();
        all.push(Value::Object(
            [
                ("path".into(), Value::from(path.to_str().unwrap())),
                ("alias".into(), Value::from(format!("Home {i}"))),
            ]
            .into_iter()
            .collect(),
        ));
    }
    let path = m.control.settings_path();
    std::fs::write(&path, "{").unwrap();
    m.control.restore_defaults().unwrap();
    let marker = path.with_file_name(car_policy::settings::homes::LOST);
    assert_eq!(w.store.home_keys().unwrap().len(), 2);
    for count in 1..=2 {
        let changes = Value::Object(
            [("codex_homes".into(), Value::Array(all[..count].to_vec()))]
                .into_iter()
                .collect(),
        );
        m.control.update_settings(&changes).unwrap();
        let mut settings = With(sides[..count].iter().map(Side::codex).collect());
        for _ in 0..2 {
            Homes::new().sync(&mut settings, &w.store).unwrap();
            assert_eq!(w.store.home_keys().unwrap().len(), 2);
        }
        assert_eq!(marker.exists(), count == 1);
    }
}

#[path = "several/stops.rs"]
mod stops;

#[path = "several/retired.rs"]
mod retired;
