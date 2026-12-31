//! Ask through the same dyn objects a watcher could pass to the engine,
//! scheduler and controls. Compare to the existing watcher delegates.
use super::*;
use crate::rollout;
use car_policy::classify::failures;

#[test]
fn watcher_scan_and_control_names() {
    let (disk, s) = Disk::new("classify");
    for (i, (code, _)) in failures::CODES.iter().enumerate() {
        disk.stopped(i as i64 + 1, code);
    }
    disk.stopped(60, "weeklyLimitReached");
    disk.stopped(61, "serverOverloaded");
    disk.stopped(62, "serverOverloaded");
    disk.db(STATE)
        .execute("UPDATE threads SET archived=1 WHERE id=?", [id(61)])
        .unwrap();
    disk.db(HISTORY)
        .execute(
            "UPDATE thread_turns SET error_json=? WHERE thread_id=?",
            (
                r#"{"codexErrorInfo":{"type":"serverOverloaded","retryAfterSeconds":75}}"#,
                id(62),
            ),
        )
        .unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies).task_guards(false, true);
    let reader = app.application().reader.unwrap();
    let since = Value::from(DONE);
    let all = failures::CATEGORIES.iter().map(|s| s.to_string()).collect();
    let old = s.latest_failures(&since, &all, true, true).unwrap();
    let observed = reader.scan(app.scope(), at(DONE)).unwrap();
    let listed = reader.list(app.scope()).unwrap();
    let mut count = 0;
    for item in observed.items {
        let key = item.conversation.id().as_str();
        let listing = listed
            .items
            .iter()
            .find(|r| r.conversation == item.conversation)
            .unwrap();
        let old_name = s.identity(key).unwrap();
        assert_eq!(
            listing.label.as_ref().map(SafeLabel::as_str),
            word(&old_name, "name")
        );
        assert_eq!(
            listing.project.as_ref().map(ProjectKey::as_str),
            s.project_key(key).unwrap().as_deref()
        );
        if key == id(61) {
            assert!(listing.eligible.holds(|e| !*e));
            assert!(matches!(item.look, Look::PassedOver(_)));
            let gone = check(&app, &q(&app, 61)).unwrap();
            assert!(gone.owner.holds(|v| *v == Ownership::Gone));
            assert!(s.latest(key).unwrap().is_none());
            continue;
        }
        let Look::Failure(f) = item.look else {
            panic!("{item:?}")
        };
        count += 1;
        let row = old
            .iter()
            .find(|m| word(m, "thread_id") == Some(key))
            .unwrap();
        assert_eq!(Some(f.category.as_str()), word(row, "category"));
        let Some(Value::Object(shape)) = row.get("shape") else {
            panic!()
        };
        assert_eq!(f.code.as_ref().map(NativeCode::as_str), word(shape, "code"));
        assert_eq!(
            SPEC.kind(&f.category).recoverable(),
            failures::is_recoverable(f.category.as_str())
        );
        assert_eq!(
            f.occurrence.identity_at(),
            time(row, "completed_at").unwrap()
        );
        assert_eq!(
            f.occurrence.failed().as_str(),
            word(row, "turn_id").unwrap()
        );
        assert_eq!(
            f.occurrence.position().index.get(),
            int(row, "ordinal").unwrap()
        );
        assert_eq!(
            f.retry_after.map(|d| d.as_secs() as i64),
            int(row, "retry_after")
        );
        assert!(
            f.started_at
                .holds(|start| Some(*start) == time(row, "started_at"))
        );
        let turn = f.occurrence.failed().as_str();
        let old_hint = if f.category.as_str() == "unknown" {
            s.failure_snapshot(key, turn)
        } else {
            s.reset_hint(key, turn)
        }
        .unwrap();
        if matches!(f.category.as_str(), "unknown" | "usage_limit") {
            let t = time(&old_hint, "reset_at").unwrap();
            assert!(f.reset.holds(|r| *r == Reset::At(t)));
            assert!(
                f.window
                    .holds(|w| Some(w.as_str()) == word(&old_hint, "limit_type"))
            );
            assert_eq!(Some(f.uncertain), yes(&old_hint, "uncertain"));
        }
        let old_progress = s.turn_progress(key, turn).unwrap().unwrap();
        assert!(f.progress.holds(|worked| *worked == old_progress));
        let request = CheckRequest {
            conversation: item.conversation.clone(),
            stop: f.occurrence.anchor(),
            not_older_than: at(DONE),
        };
        let checked = reader.check(&[request]).pop().unwrap().unwrap();
        assert!(checked.task.context_tokens.holds(|n| *n == 123));
        assert!(
            checked
                .current
                .holds(|event| event == f.occurrence.failed())
        );
    }
    assert_eq!(count, old.len());
    assert_eq!(count, failures::CODES.len() + 2);
    assert_eq!(SPEC.failures.len(), failures::CATEGORIES.len());
}

