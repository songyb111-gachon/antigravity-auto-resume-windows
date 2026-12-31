//! Each part of a look at Codex has time of its own, and every conversation gets its turn, however long the others are.
use super::*;
use car_codex::source::BreakHistory;
use std::{sync::Mutex, time::Instant};

/// Every walk of one conversation takes this long.
struct Slow {
    db: History,
    clock: world::Clock,
    seconds: f64,
    seen: Mutex<Vec<String>>,
}
impl Tables for Slow {
    fn tables(&self, _: &'static Kind, _: &Scope) -> car_codex::Result<Connection> {
        panic!("missing home deadline")
    }
    fn tables_until(
        &self,
        kind: &'static Kind,
        scope: &Scope,
        _: Instant,
    ) -> car_codex::Result<Connection> {
        self.seen.lock().unwrap().push(scope.threads[0].clone());
        self.clock.turn(self.seconds);
        self.db.tables(kind, scope)
    }
}

struct Home {
    w: World,
    source: LocalSource,
    history: Arc<Slow>,
    ids: Vec<String>,
    root: PathBuf,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Home {
    fn drop(&mut self) {
        documented::set_on(false);
    }
}

impl Home {
    /// `count` conversations stopped by the usage limit, each taking `seconds` to read, and a history nobody can read.
    fn new(name: &str, count: usize, seconds: f64) -> Home {
        let guard = SWITCH.lock().unwrap_or_else(|p| p.into_inner());
        documented::set_on(true);
        let mut w = World::new(name, &|_, _, _| Arc::new(Guarded::null()));
        let mut ids = (0..count).map(|_| w.new_conversation()).collect::<Vec<_>>();
        ids.sort();
        let root = w.codex(|db| {
            for id in &ids {
                db.fail_usage(id, BASE, BASE + 3600.);
            }
            db.root.clone()
        });
        for id in &ids {
            still(&root, id);
        }
        let history = Arc::new(Slow {
            db: History(root.clone(), AtomicUsize::new(0)),
            clock: w.clock.clone(),
            seconds,
            seen: Mutex::default(),
        });
        let mut breaks = BreakHistory::default();
        let source = bind(&w, &root, &history, &mut breaks);
        w.engine.source = Box::new(CodexSource(source.clone()));
        let mut home = Home {
            w,
            source,
            history,
            ids,
            root,
            _guard: guard,
        };
        home.look(1.);
        assert_eq!(home.w.store.all_records().unwrap().len(), count);
        Connection::open(home.root.join("thread_history_2.sqlite"))
            .unwrap()
            .execute_batch("CREATE TABLE thread_turns(thread_id)")
            .unwrap();
        home
    }

    /// A full look `by` seconds after the last one ended, and how long it took.
    fn look(&mut self, by: f64) -> f64 {
        self.w.clock.turn(by);
        self.source.begin_documented_look(false);
        let before = self.w.clock.now();
        self.w.tick(0.);
        self.w.clock.now() - before
    }

    /// The break has stood for a minute and the limit is over.
    fn due(&mut self) {
        for by in [3700., 30., 30.] {
            self.look(by);
        }
    }

    fn sends(&self) -> u64 {
        self.w.sim.sends.load(SeqCst)
    }
}

fn still(root: &std::path::Path, id: &str) {
    std::fs::OpenOptions::new()
        .write(true)
        .open(root.join("sessions").join(format!("rollout-{id}.jsonl")))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1700000000))
        .unwrap();
}

fn bind(
    w: &World,
    root: &std::path::Path,
    history: &Arc<Slow>,
    breaks: &mut BreakHistory,
) -> LocalSource {
    let clock = w.clock.clone();
    LocalSource::new(Arc::new(PolicyOs), root.to_str().unwrap(), None)
        .unwrap()
        .with_documented(Some(history.clone()))
        .with_read_clock(Arc::new(move || clock.now()), 1000)
        .with_break_history(breaks)
}

#[test]
fn every_due_conversation_is_continued_though_one_look_cannot_read_them_all() {
    let mut home = Home::new("slow-home", 5, 7.);
    home.due();
    let mut looks = 0;
    while home.sends() < 5 {
        looks += 1;
        assert!(looks <= 10, "{} of 5 after {looks} looks", home.sends());
        home.look(60.);
    }
    for id in &home.ids {
        assert_ne!(home.w.state(id).0, "waiting_reset");
    }
    for _ in 0..5 {
        home.look(60.);
    }
    assert_eq!(home.sends(), 5, "no conversation is written to twice");
}

#[test]
fn one_conversation_that_needs_most_of_the_time_is_continued() {
    let mut home = Home::new("long-one", 1, 15.);
    home.due();
    for _ in 0..4 {
        home.look(60.);
    }
    assert_eq!(home.sends(), 1);
}

#[test]
fn conversations_that_cannot_be_reached_never_hold_the_one_that_can() {
    let mut home = Home::new("away", 3, 12.);
    for id in &home.ids[..2] {
        home.w.sim.unloaded.lock().unwrap().insert(id.clone());
    }
    home.due();
    for _ in 0..8 {
        home.look(60.);
    }
    assert_eq!(home.sends(), 1);
    assert_ne!(home.w.state(&home.ids[2]).0, "waiting_for_loaded_thread");
}

#[test]
fn what_was_sent_never_uses_up_the_time_of_what_is_due() {
    let mut home = Home::new("in-flight", 3, 12.);
    let last = home.ids[2].clone();
    home.w.sim.unloaded.lock().unwrap().insert(last.clone());
    home.w.sim.outcome.store(world::QUEUED, SeqCst);
    home.due();
    for _ in 0..8 {
        home.look(60.);
    }
    assert_eq!(home.sends(), 2);
    let queued = home
        .ids
        .iter()
        .filter(|id| home.w.state(id).0 == "queued")
        .count();
    assert_eq!(queued, 2, "both are still in Codex's queue");
    home.w.sim.unloaded.lock().unwrap().clear();
    for _ in 0..4 {
        home.look(60.);
    }
    assert_eq!(home.sends(), 3);
}

#[test]
fn a_record_that_is_not_due_costs_codex_nothing_and_another_home_gets_its_turn() {
    let mut other = World::new("due-neighbor", &|_, _, _| Arc::new(Guarded::null()));
    let neighbor = other.new_conversation();
    other.codex(|db| db.fail_usage(&neighbor, BASE, BASE + 3600.));
    other.tick(1.);
    let mut home = Home::new("waiting-home", 4, 19.);
    for by in [30., 30.] {
        home.look(by);
    }
    // The engine is replaced: what is known of the break goes on, and nothing is asked for records still waiting.
    let side = world::Side {
        base: home.root.parent().unwrap().into(),
        clock: home.w.clock.clone(),
        sim: home.w.sim.clone(),
        own: home.ids.clone(),
    };
    home.w.engine = side.engine(
        &home.w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    home.w.engine.source = Box::new(CodexSource(home.source.clone()));
    home.look(60.);
    home.history.seen.lock().unwrap().clear();
    other.clock.turn(3700.);
    for by in [60., 60.] {
        let elapsed = home.look(by);
        assert_eq!(elapsed, 0.);
        other.tick(elapsed);
        assert_eq!(other.sim.sends.load(SeqCst), 1);
    }
    assert!(home.history.seen.lock().unwrap().is_empty());
    assert_eq!(home.sends(), 0);
}
