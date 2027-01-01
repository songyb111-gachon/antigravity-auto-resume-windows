//! The published engine cases with an actual file reader and a relay that records each request.
use crate::{app::*, evening::*};
use car_machine::json::{self, Value};
use serde_json::json;
use std::fs;

pub(super) fn fixture(name: &str) -> std::rc::Rc<Evening> {
    let e = Evening::new(name);
    e.talk.borrow_mut().over = json!({"workspace_uris":"[]"});
    e.files.put_summary(&e.files.summaries(), &e.talk.borrow());
    e
}

fn at(rig: &mut Rig, when: f64) {
    rig.evening.clock.set(when);
    rig.tick();
}

// Replace the fixture before the first scan. The only steps on disk are this attempt's.
fn starting(name: &str, mut talk: Talk) -> Rig {
    let e = fixture(name);
    e.files
        .steps(&talk.id)
        .execute("DELETE FROM steps", [])
        .unwrap();
    fs::write(e.files.transcript(&talk.id), []).unwrap();
    talk.over = json!({"workspace_uris":"[]"});
    e.files.write(&talk);
    e.talk.replace(talk);
    Rig::new(&e)
}

fn first(error: Error) -> Talk {
    Talk::new(1, &[(EVENING, Some(error))])
}

#[test]
fn a_first_limit_and_a_rewound_limit_each_resume_once() {
    for edited in [false, true] {
        let mut rig = starting(
            "turn-zero",
            first(Error::Limit("gemini-pro-orchestrator", RESET)),
        );
        let e = rig.evening.clone();
        if edited {
            let file = e.files.transcript(&id(1));
            let old = json!({"type":"USER_INPUT","source":"USER_EXPLICIT",
                "step_index":0,"created_at":iso(EVENING-90.),"content":"Earlier attempt"});
            fs::write(
                &file,
                format!("{old}\n{}", fs::read_to_string(&file).unwrap()),
            )
            .unwrap();
        }
        rig.tick();
        assert_eq!(rig.state(), "waiting_reset");
        assert_eq!(
            text(&rig.records()[0], "turn_id"),
            event(&id(1), 1).as_str()
        );
        for field in ["blocked_pool", "conversation_pool"] {
            assert_eq!(text(&rig.records()[0], field), "gemini");
        }
        at(&mut rig, RESET - 1.);
        assert!(e.sent.borrow().is_empty());
        for delta in [60., 120., 300., 600., 3600.] {
            at(&mut rig, RESET + delta);
        }
        assert_eq!(rig.state(), "recovered", "{:?}", rig.told());
        let record = &rig.records()[0];
        assert_eq!(text(record, "recovery_turn_id"), event(&id(1), 2).as_str());
        assert_eq!(e.sent.borrow().len(), 1);
        assert!(e.sent.borrow()[0].contains(&text(record, "marker")));
    }
}

#[test]
fn a_first_server_failure_waits_for_live_quota_after_a_limit() {
    let e = fixture("lifted");
    let mut talk = Talk::new(2, &[(EVENING + 25., Some(Error::Server(GEMINI)))]);
    talk.over = json!({"workspace_uris":"[]"});
    e.files.write(&talk);
    e.other.replace(Some(talk));
    e.lifted.set(true);
    e.left.set(None);
    let mut rig = Rig::new(&e);
    rig.tick();
    at(&mut rig, EVENING + 450.);
    assert!(e.sent.borrow().is_empty());
    e.left.set(Some(1.));
    for delta in [1450., 1600., 1800., 2400., 3400.] {
        at(&mut rig, EVENING + delta);
    }
    assert_eq!(*e.requests.borrow(), [id(2).as_str()], "{:?}", rig.told());
    let rows = rig.records();
    let row = rows
        .iter()
        .find(|r| text(r, "thread_id") == id(2).as_str())
        .unwrap();
    assert_eq!(text(row, "category"), "server_5xx");
    for field in ["blocked_pool", "conversation_pool"] {
        assert_eq!(text(row, field), "gemini");
    }
}

