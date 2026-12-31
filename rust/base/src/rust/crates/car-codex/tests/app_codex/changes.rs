use super::*;

#[test]
fn native_pair_preserves_a_single_tick() {
    let pair = json(
        r#"{"pid":17,"created":134000000000000000,"server":{"pid":19,"created":134000000000000001}}"#,
    );
    let main = stamp(&pair).unwrap();
    let engine = server(&pair).unwrap();
    assert_eq!((main.pid(), main.ticks()), (17, Some(134000000000000000)));
    assert_eq!(
        (engine.pid(), engine.ticks()),
        (19, Some(134000000000000001))
    );
    let reused = stamp(&json(r#"{"pid":17,"created":134000000000000001}"#)).unwrap();
    assert_eq!(main.started_at(), reused.started_at());
    assert_ne!(main, reused);
    assert!(server(&json(r#"{"server":null}"#)).is_none());
    assert!(stamp(&json(r#"{"pid":0,"created":134000000000000000}"#)).is_none());
}

#[test]
fn exact_preflight_reason() {
    for code in [
        "engine_incompatible",
        "queue_spawn_failed",
        "queue_preflight_failed",
    ] {
        let Ok(reply) = json(&format!(
            r#"{{"outcome":"not_started","error_code":"{code}"}}"#
        ))
        .into_object() else {
            panic!()
        };
        assert_eq!(plans::preflight_fault(&reply).reason, Reason::new(code));
    }
}

#[test]
fn a_missing_order_column_is_a_read_error() {
    let (disk, s) = Disk::new("lost-order");
    disk.stopped(1, "serverOverloaded");
    disk.later(1, "completed");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let req = history(&q(&app, 1), 1);
    assert!(app.history(&req).is_ok());
    assert!(s.turn_observation(&id(1), &turn(11), MARK).is_ok());
    disk.db(HISTORY)
        .execute_batch("ALTER TABLE thread_items DROP COLUMN rollout_ordinal")
        .unwrap();
    assert!(matches!(
        crate::source::observed(
            &disk.db(HISTORY),
            &[id(1)],
            &id(1),
            &turn(11),
            Some(MARK),
            false
        ),
        Err(crate::Error::Sqlite)
    ));
    assert_eq!(
        s.turn_observation(&id(1), &turn(11), MARK),
        Err(crate::Error::unavailable())
    );
    assert!(app.history(&req).is_err());
}

#[test]
fn raw_and_verified_counts_include_work_before_the_anchor() {
    let (disk, s) = Disk::new("proof-counts");
    disk.stopped(1, "serverOverloaded");
    disk.later(1, "completed");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let reader = app.application().reader.unwrap();
    let req = history(&q(&app, 1), 1);
    let c = &req.conversation;
    let proof = Proof::Marker(Marker::read(PRODUCT, MARK).unwrap());
    let counts = || reader.proof_counts(c, &proof).unwrap();
    assert!(counts().copies.holds(|n| *n == Copies::None));
    disk.queue(1, 90, MARK);
    disk.queue(1, 91, "someone");
    let db = disk.db(HISTORY);
    let text = |parts: &str| format!(r#"{{"type":"userMessage","content":[{parts}]}}"#);
    let part = format!(r#"{{"type":"text","text":"{MARK}"}}"#);
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,'prior','userMessage',?,4,NULL)",
        (id(1), turn(1), text(&part)),
    )
    .unwrap();
    assert!(reader.history(&req).unwrap().messages.items.is_empty());
    assert!(counts().copies.holds(|n| *n == Copies::One));
    db.execute(
        "UPDATE thread_items SET item_json=?",
        [text(&format!("{part},{part}"))],
    )
    .unwrap();
    let raw = s.marker_presence(&id(1), MARK).unwrap();
    let both = counts();
    assert!(
        both.raw_history
            .holds(|n| Some(*n as i64) == int(&raw, "history") && *n == 1)
    );
    assert!(
        both.raw_pending
            .holds(|n| Some(*n as i64) == int(&raw, "queue") && *n == 1)
    );
    assert!(both.foreign_pending.holds(|n| *n == 1));
    assert_eq!(s.marker_rows(&id(1), MARK).unwrap().len(), 2);
    assert!(both.copies.holds(|n| *n == Copies::Multiple));
    db.execute(
        "UPDATE thread_items SET item_json=?",
        [text(&format!(r#"{part},{{"type":"bad"}}"#))],
    )
    .unwrap();
    assert!(s.marker_rows(&id(1), MARK).is_err());
    assert!(counts().copies.why_unknown().is_some());
    disk.db(QUEUE)
        .execute_batch("DROP TABLE queued_items")
        .unwrap();
    assert!(counts().raw_pending.why_unknown().is_some());
    assert!(counts().foreign_pending.why_unknown().is_some());
}

#[test]
fn explicit_client_overrides_the_bound_marker() {
    let (disk, s) = Disk::new("request-proof");
    disk.stopped(1, "serverOverloaded");
    disk.later(1, "completed");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let mut req = history(&q(&app, 1), 1);
    let app = app
        .following(
            req.conversation.clone(),
            req.outcome_of.clone().unwrap(),
            Proof::Marker(Marker::read(PRODUCT, MARK).unwrap()),
        )
        .unwrap();
    disk.db(HISTORY)
        .execute(
            "INSERT INTO thread_items VALUES(?,?,'first','userMessage',?,7,NULL)",
            (
                id(1),
                turn(11),
                format!(r#"{{"type":"userMessage","content":[],"clientId":"{CLIENT}"}}"#),
            ),
        )
        .unwrap();
    let first = |r: &HistoryRequest| app.history(r).unwrap().later.needed().unwrap().items[0].first;
    assert!(first(&req).holds(|v| *v == FirstMessage::Other));
    req.proof = Some(Proof::Client(ClientId::read(PRODUCT, CLIENT).unwrap()));
    assert!(first(&req).holds(|v| *v == FirstMessage::MatchesProof));
    let end = app.history(&req).unwrap().outcome.needed().unwrap();
    assert!(end.joined.holds(|j| *j == Joined::Nobody));
    req.proof = Some(Proof::Turn);
    assert!(app.history(&req).is_err());
}

#[test]
fn both_sql_walks_cut_an_oversized_item_before_copying() {
    let (disk, _) = Disk::new("item-limit");
    let db = disk.db(HISTORY);
    let query = "SELECT zeroblob(?) AS item_json";
    let limit = 4 * crate::values::MAX_ITEM_BYTES;
    for size in [8, limit + 1] {
        let params = [crate::sql::Param::Int(size as i64)];
        let old = crate::sql::query(&db, query, &params).unwrap();
        let (bounded, cut) = crate::sql::limited(&db, query, &params, 1, 32).unwrap();
        assert!(!cut);
        for row in [&old[0], &bounded[0]] {
            assert_eq!(
                matches!(row.get("item_json"), crate::sql::Cell::Null),
                size > limit
            );
        }
    }
}
