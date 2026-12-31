//! Real dispatch and store, scripted changes at transport and reader boundaries.
use super::*;
use car_policy::plug::{Alternative, Answer, Hook as PlugResult, Plug, Route, Unloaded};
use std::time::{Duration, SystemTime};

/// The person wrote a minute ago: a file just written is not believed yet.
pub(super) fn age(path: &str) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(60))
        .unwrap();
}

// The file has to be seen unchanged by two looks, so it is seen once here.
fn aged(mut day: Day) -> Day {
    age(&day.source.rollout_path(&day.thread).unwrap().unwrap());
    day.tick(60.);
    day.reads.clear();
    day
}

fn ready() -> Day {
    aged(Day::warm())
}

fn one_broken(file: &str) -> Day {
    let mut day = Day::broken(&[file]);
    let row = day.world.store.get(&day.key).unwrap().unwrap();
    let marker = car_engine::py::text_of(&row, "marker").unwrap();
    for _ in 0..3 {
        day.tick(60.);
        let _ = day.source.foreign_queued(&day.thread, marker);
    }
    assert_eq!(day.source.history_fallback(), file == H);
    assert_eq!(day.source.queue_read_only(), file == Q);
    aged(day)
}

fn enqueue(root: &std::path::Path, id: &str) {
    Connection::open(root.join(QUEUE))
        .unwrap()
        .execute(
            "INSERT INTO queued_items(id,thread_id,payload_json) VALUES('other',?,'{}')",
            [id],
        )
        .unwrap();
}

// Both versions read the queue and then history after refreshing usage.
// Change the world after the server has taken its last sample, before it
// returns the history. A delayed response can outlast the lag interval.
fn during_walk(day: &mut Day, action: Hook) {
    let reads = Arc::downgrade(&day.reads);
    let clock = day.world.clock.clone();
    let pending = Mutex::new(Some(action));
    day.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started"
            && let Some(action) = pending.lock().unwrap().take()
        {
            clock.turn(16.);
            let weak = reads.clone();
            *reads.upgrade().unwrap().usage.lock().unwrap() = Some(Box::new(move || {
                let reads = weak.upgrade().unwrap();
                let n = reads.calls().len();
                *reads.after.lock().unwrap() = Some((n + 2, action));
            }));
        }
    });
}

fn held(day: &mut Day) {
    day.tick(3700.);
    assert_eq!(day.sends(), 0, "{:?}", day.reads.calls());
    let row = day.world.store.get(&day.key).unwrap().unwrap();
    assert_eq!(
        row["last_error"],
        Value::from("released_before_send"),
        "{row:?}"
    );
    assert_eq!(row["attempt_count"], 0.into());
    assert_eq!(row["last_claim_at"], Value::Null);
}

#[test]
fn completed_turn_during_last_walk() {
    let mut day = ready();
    let sim = day.world.sim.clone();
    let id = day.thread.clone();
    let file = day.source.rollout_path(&id).unwrap().unwrap();
    during_walk(
        &mut day,
        Box::new(move || {
            sim.home().complete(&id, RESET + 70.);
            age(&file);
        }),
    );
    held(&mut day);
    day.tick(65.);
    assert_eq!(day.sends(), 0);
    day.tick(65.);
    assert_eq!(day.state(), "superseded_by_user");
    assert_eq!(day.sends(), 0);
}

#[test]
fn input_after_foreign_count_refunds_then_retries() {
    let mut day = ready();
    let root = day.reads.root.clone();
    let id = day.thread.clone();
    during_walk(&mut day, Box::new(move || enqueue(&root, &id)));
    held(&mut day);
    let db = Connection::open(day.reads.root.join(QUEUE)).unwrap();
    assert_eq!(
        db.execute("DELETE FROM queued_items WHERE id='other'", [])
            .unwrap(),
        1
    );
    day.tick(65.);
    assert_eq!(day.sends(), 1);
}

