//! The same damaged and optional inputs as the scalar readers.
use super::*;

#[test]
fn optional_hint_column_and_unusable_snapshot() {
    for (n, code) in [(1, "usageLimitExceeded"), (2, "weeklyLimitReached")] {
        let (disk, s) = Disk::new(&format!("hint-{n}"));
        disk.stopped(n, code);
        let mut replies = Replies;
        let app = bind(&s, &mut replies);
        let db = disk.db(HISTORY);
        let file = disk.path(n);
        let original = fs::read_to_string(&file).unwrap();
        for mode in ["spent", "high", "low", "old", "huge", "bad", "missing"] {
            let body = match mode {
                "high" => original
                    .replace("percent\":100", "percent\":95")
                    .replace("percent\":105", "percent\":5"),
                "low" => original
                    .replace("percent\":100", "percent\":20")
                    .replace("percent\":105", "percent\":5"),
                "old" => original
                    .replace("1788631000", "1788627000")
                    .replace("1788633000", "1788627000"),
                "huge" => original
                    .replace("1788631000", &"9".repeat(400))
                    .replace("1788633000", &"9".repeat(400)),
                "bad" => original.replace("\"error\":{", "\"error\":null,\"other\":{"),
                _ => original.clone(),
            };
            fs::write(&file, &body).unwrap();
            if mode == "missing" {
                db.execute_batch("ALTER TABLE thread_turns DROP COLUMN rollout_end_byte_offset")
                    .unwrap();
            } else {
                db.execute(
                    "UPDATE thread_turns SET rollout_end_byte_offset=?",
                    [body.len() as i64],
                )
                .unwrap();
            }
            let old = if n == 1 {
                s.reset_hint(&id(n), &turn(n))
            } else {
                s.failure_snapshot(&id(n), &turn(n))
            }
            .unwrap();
            let Look::Failure(f) = app
                .scan(app.scope(), at(DONE))
                .unwrap()
                .items
                .pop()
                .unwrap()
                .look
            else {
                panic!()
            };
            match time(&old, "reset_at") {
                Some(t) => assert!(f.reset.holds(|r| *r == Reset::At(t)), "{mode}"),
                None => assert!(f.reset.why_unknown().is_some(), "{mode}"),
            }
            if mode == "spent" || (mode == "missing" && n == 2) {
                assert!(f.window.holds(|w| w.as_str() == "codex:secondary"))
            }
            if mode == "missing" && n == 1 {
                assert!(f.window.why_unknown().is_some())
            }
        }
    }
}

