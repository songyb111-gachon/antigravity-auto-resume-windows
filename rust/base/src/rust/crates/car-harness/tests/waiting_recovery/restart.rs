use super::*;

impl Day {
    fn restart(&mut self) {
        let base = self.reads.root.parent().unwrap().to_owned();
        let side = world::Side {
            base,
            clock: self.world.clock.clone(),
            sim: self.world.sim.clone(),
            own: vec![self.thread.clone()],
        };
        self.source = fixture::source(&self.world, &self.reads.root, self.reads.clone());
        self.world.engine = side.engine(
            &self.world.store,
            Arc::new(Guarded::null()),
            Box::new(|_, _, _| {}),
            Box::new(|_, _| Ok(())),
        );
        self.world.engine.source = Box::new(CodexSource(self.source.clone()));
        self.world.engine.backend = Box::new(Desktop(self.world.sim.clone(), self.reads.clone()));
    }

    fn dispatch(&mut self) {
        let now = self.world.clock.now();
        self.world.codex(|db| db.complete(&self.thread, now));
        let db = Connection::open(self.reads.root.join(HISTORY)).unwrap();
        db.execute(
            "ATTACH ? AS q",
            [self.reads.root.join(QUEUE).to_str().unwrap()],
        )
        .unwrap();
        db.execute("UPDATE thread_items SET item_json=json_set(item_json,'$.content',
          json((SELECT json_extract(payload_json,'$.UserInput.content') FROM q.queued_items)),
          '$.clientId',(SELECT json_extract(payload_json,'$.UserInput.client_id') FROM q.queued_items))
          WHERE item_id=(SELECT first_user_item_id FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal DESC LIMIT 1)",[&self.thread]).unwrap();
        assert_eq!(db.execute("DELETE FROM q.queued_items", []).unwrap(), 1);
        let direct =
            LocalSource::new(Arc::new(PolicyOs), self.reads.root.to_str().unwrap(), None).unwrap();
        let row = self.world.store.all_records().unwrap().pop().unwrap();
        let proof = car_engine::py::text_of(&row, "marker").unwrap();
        if !self.reads.root.join(H).exists() {
            assert_eq!(direct.marker_rows(&self.thread, proof).unwrap().len(), 1);
        }
    }
}

#[test]
fn restart_with_a_claim_and_the_message_already_in_codex() {
    for queued in [true, false] {
        let mut d = Day::warm();
        let state = Connection::open(
            d.reads
                .root
                .parent()
                .unwrap()
                .join("home/config/state.sqlite"),
        )
        .unwrap();
        state
            .execute_batch(
                "CREATE TRIGGER lost BEFORE UPDATE ON interruptions WHEN NEW.state='queued'
            BEGIN SELECT RAISE(ABORT,'stopped after send'); END;",
            )
            .unwrap();
        if queued {
            d.world.sim.outcome.store(world::QUEUED, SeqCst);
        }
        d.tick(3700.);
        assert_eq!(d.sends(), 1);
        assert_eq!(d.state(), "submitting");
        state.execute_batch("DROP TRIGGER lost").unwrap();
        d.restart();
        for _ in 0..5 {
            d.tick(31.);
        }
        assert_eq!(d.sends(), 1);
        if queued {
            d.dispatch();
        }
        d.once();
    }
}

#[test]
fn a_watch_uses_one_snapshot_every_five_seconds() {
    let mut d = Day::warm();
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    assert_eq!(d.sends(), 1);
    assert!(d.world.engine.watch_needed().unwrap());
    d.reads.clear();
    for i in 1..=10 {
        d.world.clock.turn(1.);
        let due = d.source.begin_documented_look(true);
        assert_eq!(due, i % 5 == 0);
        if due {
            d.world.watch(0.);
        }
    }
    assert_eq!(d.reads.calls().len(), 4);
    d.dispatch();
    d.once();
}

#[test]
fn a_user_turn_after_claim_stops_the_launch() {
    let mut d = Day::warm();
    let sim = d.world.sim.clone();
    let thread = d.thread.clone();
    let file = d.source.rollout_path(&thread).unwrap().unwrap();
    d.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            sim.home().complete(&thread, RESET + 70.);
            launch::age(&file);
        }
    });
    d.due();
    assert_eq!(d.sends(), 0);
    assert_eq!(d.state(), "superseded_by_user");
}

#[test]
fn no_second_record_when_the_database_returns() {
    let mut d = Day::warm();
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    d.reads.repair();
    d.tick(61.);
    assert_eq!(d.world.store.all_records().unwrap().len(), 1);
    assert_eq!(d.state(), "queued");
    d.dispatch();
    d.once();
}

