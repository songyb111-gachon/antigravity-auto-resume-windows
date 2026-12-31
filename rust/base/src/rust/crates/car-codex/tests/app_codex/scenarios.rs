//! Compare the scalar and trait questions again when the same files change.
use super::*;

#[test]
fn label_fingerprint_and_tokens_follow_state_edits() {
    let (disk, s) = Disk::new("task");
    disk.stopped(1, "serverOverloaded");
    let state = disk.db(STATE);
    state
        .execute_batch(
            "ALTER TABLE threads ADD COLUMN model TEXT;
        ALTER TABLE threads ADD COLUMN approval_mode TEXT",
        )
        .unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies).task_guards(true, true);
    let mut previous = None;
    for (name, model, tokens) in [
        ("first\nname".to_owned(), "one", 123),
        ("x".repeat(91), "two", 456),
        ("".into(), "three", -1),
    ] {
        state
            .execute(
                "UPDATE threads SET name=?,model=?,tokens_used=?",
                (name, model, tokens),
            )
            .unwrap();
        let old = s.task_facts(&id(1), true, true).unwrap();
        let facts = check(&app, &q(&app, 1)).unwrap().task;
        let print = facts.print.needed().unwrap();
        assert_eq!(Some(print.as_str()), word(&old, "print"));
        assert_ne!(previous.as_ref(), Some(&print));
        previous = Some(print);
        match int(&old, "tokens") {
            Some(n) => assert!(facts.context_tokens.holds(|v| *v == n as u64)),
            None => assert!(facts.context_tokens.why_unknown().is_some()),
        }
        let listed = app.list(app.scope()).unwrap().items.pop().unwrap();
        let old = s.identity(&id(1)).unwrap();
        assert_eq!(
            listed.label.as_ref().map(SafeLabel::as_str),
            word(&old, "name")
        );
    }
    state.execute_batch("DELETE FROM threads").unwrap();
    assert!(s.latest(&id(1)).unwrap().is_none());
    let check = check(&app, &q(&app, 1)).unwrap();
    assert!(check.owner.holds(|o| *o == Ownership::Gone));
    assert!(check.still_stopped().holds(|v| !*v));
}

#[test]
fn a_finished_turn_can_have_done_nothing() {
    let (disk, s) = Disk::new("outcomes");
    disk.stopped(1, "serverOverloaded");
    disk.later(1, "completed");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let req = history(&q(&app, 1), 1);
    let db = disk.db(HISTORY);
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,'work','reasoning','{}',9,NULL)",
        (id(1), turn(11)),
    )
    .unwrap();
    for kind in [
        "reasoning",
        "contextCompaction",
        "agentMessage",
        "commandExecution",
        "fileChange",
        "mcpToolCall",
    ] {
        db.execute("UPDATE thread_items SET item_type=?", [kind])
            .unwrap();
        let old = s.turn_observation(&id(1), &turn(11), MARK).unwrap();
        let end = app.history(&req).unwrap().outcome.needed().unwrap();
        assert!(end.progress.holds(|v| Some(*v) == yes(&old, "progress")));
        assert!(
            end.only_compacted
                .holds(|v| Some(*v) == yes(&old, "compaction_only"))
        );
        assert!(
            end.ended_at
                .holds(|v| Some(*v) == time(&old, "completed_at"))
        );
    }
    db.execute_batch(
        "DELETE FROM thread_items;
        UPDATE thread_turns SET first_user_item_id=NULL WHERE rollout_ordinal=6",
    )
    .unwrap();
    for (status, answer) in [
        ("failed", TurnOutcome::Failed),
        ("completed", TurnOutcome::Completed),
        ("interrupted", TurnOutcome::Interrupted),
        ("inProgress", TurnOutcome::Running),
    ] {
        db.execute(
            "UPDATE thread_turns SET status=? WHERE rollout_ordinal=6",
            [status],
        )
        .unwrap();
        let old = s.later_turns(&id(1), &Value::from(5), MARK).unwrap();
        assert_eq!(word(&old[0], "status"), Some(status));
        let h = app.history(&req).unwrap();
        let later = h.later.needed().unwrap();
        assert_eq!(later.coverage, Coverage::Whole);
        assert_eq!(later.items.len(), old.len());
        let t = &later.items[0];
        assert!(
            t.turn
                .holds(|id| Some(id.as_str()) == word(&old[0], "turn_id"))
        );
        assert!(t.outcome.holds(|value| *value == answer));
        if status == "inProgress" {
            assert!(t.first.why_unknown().is_some());
        } else {
            assert!(t.first.holds(|first| *first == FirstMessage::Absent));
        }
        assert!(h.messages.items.is_empty());
        let end = h.outcome.needed().unwrap();
        assert_eq!(end.outcome, answer);
        assert!(end.progress.holds(|v| !*v));
        assert!(
            end.position
                .holds(|p| Some(p.index.get()) == int(&old[0], "ordinal"))
        );
        assert!(
            check(&app, &q(&app, 1))
                .unwrap()
                .running
                .holds(|b| *b == (status == "inProgress"))
        );
    }
}

#[test]
fn a_hint_cannot_come_from_a_later_turn_or_a_different_bucket() {
    let (disk, s) = Disk::new("snapshot");
    disk.stopped(1, "weeklyLimitReached");
    let db = disk.db(HISTORY);
    let path = disk.path(1);
    let original = fs::read_to_string(&path).unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let line = original.lines().nth(1).unwrap();
    let late = format!("{}\n{line}\n", original.replace(line, ""));
    let other = original.replace("\"codex\"", "\"premium\"");
    let between=original.replace(line,&format!("{line}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{}\"}}}}",turn(11)));
    for (text, spent) in [
        (other, false),
        (late, false),
        (between, false),
        (original, true),
    ] {
        fs::write(&path, &text).unwrap();
        db.execute(
            "UPDATE thread_turns SET rollout_end_byte_offset=?",
            [text.len() as i64],
        )
        .unwrap();
        let old = s.failure_snapshot(&id(1), &turn(1)).unwrap();
        assert_eq!(car_policy::classify::failures::snapshot_spent(&old), spent);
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
        assert_eq!(f.reset.holds(|r| matches!(r, Reset::At(_))), spent);
        assert!(f.usage_then.why_unknown().is_some());
    }
}