#[test]
fn duplicate_marker_and_a_marker_free_client() {
    let (disk, s) = Disk::new("client");
    disk.stopped(1, "serverOverloaded");
    disk.later(1, "completed");
    let db = disk.db(HISTORY);
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let req = history(&q(&app, 1), 1);
    let app = app
        .following(
            req.conversation.clone(),
            req.outcome_of.clone().unwrap(),
            Proof::Client(ClientId::read(PRODUCT, CLIENT).unwrap()),
        )
        .unwrap();
    let free = format!(r#"{{"type":"userMessage","content":[],"clientId":"{CLIENT}"}}"#);
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,'first','userMessage',?,7,NULL)",
        (id(1), turn(11), &free),
    )
    .unwrap();
    let h = app.history(&req).unwrap();
    assert_eq!(s.marker_rows(&id(1), CLIENT).unwrap().len(), 1);
    assert!(h.messages.items[0].markers.is_empty());
    assert_eq!(
        h.messages.items[0].client_id.as_ref().unwrap().as_str(),
        CLIENT
    );
    assert!(
        h.outcome
            .needed()
            .unwrap()
            .joined
            .holds(|j| *j == Joined::Nobody)
    );
    let copied =
        format!(r#"{{"type":"userMessage","content":[{{"type":"text","text":"{MARK} {MARK}"}}]}}"#);
    db.execute("UPDATE thread_items SET item_json=?", [copied])
        .unwrap();
    assert_eq!(
        app.history(&req).unwrap().messages.items[0].markers.len(),
        2
    );
    let ambiguous = free.replace("\"content\":[]", r#""clientId":"wrong""#);
    db.execute("UPDATE thread_items SET item_json=?", [ambiguous])
        .unwrap();
    let messages = app.history(&req).unwrap().messages;
    assert!(messages.items[0].client_id.is_none());
    assert_ne!(messages.coverage, Coverage::Whole);
    db.execute_batch("UPDATE thread_items SET item_type='contextCompaction',item_json='{}'")
        .unwrap();
    let old = s.turn_observation(&id(1), &turn(11), CLIENT).unwrap();
    let end = app.history(&req).unwrap().outcome.needed().unwrap();
    assert!(
        end.only_compacted
            .holds(|b| *b && yes(&old, "compaction_only") == Some(*b))
    );
}

#[test]
fn owner_scope_and_the_clock() {
    let (disk, s) = Disk::new("scope");
    disk.stopped(1, "serverOverloaded");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let mut instance = app.discover().unwrap().items.pop().unwrap();
    assert!(
        app.probe(&instance, &CLI.id)
            .unwrap()
            .proves(CLI.evidence)
            .holds(|b| *b)
    );
    let saved = instance.companion;
    instance.companion = Answer::Known(ProcessStamp::with_ticks(2, at(DONE), 134000000000000002));
    assert!(
        app.probe(&instance, &CLI.id)
            .unwrap()
            .proves(CLI.evidence)
            .holds(|b| !*b)
    );
    instance.companion = saved;
    instance.process = Answer::Known(ProcessStamp::new(1, at(DONE + 1)));
    assert!(
        app.probe(&instance, &CLI.id)
            .unwrap()
            .proves(CLI.evidence)
            .holds(|b| !*b)
    );
    let mut ask = q(&app, 1);
    ask.not_older_than = at(DONE + 601);
    assert_eq!(check(&app, &ask).unwrap_err().reason, Reason::STALE);
    let mut old = q(&app, 1);
    old.conversation = Conversation::new(
        Scope {
            root: SPEC.identities.root(&"a".repeat(64)).unwrap(),
            surface: DESKTOP,
        },
        old.conversation.id().clone(),
    )
    .unwrap();
    assert!(app.pending(&old.conversation).is_err());
    assert!(app.history(&history(&old, 1)).is_err());
    assert!(check(&app, &old).is_err());
    let times = std::cell::Cell::new(0);
    let clock = || {
        times.set(times.get() + 1);
        at(DONE + 500 - times.get())
    };
    let mut replies = Replies;
    let back = Codex::bind(&s, RootId::standard(PRODUCT), &mut replies, &clock).unwrap();
    assert_eq!(
        check(&back, &q(&back, 1)).unwrap_err().reason,
        Reason::FROM_LATER
    );
    let key = QuotaKey {
        owner: unknown(),
        pool: POOL,
    };
    assert!(back.usage(back.scope(), &key).is_err());
}

#[test]
fn a_bad_thread_does_not_erase_the_others() {
    let (disk, s) = Disk::new("isolated");
    for n in 1..=3 {
        disk.stopped(n, "serverOverloaded")
    }
    let file = disk.path(2);
    let malformed = fs::read_to_string(&file)
        .unwrap()
        .replace("\"Codex Desktop\"", "[]");
    fs::write(&file, malformed).unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let answers = app.check(&[q(&app, 1), q(&app, 2), q(&app, 3)]);
    assert!(answers[0].is_ok() && answers[1].is_err() && answers[2].is_ok());
    let found = app.scan(app.scope(), at(DONE)).unwrap();
    assert_eq!(
        found
            .items
            .iter()
            .filter(|s| matches!(s.look, Look::Failure(_)))
            .count(),
        2
    );
    assert!(
        found
            .items
            .iter()
            .any(|s| matches!(s.look, Look::Unread(_)))
    );
    let db = disk.db(QUEUE);
    db.execute(
        "INSERT INTO queued_items VALUES(?,'bad','{}',NULL)",
        [id(1)],
    )
    .unwrap();
    assert!(
        app.application()
            .nothing_waits(&q(&app, 1).conversation)
            .why_unknown()
            .is_some()
    );
    assert!(
        app.application()
            .nothing_waits(&q(&app, 3).conversation)
            .holds(|b| *b)
    );
}

#[test]
fn bounds_never_make_a_list_whole() {
    let (disk, s) = Disk::new("limits");
    disk.stopped(1, "serverOverloaded");
    let db = disk.db(QUEUE);
    db.execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<=4096)
        INSERT INTO queued_items SELECT ?,printf('00000000-0000-4000-8000-%012x',i),'{}',NULL FROM n",[id(1)]).unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let found = app.pending(&q(&app, 1).conversation).unwrap();
    assert_eq!(found.items.len(), 4096);
    assert_ne!(found.coverage, Coverage::Whole);
    let (_, partial) = crate::sql::limited(&db, "SELECT zeroblob(200)", &[], 10, 100).unwrap();
    assert!(partial);
}

#[test]
fn rollout_can_disagree_even_at_the_exact_projected_size() {
    use crate::rollout::*;
    let (disk, s) = Disk::new("rollout");
    disk.stopped(1, "serverOverloaded");
    let file = disk.path(1);
    let original = fs::read_to_string(&file).unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let req = q(&app, 1);
    let person =
        "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"new\"}}\n";
    let undo = "{\"type\":\"event_msg\",\"payload\":{\"type\":\"thread_rolled_back\"}}\n";
    for (data, expected) in [
        (original.replace("task_complete", "other"), NO_ANCHOR),
        (format!("{original}{person}"), LATER_MESSAGE),
        (format!("{original}{person}{undo}"), ROLLED_BACK),
        (format!("{original}{{"), ROLLED_BACK),
        (original, NOTHING_LATER),
    ] {
        fs::write(&file, &data).unwrap();
        disk.db(HISTORY)
            .execute(
                "UPDATE thread_history_projection_state SET next_rollout_byte_offset=?",
                [data.len() as i64],
            )
            .unwrap();
        assert_eq!(s.rescan_evidence(&id(1), &turn(1)), expected);
        let answer = check(&app, &req).unwrap().still_stopped();
        match expected {
            NOTHING_LATER => assert!(answer.holds(|v| *v)),
            LATER_MESSAGE => assert!(answer.holds(|v| !*v)),
            _ => assert!(answer.why_unknown().is_some()),
        }
    }
}