#[test]
fn scheduler_looks_for_the_proof_and_the_person() {
    let (disk, s) = Disk::new("scheduler");
    disk.stopped(1, "usageLimitExceeded");
    disk.later(1, "completed");
    let db = disk.db(HISTORY);
    let add = |item: &str, kind: &str, body: &str, place: i64| {
        db.execute(
            "INSERT INTO thread_items VALUES(?,?,?,?,?,?,?)",
            (id(1), turn(11), item, kind, body, place, DONE * 1000),
        )
        .unwrap();
    };
    let marked = format!(
        r#"{{"type":"userMessage","content":[{{"type":"text","text":"{MARK}"}}],"clientId":"{CLIENT}"}}"#
    );
    add("first", "userMessage", &marked, 7);
    add("work", "agentMessage", "{}", 8);
    add(
        "foreign",
        "userMessage",
        r#"{"type":"userMessage","content":[]}"#,
        9,
    );
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let req = history(&q(&app, 1), 1);
    let request = q(&app, 1);
    let old = s.later_turns(&id(1), &Value::from(5), MARK).unwrap();
    let check = check(&app, &request).unwrap();
    assert_eq!(old.len(), 1);
    assert!(
        check
            .current
            .holds(|t| Some(t.as_str()) == word(&old[0], "turn_id"))
    );
    assert!(check.still_stopped().holds(|v| !*v));
    let before = app.history(&req).unwrap().outcome.needed().unwrap();
    assert!(before.joined.why_unknown().is_some());
    let req = HistoryRequest {
        proof: Some(Proof::Marker(Marker::read(PRODUCT, MARK).unwrap())),
        ..req
    };
    let reader = app.application().reader.unwrap();
    for worked in [true, false] {
        if !worked {
            db.execute_batch("UPDATE thread_items SET rollout_ordinal=10 WHERE item_id='work'")
                .unwrap();
        }
        let h = reader.history(&req).unwrap();
        assert_eq!(h.messages.coverage, Coverage::Whole);
        assert_eq!(h.messages.items.len(), 3);
        assert!(
            h.later.needed().unwrap().items[0]
                .first
                .holds(|f| *f == FirstMessage::MatchesProof)
        );
        let first = &h.messages.items[0];
        let rows = s.marker_rows(&id(1), MARK).unwrap();
        assert_eq!(first.markers.len(), rows.len());
        assert_eq!(first.markers[0].as_str(), MARK);
        assert_eq!(
            first.client_id.as_ref().unwrap().as_str(),
            word(&rows[0], "client_id").unwrap()
        );
        assert_eq!(s.marker_rows(&id(1), CLIENT).unwrap(), rows);
        assert!(
            first
                .starts_turn
                .holds(|b| Some(*b) == yes(&rows[0], "starts_turn"))
        );
        let end = h.outcome.needed().unwrap();
        let old = s.turn_observation(&id(1), &turn(11), MARK).unwrap();
        assert_eq!(end.outcome, TurnOutcome::Completed);
        assert!(end.progress.holds(|v| Some(*v) == yes(&old, "progress")));
        assert!(end.joined.holds(|j| *j
            == if worked {
                Joined::AfterWork
            } else {
                Joined::BeforeWork
            }));
        assert_eq!(Some(worked), yes(&old, "progress_before_foreign"));
        assert!(
            end.position
                .holds(|p| Some(p.index.get()) == int(&old, "ordinal"))
        );
    }
    db.execute(
        "INSERT INTO thread_items VALUES(?,NULL,'unplaced','userMessage',?,12,NULL)",
        (id(1), marked),
    )
    .unwrap();
    let list = reader.history(&req).unwrap().messages;
    assert_ne!(list.coverage, Coverage::Whole);
    assert_eq!(
        list.items.iter().filter(|m| !m.markers.is_empty()).count(),
        s.marker_rows(&id(1), MARK).unwrap().len()
    );
    assert!(
        list.items
            .iter()
            .any(|m| m.position.why_unknown().is_some() && !m.markers.is_empty())
    );
}

