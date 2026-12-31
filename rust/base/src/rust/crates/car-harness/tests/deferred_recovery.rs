//! The watcher clock, the store and Pause across an early full tick.
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;
use car_codex::{
    documented::{self, Scope, Tables},
    paths::Kind,
    source::LocalSource,
    system::PolicyOs,
};
use car_machine::json::Value;
use car_policy::plug::Guarded;
use car_watcher::join::codex::CodexSource;
use rusqlite::Connection;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
    time::{Duration, SystemTime},
};
use world::{BASE, World};

struct History(PathBuf, AtomicUsize);
impl Tables for History {
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> car_codex::Result<Connection> {
        self.1.fetch_add(1, SeqCst);
        assert_eq!(kind.name, "history");
        let db = Connection::open_in_memory()?;
        db.execute(
            "ATTACH ? AS desktop",
            [self.0.join("thread_history_1.sqlite").to_str().unwrap()],
        )?;
        db.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
            CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json)")?;
        db.execute("INSERT INTO thread_turns SELECT thread_id,turn_id,status,error_json,started_at,completed_at,1.0,first_user_item_id FROM desktop.thread_turns WHERE thread_id=?",[&scope.threads[0]])?;
        db.execute_batch("DETACH desktop; PRAGMA query_only=ON")?;
        Ok(db)
    }
}

static SWITCH: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[path = "deferred_recovery/page_limit.rs"]
mod page_limit;
#[path = "deferred_recovery/service.rs"]
mod service;

#[test]
fn a_deferred_tick_preserves_a_successful_pause_through_restart() {
    let _guard = SWITCH.lock().unwrap_or_else(|p| p.into_inner());
    documented::set_on(true);
    let mut w = World::new("deferred-pause", &|_, _, _| Arc::new(Guarded::null()));
    let id = w.new_conversation();
    let root = w.codex(|db| {
        db.fail_usage(&id, BASE, BASE + 3600.);
        db.root.clone()
    });
    std::fs::OpenOptions::new()
        .write(true)
        .open(root.join("sessions").join(format!("rollout-{id}.jsonl")))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1700000000))
        .unwrap();
    let history = Arc::new(History(root.clone(), AtomicUsize::new(0)));
    let clock = w.clock.clone();
    let src = LocalSource::new(Arc::new(PolicyOs), root.to_str().unwrap(), None)
        .unwrap()
        .with_documented(Some(history.clone()))
        .with_read_clock(Arc::new(move || clock.now()), 1000);
    w.engine.source = Box::new(CodexSource(src.clone()));
    let tick = |w: &mut World, seconds| {
        w.clock.turn(seconds);
        src.begin_documented_look(false);
        w.tick(0.);
    };
    tick(&mut w, 1.);
    let broken = root.join("thread_history_2.sqlite");
    Connection::open(&broken)
        .unwrap()
        .execute_batch("CREATE TABLE thread_turns(thread_id)")
        .unwrap();
    for by in [30., 30., 30., 60.] {
        tick(&mut w, by);
    }
    w.sim.outcome.store(world::QUEUED, SeqCst);
    tick(&mut w, 3700.);
    assert_eq!(w.state(&id).0, "queued");
    w.store.set_enabled(false, w.clock.now()).unwrap();
    w.clock.turn(5.);
    assert!(src.begin_documented_look(true));
    w.watch(0.);
    let record = || w.store.all_records().unwrap().pop().unwrap();
    let row = record();
    assert!(car_machine::pyval::truthy(&row["withdraw_deleted"]));
    let reason = row["withdraw_reason"].clone();
    assert_ne!(reason, Value::from("projection_stale"));
    let since = w.clock.now();
    let before = history.1.load(SeqCst);
    tick(&mut w, 25.);
    let row = w.store.all_records().unwrap().pop().unwrap();
    assert_eq!(row["withdraw_reason"], reason);
    assert!(history.1.load(SeqCst) > before, "due watch was skipped");
    tick(&mut w, 30.);
    assert!(w.engine.fresh_throughout(&id, since));
    std::fs::rename(&broken, root.join("repaired")).unwrap();
    let side = world::Side {
        base: root.parent().unwrap().into(),
        clock: w.clock.clone(),
        sim: w.sim.clone(),
        own: vec![id.clone()],
    };
    w.engine = side.engine(
        &w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    for _ in 0..27 {
        w.watch(5.);
    }
    assert_ne!(w.state(&id).0, "submission_unknown");
    assert_eq!(w.sim.sends.load(SeqCst), 1);
    w.store.set_enabled(true, w.clock.now()).unwrap();
    w.tick(61.);
    if w.sim.sends.load(SeqCst) == 1 {
        let row = w.store.all_records().unwrap().pop().unwrap();
        assert_eq!(row["last_error"], Value::from("thread_submission_cooldown"));
        let next = car_engine::py::or_zero(&row["next_retry_at"]);
        w.tick((next - w.clock.now()).max(60.) + 1.);
    }
    assert_eq!(w.sim.sends.load(SeqCst), 2, "{:?}", w.state(&id));
    documented::set_on(false);
}