#[test]
fn a_large_error_does_not_hide_a_neighbour() {
    let (disk, s) = Disk::new("large");
    for n in 1..=3 {
        disk.stopped(n, "serverOverloaded");
    }
    disk.db(HISTORY)
        .execute(
            "UPDATE thread_turns SET error_json=zeroblob(?) WHERE thread_id=?",
            (crate::values::MAX_SCAN_BYTES as i64 + 1, id(2)),
        )
        .unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let scan = app.scan(app.scope(), at(DONE)).unwrap();
    assert_eq!(scan.items.len(), 3);
    for row in scan.items {
        if row.conversation.id().as_str() == id(2) {
            assert!(matches!(row.look, Look::Unread(_)));
        } else {
            assert!(matches!(row.look, Look::Failure(_)));
        }
    }
}

#[test]
fn new_slot_is_not_new_work() {
    use crate::rollout;
    let (disk, s) = Disk::new("late-part");
    disk.stopped(1, "serverOverloaded");
    let split = |n| {
        disk.path(1)
            .with_file_name(format!("rollout-2026-12-{n:02}-{}_{}.jsonl", id(1), id(n)))
    };
    let current = split(3);
    fs::rename(disk.path(1), &current).unwrap();
    disk.db(STATE)
        .execute(
            "UPDATE threads SET rollout_path=?",
            [current.to_str().unwrap()],
        )
        .unwrap();
    let db = disk.db(HISTORY);
    db.execute("UPDATE thread_turns SET thread_id=?", [id(3)])
        .unwrap();
    db.execute(
        "UPDATE thread_history_projection_state SET thread_id=?",
        [id(3)],
    )
    .unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let original = s.latest(&id(1)).unwrap().unwrap();
    let mut stop = q(&app, 1);
    stop.stop.index = Sequence::new(int(&original, "ordinal").unwrap()).unwrap();
    assert!(check(&app, &stop).unwrap().still_stopped().holds(|v| *v));

    fs::copy(&current, split(2)).unwrap();
    db.execute(
        "INSERT INTO thread_turns VALUES(?,?,'completed',NULL,?,?,4,'prior',NULL)",
        (id(2), turn(11), DONE - 300, DONE - 200),
    )
    .unwrap();
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,'prior','userMessage',?,1,NULL)",
        (id(2), turn(11), r#"{"type":"userMessage","content":[]}"#),
    )
    .unwrap();
    rollout::forget();
    let old = s.turn_observation(&id(1), &turn(11), MARK).unwrap();
    assert!(int(&old, "ordinal").unwrap() > stop.stop.index.get());
    let after = s
        .later_turns(&id(1), &Value::from(stop.stop.index.get()), MARK)
        .unwrap();
    assert!(after.is_empty());
    let h = app.history(&history(&stop, 1)).unwrap();
    assert!(h.messages.items.is_empty());
    assert!(h.outcome.needed().unwrap().position.why_unknown().is_some());
    let mut before = history(&stop, 1);
    before.after.event = EventId::read(PRODUCT, &turn(11)).unwrap();
    before.after.index = Sequence::new(int(&old, "ordinal").unwrap()).unwrap();
    before.outcome_of = TurnId::read(PRODUCT, &turn(1));
    let end = app.history(&before).unwrap().outcome.needed().unwrap();
    assert_eq!(end.outcome, TurnOutcome::Failed);
    assert!(end.position.why_unknown().is_some());
}

#[test]
fn a_copy_cannot_authorize_a_withdrawal() {
    let (disk, s) = Disk::new("copied");
    disk.stopped(1, "serverOverloaded");
    disk.queue(1, 90, MARK);
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let c = q(&app, 1).conversation;
    let own = app.pending(&c).unwrap().items.pop().unwrap();
    disk.queue(1, 91, MARK);
    assert_eq!(s.queued_rows(&id(1), MARK).unwrap().len(), 2);
    assert!(app.withdraw(&own).is_err());
    disk.db(QUEUE)
        .execute(
            "UPDATE queued_items SET payload_json='{' WHERE id=?",
            [id(91)],
        )
        .unwrap();
    assert!(app.withdraw(&own).is_err());
    disk.db(QUEUE)
        .execute(
            "UPDATE queued_items SET payload_json=? WHERE id=?",
            (r#"{"UserInput":{"content":[]}}"#, id(91)),
        )
        .unwrap();
    app.drop_withdrawal(app.withdraw(&own).unwrap());
}
