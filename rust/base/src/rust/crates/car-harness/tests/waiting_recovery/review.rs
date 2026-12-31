use super::*;

impl Day {
    fn after_read(&self, at: usize, hook: impl FnOnce() + Send + 'static) {
        *self.reads.after.lock().unwrap() = Some((at, Box::new(hook)));
    }
}

#[test]
fn final_turn_arrives_during_queue_check() {
    let mut d = Day::warm();
    let sim = d.world.sim.clone();
    let thread = d.thread.clone();
    d.after_read(6, move || sim.home().complete(&thread, RESET + 70.));
    d.tick(3700.);
    assert!(d.reads.after.lock().unwrap().is_none());
    assert_eq!(d.sends(), 0);
}

#[test]
fn final_input_arrives_during_preparation() {
    let mut d = Day::warm();
    let queue = d.reads.root.join(QUEUE);
    let thread = d.thread.clone();
    d.after_read(6, move || {
        Connection::open(queue)
            .unwrap()
            .execute(
                "INSERT INTO queued_items(id,thread_id,payload_json) VALUES('other',?,'{}')",
                [thread],
            )
            .unwrap();
    });
    d.tick(3700.);
    assert!(d.reads.after.lock().unwrap().is_none());
    assert_eq!(d.sends(), 0);
}

#[test]
fn final_marker_arrives_without_a_head_change() {
    let mut d = Day::warm();
    let db = d.reads.root.join(HISTORY);
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let marker = car_engine::py::text_of(&row, "marker").unwrap().to_owned();
    d.after_read(5, move || {
        Connection::open(db).unwrap().execute(
            "INSERT INTO thread_items(thread_id,turn_id,item_id,rollout_ordinal,item_type,item_json)
             SELECT thread_id,turn_id,'receipt',901,'userMessage',json_object('content',json_array(json_object('type','text','text',?))) FROM thread_turns",
            [marker]).unwrap();
    });
    d.tick(3700.);
    assert!(d.reads.after.lock().unwrap().is_none());
    assert_eq!(d.sends(), 0);
}

#[test]
fn expired_or_backwards_final_observation_holds() {
    for step in [30.01, -1.] {
        let mut d = Day::warm();
        let clock = d.world.clock.clone();
        d.after_read(7, move || clock.turn(step));
        d.tick(3700.);
        assert_eq!(d.sends(), 0);
        assert!(d.reads.after.lock().unwrap().is_none());
    }
}