#[test]
fn queue_edit_and_power_counts() {
    let (disk, s) = Disk::new("power");
    disk.stopped(1, "usageLimitExceeded");
    disk.later(1, "inProgress");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let a = app.application();
    let c = q(&app, 1).conversation;
    assert!(a.nothing_waits(&c).holds(|v| *v));
    disk.queue(1, 90, MARK);
    disk.queue(1, 91, "foreign");
    assert!(a.nothing_waits(&c).holds(|v| !*v));
    let pending = a.pending.unwrap();
    let all = pending.pending(&c).unwrap();
    let old = s.queued_rows(&id(1), MARK).unwrap();
    assert_eq!(
        all.items.len(),
        old.len() + s.foreign_queued(&id(1), MARK).unwrap() as usize
    );
    let ours = all
        .only(|row| row.marker.holds(Option::is_some))
        .needed()
        .unwrap()
        .unwrap();
    assert_eq!(Some(ours.id.as_str()), word(&old[0], "id"));
    assert_eq!(
        ours.client_id.as_ref().map(ClientId::as_str),
        word(&old[0], "client_id")
    );
    let remove = pending.withdraw(ours).unwrap();
    let Undo::Ask(write) = remove.undo() else {
        panic!()
    };
    let body = write
        .body
        .pieces
        .iter()
        .map(|p| match p {
            Piece::Fixed(s) => s.as_str(),
            _ => panic!(),
        })
        .collect::<String>();
    let Ok(msg) = json(&body).into_object() else {
        panic!()
    };
    assert_eq!(
        word(&msg, "method"),
        crate::appserver::PROTOCOL_METHODS.last().copied()
    );
    assert!(app.slot.borrow().open.is_some());
    pending.drop_withdrawal(remove);
    assert!(app.slot.borrow().open.is_none());
    let old = s.queued_fingerprints(&id(1), MARK).unwrap();
    assert!(
        ours.words_hash
            .holds(|h| Some(h.as_str()) == word(&old[0], "words_hash"))
    );
    disk.db(QUEUE)
        .execute(
            "UPDATE queued_items SET payload_json=replace(payload_json,?,'edit '||?) WHERE id=?",
            (MARK, MARK, id(90)),
        )
        .unwrap();
    assert!(pending.withdraw(ours).is_err());
    disk.db(QUEUE)
        .execute(
            "UPDATE queued_items SET payload_json='{}' WHERE id=?",
            [id(90)],
        )
        .unwrap();
    assert!(pending.withdraw(ours).is_err());
    assert_eq!(
        yes(&s.queue_row(&id(1), &id(90), MARK).unwrap(), "has_marker"),
        Some(false)
    );
    let req = ActivityRequest {
        scope: app.scope().clone(),
        since_boot: at(DONE - 100),
        own: vec![c],
    };
    let raw = s
        .activity(
            &[id(1)],
            &Value::Float(now().seconds()),
            &Value::from(3600),
            &Value::from(DONE - 100),
        )
        .unwrap();
    let power = a.activity.unwrap().activity(&req).unwrap();
    assert!(
        power
            .pending
            .holds(|n| Some(i64::from(*n)) == int(&raw, "queued"))
    );
    assert!(
        power
            .running
            .holds(|n| Some(i64::from(*n)) == int(&raw, "running"))
    );
    let running = app.scan(app.scope(), at(DONE)).unwrap();
    let stalled = s
        .stalled_turns(
            &Value::from(DONE),
            &Value::from(60),
            &Value::Float(now().seconds()),
        )
        .unwrap();
    assert_eq!(stalled.len(), 1);
    let run = running
        .items
        .iter()
        .find_map(|s| match &s.look {
            Look::Running(run) => Some(run),
            _ => None,
        })
        .unwrap();
    assert_eq!(Some(run.turn.as_str()), word(&stalled[0], "turn_id"));
    assert!(
        run.moved_at
            .holds(|m| Some(*m) == time(&stalled[0], "moved_at"))
    );
    assert!(
        running
            .items
            .iter()
            .any(|r| matches!(r.look, Look::Running(_)))
    );
    fs::write(disk.path(1), b"half").unwrap();
    assert!(app.activity(&req).unwrap().running.why_unknown().is_some());
}