#[test]
fn one_slow_walk_fits_but_cannot_outlive_usage() {
    for (elapsed, launches) in [(19.9, 1), (30.01, 0), (-1., 0)] {
        let mut day = ready();
        let clock = day.world.clock.clone();
        let reads = day.reads.clone();
        during_walk(
            &mut day,
            Box::new(move || {
                assert_eq!(reads.calls().last().unwrap().1, "history");
                reads.clear();
                clock.turn(elapsed);
            }),
        );
        day.tick(3700.);
        assert_eq!(day.sends(), launches, "{elapsed}");
        // Past the look's allowance, or by a clock that went back, nothing more is asked.
        let last = vec![(day.thread, "queue".to_owned()); launches as usize];
        assert_eq!(day.reads.calls(), last);
    }
}

#[test]
fn rollout_length_and_time_are_checked_after_the_last_queue() {
    for change_length in [true, false] {
        let mut day = ready();
        let path = day.source.rollout_path(&day.thread).unwrap().unwrap();
        let reads = Arc::downgrade(&day.reads);
        day.world.engine.log_sink = Box::new(move |_, event, _| {
            if event == "queue_submission_started" {
                let reads = reads.upgrade().unwrap();
                let path = path.clone();
                let at = reads.calls().len() + 3;
                *reads.after.lock().unwrap() = Some((
                    at,
                    Box::new(move || {
                        let file = fs::File::options().write(true).open(path).unwrap();
                        let info = file.metadata().unwrap();
                        let stamp = info.modified().unwrap();
                        if change_length {
                            file.set_len(info.len() + 1).unwrap();
                            file.set_modified(stamp).unwrap();
                        } else {
                            file.set_modified(stamp - Duration::from_secs(1)).unwrap();
                        }
                    }),
                ));
            }
        });
        held(&mut day);
        assert!(day.reads.after.lock().unwrap().is_none());
        assert_eq!(day.reads.calls().last().unwrap().1, "queue");
    }
}

#[test]
fn either_history_proof_blocks_even_without_a_new_head() {
    let mut day = ready();
    day.tick(65.);
    let first = car_machine::domain::ids::short_marker(&"a".repeat(64));
    let other = car_machine::domain::ids::short_marker(&"b".repeat(64));
    let clear = |proof: &str, marker: &str| {
        day.source
            .launch_clear(&day.thread, proof, marker, &mut |_| true, &mut false)
            .unwrap()
    };
    assert!(clear(&first, &other));
    let db = Connection::open(day.reads.root.join(HISTORY)).unwrap();
    db.execute("INSERT INTO thread_items(thread_id,turn_id,item_id,rollout_ordinal,item_type,item_json)
        SELECT thread_id,turn_id,'copy',901,'userMessage',json_object('content',json_array(json_object('type','text','text',?))) FROM thread_turns",
        [&first]).unwrap();
    assert!(!clear(&first, &other));
    assert!(!clear(&other, &first));
}

#[test]
fn a_repaired_file_cannot_replace_the_walk_during_compaction() {
    let mut day = one_broken(H);
    day.world.codex(|db| db.complete(&day.thread, BASE + 100.));
    age(&day.source.rollout_path(&day.thread).unwrap().unwrap());
    let db = Connection::open(day.reads.root.join(HISTORY)).unwrap();
    db.execute_batch(
        "UPDATE thread_items SET item_type='contextCompaction',item_json='{}'
        WHERE turn_id=(SELECT turn_id FROM thread_turns ORDER BY rollout_ordinal DESC LIMIT 1);
        UPDATE thread_turns SET first_user_item_id=NULL WHERE rollout_ordinal>900",
    )
    .unwrap();
    day.tick(65.);
    day.tick(65.);
    day.reads.clear();
    let mut claim = day.world.store.get(&day.key).unwrap().unwrap();
    claim.insert("category".into(), "terminal_invalid".into());
    let marker = car_engine::py::text_of(&claim, "marker").unwrap();
    let engine = &day.world.engine;
    let mut checked = false;
    let clear = engine.source.launch_clear(
        &day.thread,
        marker,
        marker,
        &mut |latest| {
            day.reads.repair();
            db.execute("UPDATE thread_items SET item_type='userMessage'", [])
                .unwrap();
            checked = engine.compacted_since(&claim, latest).unwrap();
            checked
        },
        &mut false,
    );
    assert!(checked);
    assert!(clear);
    assert_eq!(
        day.reads.calls(),
        [(day.thread.clone(), "history".to_owned())]
    );
    let current = engine.source.latest(&day.thread).unwrap().unwrap();
    assert!(!engine.compacted_since(&claim, &current).unwrap());
}