#[test]
fn a_locked_digest_recheck_cannot_delete_a_reduced_row() {
    let mut d = Day::warm();
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    assert_eq!(d.sends(), 1);
    d.world
        .store
        .set_enabled(false, d.world.clock.now())
        .unwrap();
    d.world.clock.turn(65.);
    d.source.begin_documented_look(false);
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    let db = Connection::open(d.reads.root.join(QUEUE)).unwrap();
    db.execute_batch("UPDATE queued_items SET payload_json=json_set(payload_json,'$.UserInput.content[0].text','edited '||json_extract(payload_json,'$.UserInput.content[0].text'))").unwrap();
    let observed = d.source.watched_queue(&d.thread, proof).unwrap();
    assert_eq!(observed.len(), 1);
    assert!(d.source.queue_read_only());
    let known = d
        .source
        .queue_row(
            &d.thread,
            car_engine::py::text_of(&observed[0], "id").unwrap(),
            proof,
        )
        .unwrap();
    assert_eq!(known["read_only"], Value::Bool(true));
    let lock = Connection::open(d.reads.root.join(Q)).unwrap();
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let _ = car_scheduler::watch::guard_queued(&mut d.world.engine, &row, &observed);
    assert_eq!(d.reads.deletes.load(SeqCst), 0);
    assert_eq!(
        db.query_row("SELECT count(*) FROM queued_items", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn a_file_observation_can_still_stop_after_a_busy_digest_read() {
    let mut d = Day::new();
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    assert_eq!(d.sends(), 1);
    d.world
        .store
        .set_enabled(false, d.world.clock.now())
        .unwrap();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    let observed = d.source.watched_queue(&d.thread, proof).unwrap();
    assert_eq!(observed.len(), 1);
    assert!(observed[0].contains_key("words_hash"));
    let lock = Connection::open(d.reads.root.join(Q)).unwrap();
    lock.execute_batch("CREATE TABLE queued_items(id,thread_id,payload_json); BEGIN EXCLUSIVE")
        .unwrap();
    car_scheduler::watch::guard_queued(&mut d.world.engine, &row, &observed).unwrap();
    assert_eq!(d.reads.deletes.load(SeqCst), 1);
    assert!(d.reads.calls().is_empty());
}

// Place the genuine waiting row last in the store read. Its thread sorts
// first or last, so a fixed prefix (either ordering) cannot pass both cases.
#[test]
fn crowded_home_rotates_waiting_conversations() {
    for prefix in ["ffffffff", "00000000"] {
        let mut d = Day::warm();
        let row = d.world.store.all_records().unwrap().pop().unwrap();
        let mut rows = Vec::new();
        for n in 1..=1024 {
            let mut other = row.clone();
            let id = format!(
                "{prefix}-0000-{}-8000-{n:012x}",
                if prefix == "ffffffff" { "4000" } else { "1000" }
            );
            assert_ne!(id, d.thread);
            other.insert("thread_id".into(), Value::from(id.as_str()));
            rows.push(other);
        }
        rows.push(row);
        for by in [3700., 65.] {
            d.world.clock.turn(by);
            d.source.begin_documented_look(false);
            d.source.recorded_turns(&mut rows.iter());
            d.world.tick(0.);
            if d.sends() == 1 {
                break;
            }
        }
        d.once();
    }
}

#[test]
fn crowded_conversation_does_not_block_another() {
    let mut d = Day::warm();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let mut rows = Vec::new();
    let other = d.world.new_conversation();
    d.world.codex(|db| db.complete(&other, BASE + 1.));
    for n in 1..=1025 {
        let mut extra = row.clone();
        extra.insert("thread_id".into(), Value::from(other.as_str()));
        extra.insert(
            "turn_id".into(),
            Value::from(format!("ffffffff-0000-4000-8000-{n:012x}").as_str()),
        );
        rows.push(extra);
    }
    rows.push(row);
    d.world.clock.turn(3700.);
    d.source.begin_documented_look(false);
    d.source.recorded_turns(&mut rows.iter());
    assert!(d.source.latest(&other).is_err());
    d.world.tick(0.);
    d.once();
}

#[test]
fn a_page_budget_failure_has_its_own_reason_and_wait() {
    let d = Day::warm();
    d.world.clock.turn(60.);
    d.source.begin_documented_look(false);
    *d.reads.fault.lock().unwrap() = Some((1, Fault::Pages));
    let reason = d.source.latest(&d.thread).unwrap_err();
    assert_eq!(reason, Error::source("history_page_budget"));
    d.world.clock.turn(60.);
    d.source.begin_documented_look(false);
    assert_eq!(d.source.latest(&d.thread).unwrap_err(), reason);
    assert_eq!(d.reads.calls().len(), 1);
    d.reads.repair();
    assert!(d.source.latest(&d.thread).unwrap().is_some());
    assert!(!d.source.history_fallback());
}

#[test]
fn incomplete_history_walks_have_a_bounded_hourly_cost() {
    let d = Day::warm();
    *d.reads.bad.lock().unwrap() = d.thread.clone();
    let mut attempted = Vec::new();
    for minute in 0..60 {
        d.world.clock.turn(60.);
        d.source.begin_documented_look(false);
        let before = d.reads.calls().len();
        assert!(d.source.latest(&d.thread).is_err());
        if d.reads.calls().len() != before {
            attempted.push(minute);
        }
    }
    assert_eq!(attempted, [0, 1, 3, 7, 15, 30, 45]);
    d.reads.bad.lock().unwrap().clear();
    d.world.clock.turn(60.);
    d.source.begin_documented_look(false);
    assert!(d.source.latest(&d.thread).unwrap().is_some());
}

#[test]
fn retrying_a_failed_walk_never_delays_another_thread() {
    let mut d = Day::warm();
    let other = d.world.new_conversation();
    d.world.codex(|db| db.complete(&other, BASE + 1.));
    *d.reads.bad.lock().unwrap() = other.clone();
    for _ in 0..3 {
        d.world.clock.turn(60.);
        d.source.begin_documented_look(false);
        assert!(d.source.latest(&other).is_err());
        assert!(d.source.latest(&d.thread).unwrap().is_some());
    }
    assert_eq!(
        d.reads
            .calls()
            .iter()
            .filter(|(id, _)| *id == other)
            .count(),
        2
    );
    d.due();
    d.once();
}

#[test]
fn final_transfer_from_file_queue_during_history_read() {
    let mut d = Day::broken(&[H]);
    d.reads.clear();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let marker = car_engine::py::text_of(&row, "marker").unwrap().to_owned();
    let thread = d.thread.clone();
    let file = d.reads.root.join(QUEUE);
    let clock = d.world.clock.clone();
    let sim = d.world.sim.clone();
    let reads = Arc::downgrade(&d.reads);
    let arrivals = Arc::new(AtomicUsize::new(0));
    let count = arrivals.clone();
    d.after_read(2, move || {
        clock.turn(16.);
        let reads=reads.upgrade().unwrap();
        let weak=Arc::downgrade(&reads);
        *reads.usage.lock().unwrap()=Some(Box::new(move || {
            // The first marker check has already run. Our earlier send is
            // visible in the file while usage refreshes.
            Connection::open(&file).unwrap().execute(
                "INSERT INTO queued_items(id,thread_id,payload_json) VALUES('10000000-0000-4000-8000-000000000123',?,json_object('UserInput',json_object('content',json_array(json_object('type','text','text',?)))))",
                (&thread,marker)).unwrap();
            count.fetch_add(1,SeqCst);
            *weak.upgrade().unwrap().after.lock().unwrap()=Some((3,Box::new(move || {
                Connection::open(file).unwrap().execute("DELETE FROM queued_items",[]).unwrap();
                sim.home().complete(&thread,RESET+100.);
            })));
        }));
    });
    d.tick(3700.);
    assert_eq!(arrivals.load(SeqCst), 1);
    assert_eq!(d.sends(), 0);
}

#[test]
fn waiting_asks_codex_nothing_until_the_record_is_due() {
    let mut d = Day::warm();
    for _ in 0..4 {
        d.tick(60.);
    }
    assert_eq!(d.sends(), 0);
    assert_eq!(d.reads.calls(), vec![]);
}

#[test]
fn a_rollout_change_during_the_last_walk_waits_then_recovers() {
    let mut d = Day::warm();
    let root = d.reads.root.clone();
    let thread = d.thread.clone();
    d.after_read(6, move || {
        let file = std::fs::File::options()
            .write(true)
            .open(
                root.join("sessions")
                    .join(format!("rollout-{thread}.jsonl")),
            )
            .unwrap();
        file.set_len(file.metadata().unwrap().len() + 1).unwrap();
        drop(file);
        // Same timestamp, different length. Only a witness from before the
        // history read can distinguish this from an unchanged file.
        quiet_rollout(&root, &thread, BASE);
    });
    d.tick(3700.);
    assert!(d.reads.after.lock().unwrap().is_none());
    assert_eq!(d.sends(), 0);
    d.tick(65.);
    d.once();
}