#[test]
fn a_plain_error_line_and_a_later_answer_are_not_new_stops() {
    let mut rig = starting("unmeasured", first(Error::Code(999)));
    let e = rig.evening.clone();
    e.files
        .steps(&id(1))
        .execute("DELETE FROM steps WHERE idx=1", [])
        .unwrap();
    let error = json!({"type":"ERROR_MESSAGE","step_index":1,"status":"ERROR","error":"quota"});
    e.files.append(&id(1), format!("{error}\n").as_bytes());
    let mut other = Talk::stopped(2);
    other.push(15, EVENING + 5., "Done", None);
    e.files.write(&other);
    use app_contract::{evidence::Look, ids::Time, traits::Reader};
    let scan = e
        .files
        .desktop()
        .scan(&scope(), Time::new(0.).unwrap())
        .unwrap();
    let later = scan
        .items
        .iter()
        .find(|r| r.conversation == other.conversation())
        .unwrap();
    assert!(matches!(&later.look, Look::PassedOver(p) if p.reason.as_str() == "newer_turn"));
    rig.tick();
    at(&mut rig, RESET + 90.);
    assert!(rig.records().is_empty());
    assert!(e.requests.borrow().is_empty());
}

#[test]
fn a_writer_and_a_running_sibling_do_not_hide_a_due_recovery() {
    let e = fixture("siblings");
    let mut sibling = Talk::stopped(2);
    sibling.over =
        json!({"workspace_uris":"[]","status":"CASCADE_RUN_STATUS_RUNNING","not_fully_idle":1});
    e.files.write(&sibling);
    let writer = e.files.steps(&sibling.id);
    writer
        .execute_batch("BEGIN IMMEDIATE; UPDATE steps SET status=2")
        .unwrap();
    let summary = e.files.summaries();
    let mut rig = Rig::new(&e);
    rig.tick();
    let mut this = e.talk.borrow().clone();
    for (offset, busy) in [(60., true), (180., false)] {
        this.over = if busy {
            sibling.over.clone()
        } else {
            json!({"workspace_uris":"[]"})
        };
        e.files.put_summary(&summary, &this);
        at(&mut rig, RESET + offset);
        if busy {
            assert!(e.requests.borrow().is_empty());
        }
    }
    at(&mut rig, RESET + 600.);
    assert_eq!(*e.requests.borrow(), [id(1).as_str()]);
    writer.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn a_late_marker_belongs_between_two_person_messages() {
    let e = fixture("middle");
    e.relay.set(Relay::Crash);
    let mut rig = Rig::new(&e);
    rig.tick();
    at(&mut rig, RESET + 60.);
    assert_eq!(rig.state(), "submission_unknown");
    let file = e.files.transcript(&id(1));
    let start = fs::read_to_string(&file).unwrap();
    e.arrives("Another question", None);
    let prefix = fs::read_to_string(&file).unwrap();
    e.arrives(&e.sent.borrow()[0], None);
    e.arrives("One more question", None);
    let all = fs::read_to_string(&file).unwrap();
    fs::write(&file, start + all.strip_prefix(&prefix).unwrap()).unwrap();
    at(&mut rig, RESET + 961.);
    assert_eq!(rig.state(), "submission_unknown");
    fs::write(&file, all).unwrap();
    at(&mut rig, RESET + 1862.);
    let row = &rig.records()[0];
    assert_eq!(text(row, "recovery_turn_id"), event(&id(1), 6).as_str());
    assert_eq!(row.get("after_user_work"), Some(&Value::Bool(true)));
    assert_eq!(e.requests.borrow().len(), 1);
}

#[test]
fn the_next_stop_names_its_message_across_a_system_notice() {
    for (ours, kind) in [(true, 101), (true, 15), (false, 101)] {
        let mut rig = starting("notice", first(Error::Limit(GEMINI, RESET)));
        let e = rig.evening.clone();
        e.relay.set(Relay::Crash);
        rig.tick();
        at(&mut rig, RESET + 60.);
        let parent = text(&rig.records()[0], "interruption_id");
        let mut talk = e.talk.borrow().clone();
        let sent = e.sent.borrow();
        let words = if ours { &sent[0] } else { "Another question" };
        talk.push(14, RESET + 61., words, None);
        talk.push(kind, RESET + 62., "Notice", None);
        talk.push(17, RESET + 63., "", Some(Error::Limit(GEMINI, OTHER_RESET)));
        e.files
            .put_steps(&e.files.steps(&talk.id), &talk.steps[2..]);
        e.files.put_lines(&talk, &talk.steps[2..]);
        e.files.put_summary(&e.files.summaries(), &talk);
        at(&mut rig, RESET + 120.);
        at(&mut rig, RESET + 600.);
        let rows = rig.records();
        assert_eq!(rows.len(), 2, "{:?}", rig.told());
        let child = rows
            .iter()
            .find(|r| text(r, "turn_id") == event(&id(1), 4).as_str())
            .unwrap();
        let origin = text(child, "chain_origin_id");
        if ours {
            assert_eq!(text(child, "parent_interruption_id"), parent);
            assert_eq!(origin, parent);
            let previous = rows
                .iter()
                .find(|r| text(r, "interruption_id") == parent)
                .unwrap();
            assert_eq!(
                text(previous, "recovery_turn_id"),
                event(&id(1), 2).as_str()
            );
        } else {
            assert_eq!(origin, text(child, "interruption_id"));
            assert_eq!(child.get("parent_interruption_id"), Some(&Value::Null));
        }
        assert_eq!(e.requests.borrow().len(), 1);
    }
}

#[test]
fn a_servers_retry_info_is_a_floor_for_the_first_wait() {
    let mut rig = starting("retry-info", first(Error::Server(GEMINI)));
    let detail = json!([
        {"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"MODEL_CAPACITY_EXHAUSTED",
         "metadata":{"model":GEMINI}},
        {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"7200s"}
    ]);
    let error = [
        bytes(1, b"Busy"),
        bytes(6, b"sample-1"),
        int(7, 503),
        bytes(10, detail.to_string().as_bytes()),
    ]
    .concat();
    let payload = bytes(24, &bytes(3, &error));
    rig.evening
        .files
        .steps(&id(1))
        .execute("UPDATE steps SET step_payload=? WHERE idx=1", [payload])
        .unwrap();
    let now = rig.evening.clock.get();
    rig.tick();
    assert_eq!(rig.state(), "waiting_backoff");
    let row = &rig.records()[0];
    assert_eq!(text(row, "category"), "server_5xx");
    assert_eq!(text(row, "blocked_pool"), "gemini");
    assert_eq!(row.get("next_retry_at"), Some(&Value::Float(now + 7200.)));
}

#[test]
fn transient_continuations_spend_the_no_progress_budget() {
    let mut rig = starting("no-progress", first(Error::Server(GEMINI)));
    rig.evening.lifted.set(true);
    rig.evening.relay.set(Relay::Fails);
    let values =
        json::from_str(r#"{"retry_timing":"custom","retry_wait_1":"m1","retry_wait_2":"m30"}"#)
            .unwrap();
    rig.engine.apply_policy(&values, None);
    rig.tick();
    let origin = text(&rig.records()[0], "interruption_id");
    for delta in [400., 405., 450., 600.] {
        at(&mut rig, EVENING + delta);
    }
    let rows = rig.records();
    assert_eq!(rows.len(), 2, "{:?}", rig.told());
    let child = rows
        .iter()
        .find(|r| text(r, "interruption_id") != origin)
        .unwrap();
    assert_eq!(text(child, "parent_interruption_id"), origin);
    assert_eq!(child.get("no_progress_count"), Some(&Value::from(1)));
    let Some(Value::Float(seen)) = child.get("detected_at") else {
        panic!()
    };
    assert_eq!(
        child.get("next_retry_at"),
        Some(&Value::Float(seen + 1800.))
    );
    for n in 1..=14 {
        at(&mut rig, EVENING + f64::from(n) * 2000.);
    }
    let records = rig.records();
    assert!(records.iter().all(|r| text(r, "chain_origin_id") == origin));
    assert_eq!(rig.evening.sent.borrow().len(), 3, "{:?}", rig.told());
}

#[test]
fn a_temporary_stop_cannot_use_an_empty_live_window() {
    let mut rig = starting("live-empty", first(Error::Server(GEMINI)));
    let e = rig.evening.clone();
    e.lifted.set(true);
    e.left.set(Some(0.));
    rig.tick();
    at(&mut rig, EVENING + 450.);
    assert_eq!(rig.state(), "waiting_for_usage");
    assert_eq!(text(&rig.records()[0], "last_error"), "usage_unavailable");
    assert!(e.requests.borrow().is_empty());
    // This meter gives an empty five-hour window its full five hours.
    e.left.set(Some(0.4));
    for delta in [18451., 18500., 19000.] {
        at(&mut rig, EVENING + delta);
    }
    assert_eq!(e.requests.borrow().len(), 1, "{:?}", rig.told());
}

#[test]
fn notices_and_skips_are_once_per_turn() {
    for (code, reason, notify) in [
        (401, "", true),
        (7, "", true),
        (3, "", true),
        (15, "", true),
        (403, "VALIDATION_REQUIRED", true),
        (403, "PREPAID_BALANCE_EXHAUSTED", true),
        (400, "MODEL_NOT_FOUND", true),
        (429, "NON_RETRYABLE_QUOTA_EXCEEDED", true),
        (1, "", false),
        (999, "", false),
    ] {
        let e = fixture("terminal");
        let other = Talk::new(2, &[(EVENING, Some(Error::Code(code)))]);
        e.files.write(&other);
        if !reason.is_empty() {
            let details =
                json!([{"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":reason}]);
            let error = [
                bytes(1, b"Sample"),
                bytes(6, b"sample-1"),
                int(7, code),
                bytes(10, details.to_string().as_bytes()),
            ]
            .concat();
            e.files
                .steps(&other.id)
                .execute(
                    "UPDATE steps SET step_payload=? WHERE idx=1",
                    [bytes(24, &bytes(3, &error))],
                )
                .unwrap();
        }
        let mut rig = Rig::new(&e);
        let values = json::from_str(
            r#"{"notifications":true,"notify_needs_you":true,
            "notify_needs_you_auth":true,"notify_needs_you_policy":true,
            "notify_needs_you_invalid":true,"notify_needs_you_failure":true}"#,
        )
        .unwrap();
        rig.engine.apply_policy(&values, None);
        for _ in 0..3 {
            rig.tick();
        }
        let log = rig.log.borrow();
        let count = |name: &str| log.iter().filter(|s| *s == name).count();
        assert_eq!(
            count("needs_you_notice"),
            usize::from(notify),
            "{code} {reason} {log:?}"
        );
        if !notify {
            assert_eq!(count("not_taken_up"), 1, "{log:?}");
        }
        assert_eq!(rig.records().len(), 1);
        assert_eq!(text(&rig.records()[0], "thread_id"), id(1).as_str());
    }
}

#[test]
fn a_changed_workspace_holds_until_released() {
    let e = fixture("changed-head");
    let work = e.files.scene.root.join("repo");
    let git = work.join(".git");
    fs::create_dir_all(&git).unwrap();
    let branch =
        |name: &str| fs::write(git.join("HEAD"), format!("ref: refs/heads/{name}\n")).unwrap();
    branch("main");
    e.talk.borrow_mut().over = json!({"workspace_uris":work});
    e.files.put_summary(&e.files.summaries(), &e.talk.borrow());
    let mut rig = Rig::new(&e);
    let guard = |rig: &mut Rig, action: &str| {
        let values =
            json!({"task_changed_guard":action,"notifications":true,"notify_starting":true});
        rig.engine
            .apply_policy(&json::from_str(&values.to_string()).unwrap(), None);
    };
    guard(&mut rig, "hold");
    rig.tick();
    branch("other");
    at(&mut rig, RESET + 400.);
    assert!(e.sent.borrow().is_empty());
    let row = &rig.records()[0];
    assert_eq!(text(row, "hold"), "workspace_changed");
    guard(&mut rig, "tell");
    rig.store
        .release_hold(
            &text(row, "interruption_id"),
            id(1).as_str(),
            e.clock.get(),
            "gui",
        )
        .unwrap();
    branch("third");
    at(&mut rig, RESET + 460.);
    assert_eq!(e.sent.borrow().len(), 1);
}

#[test]
fn stop_time_can_arrive_late_without_opening_a_second_record() {
    for late in [false, true] {
        let e = fixture("stop-time");
        let db = e.files.steps(&id(1));
        if late {
            db.execute("UPDATE steps SET metadata=NULL WHERE idx=3", [])
                .unwrap();
        }
        let mut rig = Rig::new(&e);
        rig.tick();
        let rows = rig.records();
        let expected = car_machine::domain::ids::interruption_id(
            &Value::from(id(1).as_str()),
            &Value::from(event(&id(1), 3).as_str()),
            &Value::Float(EVENING),
            &Value::from(3),
            &Value::from(e.key()),
        )
        .unwrap();
        let row = &rows[0];
        assert_eq!(text(row, "interruption_id"), expected);
        let completed = if late { EVENING } else { EVENING + 2. };
        assert_eq!(row.get("completed_at"), Some(&Value::Float(completed)));
        db.execute(
            "UPDATE steps SET metadata=? WHERE idx=3",
            [bytes(1, &int(1, EVENING as u64 + 5))],
        )
        .unwrap();
        rig.tick();
        assert_eq!(rig.records().len(), 1);
        assert_eq!(
            rig.records()[0].get("completed_at"),
            row.get("completed_at")
        );
        rig.store
            .cancel_interruption(&expected, e.clock.get(), "gui")
            .unwrap();
        at(&mut rig, RESET + 90.);
        assert_eq!(rig.state(), "cancelled");
        assert!(e.sent.borrow().is_empty());
    }
}

#[test]
fn pool_names_are_validated_in_a_fresh_store() {
    let e = fixture("pool-schema");
    let mut rig = Rig::new(&e);
    assert_eq!(rig.store.schema_version().unwrap(), 6);
    assert_eq!(rig.store.readable_from().unwrap(), 5);
    let db = rusqlite::Connection::open(e.files.scene.root.join("state/state.sqlite")).unwrap();
    let mark: i64 = db
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mark, 0x4341_0605);
    rig.tick();
    for field in ["conversation_pool", "blocked_pool"] {
        assert_eq!(text(&rig.records()[0], field), "gemini");
        let patch = [(field.into(), Value::from("claude_gpt"))]
            .into_iter()
            .collect();
        let key = text(&rig.records()[0], "interruption_id");
        assert!(rig.store.update(&key, &patch, &Default::default()).is_err());
        let change = format!("UPDATE interruptions SET {field}='bogus'");
        assert_eq!(
            db.execute(&change, []).unwrap_err().sqlite_error_code(),
            Some(rusqlite::ErrorCode::ConstraintViolation)
        );
    }
}

#[test]
fn a_keyless_submission_is_outside_the_named_home() {
    for state in ["submitting", "queued", "submission_unknown"] {
        let e = fixture("old-key");
        e.keyless.set(true);
        e.relay.set(if state == "queued" {
            Relay::Sends
        } else {
            Relay::Crash
        });
        let mut rig = Rig::new(&e);
        rig.tick();
        at(&mut rig, RESET + 60.);
        if state == "submitting" {
            let db =
                rusqlite::Connection::open(e.files.scene.root.join("state/state.sqlite")).unwrap();
            assert_eq!(
                db.execute("UPDATE interruptions SET state='submitting'", [])
                    .unwrap(),
                1
            );
        }
        let before = rig.records();
        assert_eq!(rig.state(), state);
        drop(rig);
        e.keyless.set(false);
        e.relay.set(Relay::Sends);
        e.arrives("A later question", None);
        let mut named = Rig::new(&e);
        at(&mut named, RESET + 960.);
        assert_eq!(named.records(), before);
        assert_eq!(e.requests.borrow().len(), 1);
    }
}