#[test]
fn one_result_notification_and_one_terminal_event() {
    let mut d = Day::warm();
    let results = Arc::new(AtomicUsize::new(0));
    let count = results.clone();
    d.world.engine.notify_sink = Box::new(move |event, _| {
        if event == "result" {
            count.fetch_add(1, SeqCst);
        }
        Ok(())
    });
    d.due();
    d.once();
    let events = d.world.store.events(None, None, 200).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|r| r.get("to_state") == Some(&Value::from("recovered")))
            .count(),
        1
    );
    assert_eq!(results.load(SeqCst), 1);
}

#[test]
fn a_compaction_has_order_but_does_not_give_a_new_failure_an_identity() {
    let mut d = Day::broken(&[H]);
    d.world.codex(|db| db.complete(&d.thread, BASE + 100.));
    let db = Connection::open(d.reads.root.join(HISTORY)).unwrap();
    db.execute("UPDATE thread_items SET item_type='contextCompaction',item_json='{}'
        WHERE thread_id=? AND turn_id=(SELECT turn_id FROM thread_turns WHERE thread_id=?1 ORDER BY rollout_ordinal DESC LIMIT 1)",[&d.thread]).unwrap();
    db.execute(
        "UPDATE thread_turns SET first_user_item_id=NULL WHERE thread_id=? AND rollout_ordinal>900",
        [&d.thread],
    )
    .unwrap();
    d.tick(61.);
    let latest = d.source.latest(&d.thread).unwrap().unwrap();
    assert_eq!(latest["ordinal"], Value::Null);
    let mut row = d.world.store.all_records().unwrap().pop().unwrap();
    row.insert("category".into(), Value::from("terminal_invalid"));
    assert!(d.world.engine.compacted_since(&row, &latest).unwrap());
}

#[test]
fn a_watch_after_restart_can_match_an_arrival_before_the_first_full_tick() {
    let mut d = Day::warm();
    d.due();
    d.restart();
    for _ in 0..4 {
        d.world.clock.turn(30.);
        if d.source.begin_documented_look(true) {
            d.world.watch(0.);
        }
    }
    assert_eq!(d.state(), "turn_started");
    d.once();
}

#[test]
fn no_supersession_from_a_missing_ordinal() {
    use car_policy::plug::RecordPurpose;
    let mut d = Day::warm();
    d.world.codex(|db| db.complete(&d.thread, BASE + 100.));
    quiet_rollout(&d.reads.root, &d.thread, BASE + 100.);
    d.tick(65.);
    d.tick(65.);
    let app = d.world.sim.app_identity().unwrap();
    let mut record = d.world.store.all_records().unwrap().pop().unwrap();
    assert_eq!(
        d.source.latest(&d.thread).unwrap().unwrap()["ordinal"],
        Value::Null
    );
    for purpose in [RecordPurpose::Continuation, RecordPurpose::WrapUp] {
        record.insert("purpose".into(), Value::from(purpose.as_str()));
        assert_eq!(
            d.world.engine.record_problem_own(&record, &app),
            Err("SourceError")
        );
    }
}

#[test]
fn a_record_check_after_claim_sees_new_queue_input() {
    use car_policy::plug::{RecordMove, RecordPurpose};
    let mut d = Day::warm();
    let app = d.world.sim.app_identity().unwrap();
    let mut record = d.world.store.all_records().unwrap().pop().unwrap();
    record.insert(
        "purpose".into(),
        Value::from(RecordPurpose::Message.as_str()),
    );
    let marker = car_engine::py::text_of(&record, "marker").unwrap();
    assert_eq!(d.source.foreign_queued(&d.thread, marker).unwrap(), 0);
    Connection::open(d.reads.root.join(QUEUE)).unwrap().execute(
        "INSERT INTO queued_items(id,thread_id,payload_json) VALUES('10000000-0000-4000-8000-000000000124',?,'{}')", [&d.thread]).unwrap();
    assert_eq!(
        d.world.engine.record_problem_own(&record, &app),
        Ok(Some((
            RecordMove::Released,
            "no_newer_user_work",
            "user_input_queued"
        )))
    );
}

#[test]
fn no_power_consent_from_a_broken_database() {
    for files in [&[H], &[Q]] {
        let d = Day::broken(files);
        let activity = d.world.engine.activity(std::slice::from_ref(&d.thread));
        assert_eq!(
            car_policy::settings::poweraction::judge_activity(&Value::Object(activity)),
            Some("codex_unknown")
        );
    }
}
