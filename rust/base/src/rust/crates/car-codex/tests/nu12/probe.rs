//! Exercise the same explicit entry point as the live measurement, with the switch off.
use super::sqlite::*;
use super::*;
use car_codex::documented::{After, LiveProbe, measure};
use rusqlite::Connection;

pub(super) fn run() {
    let world = super::super::World::new("nu12");
    let home = world.0.join("home");
    let exe = world.0.join("bin/codex.exe");
    let check = || {
        assert!(!documented::on());
        let result = measure(
            LiveProbe,
            Arc::new(Clock::default()),
            home.to_str().unwrap(),
            exe.to_str().unwrap(),
            "test",
            ID,
            &After {
                turn_id: turn(1),
                ordinal: START,
            },
            MARK,
        );
        assert!(!documented::on());
        let words = format!("{result:?}");
        for plant in [ID, PRIVATE, MARK, OUR, &turn(1)] {
            assert!(!words.contains(plant));
        }
        assert!(pairing::own_pids().is_empty());
        result
    };
    let history = |n| Connection::open(file(&home, kind("history").unwrap(), n)).unwrap();
    let queue = |n| Connection::open(file(&home, kind("queue").unwrap(), n)).unwrap();
    std::fs::write(home.join("mode"), "1").unwrap();
    create(&home, 1, "completed", None, 2);
    let path = home.join("sessions").join(format!("rollout-{ID}.jsonl"));
    let make_quiet = || {
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(BASE as u64))
            .unwrap();
    };
    make_quiet();
    let initial = history(1);
    // A turn that came later and ended, as a real conversation has it: the file numbers it with a gap and names its last
    // reply, Codex's answer does neither.
    initial
        .execute_batch("ALTER TABLE thread_turns ADD COLUMN final_agent_item_id")
        .unwrap();
    initial
        .execute(
            "UPDATE thread_turns SET rollout_ordinal=rollout_ordinal+36,final_agent_item_id='last',
             status='completed',completed_at=started_at+1 WHERE turn_id=?",
            [turn(2)],
        )
        .unwrap();
    let later = check();
    for name in ["later_turns_after", "progress_after", "marker_rows"] {
        assert_eq!(later.reads[name].status, "equal", "{name}: {later:?}");
    }
    std::fs::remove_file(home.join("calls")).unwrap(); // the next look is the one whose calls are counted
    initial
        .execute_batch("ALTER TABLE thread_turns DROP COLUMN final_agent_item_id")
        .unwrap();
    initial
        .execute("DELETE FROM thread_items WHERE turn_id=?", [turn(2)])
        .unwrap();
    initial
        .execute("DELETE FROM thread_turns WHERE turn_id=?", [turn(2)])
        .unwrap();
    initial
        .execute_batch(
            "CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)",
        )
        .unwrap();
    initial
        .execute(
            "INSERT INTO thread_history_projection_state VALUES(?,?)",
            rusqlite::params![ID, std::fs::metadata(&path).unwrap().len() as i64],
        )
        .unwrap();
    history(1)
        .execute(
            "UPDATE thread_items SET item_json=replace(item_json,?,'')",
            [MARK],
        )
        .unwrap();
    queue(1)
        .execute("DELETE FROM queued_items WHERE id=?", [FOREIGN])
        .unwrap();
    let equal = check();
    let reads = [
        "later_turns_after",
        "progress_after",
        "turn_progress",
        "turn_markers",
        "turn_item_counts",
        "marker_presence",
        "marker_rows",
        "queued_rows",
        "queue_row",
        "foreign_queued",
        "turn_count",
        "latest",
        "turn_observation",
        "projection",
        "projections",
        "reset_hint",
    ];
    for name in reads {
        assert_eq!(equal.reads[name].status, "equal", "{name}: {equal:?}");
    }
    assert_eq!(equal.reads["failure_snapshot"].status, "equal");
    assert_eq!(
        equal.calls,
        std::fs::read_to_string(home.join("calls"))
            .unwrap()
            .lines()
            .filter(|name| name.ends_with("/list"))
            .count() as u64
    );
    assert!(equal.calls > 0 && equal.milliseconds > 0);
    assert_eq!(
        std::fs::read_to_string(home.join("calls"))
            .unwrap()
            .lines()
            .filter(|s| *s == "start")
            .count(),
        1
    );
    for name in ["latest_failures", "passed_over", "queued_fingerprints"] {
        assert_eq!(equal.reads[name].status, "refused");
        assert!(equal.reads[name].reason.is_some());
    }

    // Both scalar and batched comparisons must use the proposed lag, even
    // while the production switch is off and the database is healthy.
    let slow = LiveProbe.measure_with_lag(
        Arc::new(Clock::default()),
        home.to_str().unwrap(),
        exe.to_str().unwrap(),
        "test",
        ID,
        &After {
            turn_id: turn(1),
            ordinal: START,
        },
        MARK,
        u64::MAX,
    );
    for name in ["projection", "projections"] {
        assert_eq!(slow.reads[name].status, "differs", "{name}: {slow:?}");
    }
    initial
        .execute(
            "INSERT INTO thread_turns VALUES(?,?,'inProgress',NULL,?,NULL,?,NULL)",
            rusqlite::params![ID, turn(2), BASE + 4, START + 1],
        )
        .unwrap();
    let running = check();
    for name in ["projection", "projections"] {
        assert_eq!(running.reads[name].status, "differs", "{name}: {running:?}");
    }
    initial
        .execute("DELETE FROM thread_turns WHERE turn_id=?", [turn(2)])
        .unwrap();

    // Codex still serves generation one. Alter each observable in the file generation alone.
    create(&home, 2, "interrupted", None, 3);
    let db = history(2);
    db.execute("UPDATE thread_turns SET status='interrupted'", [])
        .unwrap();
    db.execute(
        "UPDATE thread_items SET item_json=replace(item_json,?1,?2) WHERE turn_id=?3",
        [PRIVATE, MARK, &turn(1)],
    )
    .unwrap();
    db.execute(
        "INSERT INTO thread_items VALUES(?,?,'extra','agentMessage','{}',5)",
        [ID, &turn(1)],
    )
    .unwrap();
    db.execute_batch(
        "CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)",
    )
    .unwrap();
    queue(2)
        .execute(
            "UPDATE queued_items SET id='90000000-0000-7000-8000-000000000008' WHERE id=?",
            [OUR],
        )
        .unwrap();
    let path = home.join("sessions").join(format!("rollout-{ID}.jsonl"));
    let mut lines = std::fs::read_to_string(&path).unwrap();
    lines.push_str(&format!(r#"{{"type":"event_msg","payload":{{"type":"token_count","rate_limits":{{"limit_id":"codex","primary":{{"used_percent":100.0,"resets_at":{}}}}}}}}}
{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"{}","error":{{"codex_error_info":"usage_limit_exceeded"}}}}}}
"#, BASE+3600,turn(1)));
    std::fs::write(&path, &lines).unwrap();
    db.execute_batch("ALTER TABLE thread_turns ADD COLUMN rollout_end_byte_offset")
        .unwrap();
    make_quiet();
    db.execute(
        "INSERT INTO thread_history_projection_state VALUES(?,0)",
        [ID],
    )
    .unwrap();
    let fail = |code: &str| {
        db.execute("UPDATE thread_turns SET status='failed',error_json=?,rollout_end_byte_offset=? WHERE turn_id=?",
            rusqlite::params![format!(r#"{{"codexErrorInfo":"{code}","message":"{PRIVATE}"}}"#),lines.len() as i64,turn(1)]).unwrap();
    };
    fail("usageLimitExceeded");
    let changed = check();
    for name in reads {
        assert_eq!(changed.reads[name].status, "differs", "{name}: {changed:?}");
    }
    fail("unknownProbeTag");
    assert_eq!(check().reads["failure_snapshot"].status, "differs");
    std::fs::write(home.join("mode"), "refuse").unwrap();
    let refused = check();
    for name in reads {
        assert_eq!(refused.reads[name].status, "refused", "{name}");
    }
}