#[test]
fn file_history_and_reduced_queue_still_need_the_final_stamp() {
    let mut day = one_broken(Q);
    let sim = day.world.sim.clone();
    let id = day.thread.clone();
    during_walk(
        &mut day,
        Box::new(move || sim.home().complete(&id, RESET + 70.)),
    );
    held(&mut day);
    assert!(day.reads.after.lock().unwrap().is_none());
    day.tick(65.);
    assert_eq!(day.state(), "superseded_by_user");
}

#[test]
fn file_queue_and_reduced_history_still_need_the_final_queue() {
    let mut day = one_broken(H);
    let root = day.reads.root.clone();
    let id = day.thread.clone();
    let reads = Arc::downgrade(&day.reads);
    day.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            let reads = reads.upgrade().unwrap();
            let (root, id) = (root.clone(), id.clone());
            reads.clear();
            *reads.after.lock().unwrap() = Some((1, Box::new(move || enqueue(&root, &id))));
        }
    });
    held(&mut day);
    assert!(day.reads.after.lock().unwrap().is_none());
    assert_eq!(day.reads.calls(), [(day.thread, "history".to_owned())]);
}

#[derive(Clone)]
struct Opening {
    queued: bool,
    root: PathBuf,
    opened: Arc<AtomicUsize>,
    sent: Arc<AtomicUsize>,
}
impl Plug for Opening {
    fn unloaded(&self, _: &Value) -> PlugResult<Unloaded> {
        Ok(Answer::Is(if self.queued {
            Unloaded::Queued(Alternative::QueueForOpen)
        } else {
            Unloaded::Route(Box::new(self.clone()))
        }))
    }
}
impl Route for Opening {
    fn resume(
        &self,
        id: &str,
        still: Option<&dyn Fn() -> bool>,
        _: Option<&Str>,
        _: Option<&str>,
    ) -> Value {
        self.opened.fetch_add(1, SeqCst);
        enqueue(&self.root, id);
        let sent = still.unwrap()();
        if sent {
            self.sent.fetch_add(1, SeqCst);
        }
        Value::Object(car_engine::py::row(vec![(
            "outcome",
            if sent { "unknown" } else { "not_started" }.into(),
        )]))
    }
}

fn unloaded(day: &mut Day, queued: bool) -> Opening {
    let plug = Opening {
        queued,
        root: day.reads.root.clone(),
        opened: Arc::default(),
        sent: Arc::default(),
    };
    day.world
        .sim
        .unloaded
        .lock()
        .unwrap()
        .insert(day.thread.clone());
    day.world.engine.plug = Arc::new(Guarded::new(Box::new(plug.clone())));
    plug
}

#[test]
fn unloaded_queue_sees_turn_during_preparation() {
    let mut day = ready();
    unloaded(&mut day, true);
    let sim = day.world.sim.clone();
    let id = day.thread.clone();
    let file = day.source.rollout_path(&id).unwrap().unwrap();
    day.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            sim.home().complete(&id, RESET + 70.);
            age(&file);
        }
    });
    held(&mut day);
}

#[test]
fn resume_callback_sees_input_after_opening() {
    let mut day = ready();
    let route = unloaded(&mut day, false);
    day.tick(3700.);
    assert_eq!(
        route.opened.load(SeqCst),
        1,
        "{:?}",
        day.world.state(&day.thread)
    );
    assert_eq!(route.sent.load(SeqCst), 0);
    assert_eq!(
        day.world.store.get(&day.key).unwrap().unwrap()["attempt_count"],
        0.into()
    );
}