#[test]
fn split_owner_and_stable_ordinal() {
    let (disk, s) = Disk::new("split");
    disk.stopped(1, "serverOverloaded");
    let part = id(2);
    let path = disk.path(1).with_file_name(format!(
        "rollout-2026-10-14T12-00-00-{}_{part}.jsonl",
        id(1)
    ));
    fs::rename(disk.path(1), &path).unwrap();
    disk.db(STATE)
        .execute(
            "UPDATE threads SET rollout_path=?",
            [path.to_str().unwrap()],
        )
        .unwrap();
    let db = disk.db(HISTORY);
    db.execute("UPDATE thread_turns SET thread_id=?", [&part])
        .unwrap();
    db.execute(
        "UPDATE thread_history_projection_state SET thread_id=?",
        [&part],
    )
    .unwrap();
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let original = s.latest(&id(1)).unwrap().unwrap();
    let obs = app.scan(app.scope(), at(DONE)).unwrap();
    let Look::Failure(f) = &obs.items[0].look else {
        panic!()
    };
    let anchor = f.occurrence.anchor();
    assert_eq!(f.occurrence.conversation().id().as_str(), id(1));
    assert_eq!(Some(anchor.index.get()), int(&original, "ordinal"));
    assert_eq!(i128::from(anchor.index.get()), rollout::SPAN + 5);
    let mut req = q(&app, 1);
    req.stop = anchor;
    assert!(check(&app, &req).unwrap().still_stopped().holds(|v| *v));
}

#[test]
fn configured_kinds_and_adopted_conversations() {
    let (disk, mut source) = Disk::new("kinds");
    let cases = [
        (1, "cli", "cli", "codex-tui", "cli"),
        (2, "vscode", "vscode", "codex_vscode", "ide"),
        (3, "vscode", "vscode", "vscode_agent_host", "agent_host"),
        (4, "vscode", "cli", "codex-tui", "desktop"),
    ];
    for (n, src, first, origin, _) in cases {
        disk.stopped(n, "serverOverloaded");
        let path = disk.path(n);
        let body = fs::read_to_string(&path)
            .unwrap()
            .replace("Codex Desktop", origin)
            .replace("vscode", first);
        fs::write(path, &body).unwrap();
        disk.db(STATE)
            .execute("UPDATE threads SET source=? WHERE id=?", (src, id(n)))
            .unwrap();
        disk.db(HISTORY).execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=? WHERE thread_id=?", (body.len() as i64,id(n))).unwrap();
    }
    for enabled in [false, true] {
        if enabled {
            source
                .session_kinds
                .extend(["cli", "ide", "agent_host"].map(String::from));
        }
        let mut replies = Replies;
        let app = bind(&source, &mut replies);
        let scan = app.scan(app.scope(), at(DONE)).unwrap();
        let list = app.list(app.scope()).unwrap();
        let legacy = source
            .latest_failures(&Value::from(DONE), &Default::default(), false, false)
            .unwrap();
        assert_eq!(legacy.len(), if enabled { 4 } else { 1 });
        for (n, _, _, _, kind) in cases {
            let key = id(n);
            let seen = scan
                .items
                .iter()
                .find(|row| row.conversation.id().as_str() == key)
                .unwrap();
            let listed = list
                .items
                .iter()
                .find(|row| row.conversation == seen.conversation)
                .unwrap();
            assert!(listed.kind.holds(|k| k.as_str() == kind));
            assert!(listed.eligible.holds(|v| *v));
            let expected = legacy
                .iter()
                .any(|row| word(row, "thread_id") == Some(key.as_str()));
            assert_eq!(matches!(seen.look, Look::Failure(_)), expected);
            assert_eq!(check(&app, &q(&app, n)).is_ok(), expected);
        }
    }
}
