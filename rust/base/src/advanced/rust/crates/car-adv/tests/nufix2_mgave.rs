//! Seat nufix2 (v0.6.27 beta.3; REVIEW-nu11's answer to nu12a's question, NU11-13-DESIGN 2.3): MGAVE reads a Codex
//! history whose `thread_turns` has no byte-bound column (`rollout_end_byte_offset`) as core's reader does - the bound
//! `NULL`, every such turn counted under `offsets_missing` and read up to its file's end - instead of answering BLOCKED
//! "the Codex home's history could not be read" on that engine for good.
//!
//! Each home is a scratch folder of this process's own, removed at the end; the clock is a fixed one; nothing of the
//! machine is read and no engine is started.

use std::path::{Path, PathBuf};

use car_adv::measure::{self, BackendView, Raised, Request, Seams, Timing, World};
use car_adv_machine::vocabulary::Measurement;
use car_machine::json::{Map, Value};

const THREAD: &str = "019a0000-0000-7000-8000-0000000000a1";
const TURN: &str = "019b0000-0000-7000-8000-0000000000b1";
const NOW: f64 = 1_790_000_000.0;

struct Fixed;

impl World for Fixed {
    fn time(&mut self) -> f64 {
        NOW
    }
    fn monotonic(&mut self) -> f64 {
        1000.0
    }
    fn sleep(&mut self, _seconds: f64) {}
    fn uuid4(&mut self) -> String {
        "019c0000-0000-4000-8000-000000000001".to_owned()
    }
}

fn open(home: &Path, name: &str) -> rusqlite::Connection {
    rusqlite::Connection::open(home.join(name)).expect("a database")
}

/// A home with one failed turn whose model stayed at capacity through Codex's retries (the stream_error events in its
/// rollout, then its own task_complete), in a history with the byte-bound column (`bound`) or without it.
fn home(name: &str, bound: bool) -> (PathBuf, PathBuf) {
    let scratch = std::env::temp_dir().join(format!(
        "car-v0627-nufix2-mgave-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&scratch);
    let home = scratch.join("home");
    std::fs::create_dir_all(home.join("sessions")).expect("a scratch home");
    std::fs::create_dir_all(scratch.join("evidence")).expect("an evidence folder");
    let rollout = home
        .join("sessions")
        .join(format!("rollout-2026-12-01T00-00-00-{THREAD}.jsonl"));
    let mut text = format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{THREAD}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\"}}}}\n"
    );
    text.push_str(&format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_started\",\"turn_id\":\"{TURN}\"}}}}\n"
    ));
    for _ in 0..2 {
        text.push_str(
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"stream_error\",\"codex_error_info\":\"server_overloaded\"}}\n",
        );
    }
    text.push_str(&format!(
        "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_complete\",\"turn_id\":\"{TURN}\"}}}}\n"
    ));
    let end = text.len() as i64;
    std::fs::write(&rollout, text).expect("a rollout");
    open(&home, "state_5.sqlite")
        .execute_batch(
            "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)",
        )
        .expect("state");
    open(&home, "state_5.sqlite")
        .execute(
            "INSERT INTO threads VALUES (?1, ?2, 'vscode', 'user', 0, 'paginated')",
            rusqlite::params![THREAD, rollout.to_string_lossy()],
        )
        .expect("a thread");
    let column = if bound {
        ", rollout_end_byte_offset INTEGER"
    } else {
        ""
    };
    let history = open(&home, "thread_history_1.sqlite");
    history
        .execute_batch(&format!(
            "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, status TEXT, error_json TEXT, started_at INTEGER, \
             completed_at INTEGER, rollout_ordinal INTEGER{column}, first_user_item_id TEXT)"
        ))
        .expect("turns");
    history
        .execute(
            "INSERT INTO thread_turns (thread_id, turn_id, status, error_json, started_at, completed_at, rollout_ordinal) \
             VALUES (?1, ?2, 'failed', '{\"codexErrorInfo\":\"serverOverloaded\"}', ?3, ?4, 1)",
            rusqlite::params![THREAD, TURN, NOW as i64 - 86_500, NOW as i64 - 86_400],
        )
        .expect("a failed turn");
    if bound {
        history
            .execute(
                "UPDATE thread_turns SET rollout_end_byte_offset = ?1",
                rusqlite::params![end],
            )
            .expect("its bound");
    }
    (scratch, home)
}

/// `measure mgave` over the home: (the verdict, what it observed).
fn mgave(scratch: &Path, home: &Path) -> (String, Map) {
    let mut seams = Seams {
        backend: Some(BackendView {
            engine_version: Value::from("0.999.0"),
            codex_home: Some(home.to_path_buf()),
            ..BackendView::default()
        }),
        ..Seams::default()
    };
    let evidence = scratch.join("evidence");
    let request = Request {
        versions: None,
        product_version: "0.6.27-beta.3",
        windows_build: Some("10.0.26100"),
        thread: None,
        may_spend: false,
        directory: Some(&evidence),
        timing: Timing::default(),
    };
    let answer: Result<Map, Raised> =
        measure::run(Measurement::Mgave, &mut seams, request, &mut Fixed);
    let answer = match answer {
        Ok(answer) => answer,
        Err(raised) => panic!("mgave raised {raised:?}"),
    };
    let verdict = match answer.get("verdict") {
        Some(Value::Str(word)) => word.as_str().unwrap_or_default().to_owned(),
        other => panic!("no verdict: {other:?}"),
    };
    let observed = match answer.get("observed") {
        Some(Value::Object(seen)) => seen.clone(),
        other => panic!("no observed: {other:?}"),
    };
    (verdict, observed)
}

fn number(seen: &Map, name: &str) -> Value {
    seen.get(name).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_history_without_the_byte_bound_column_is_read_and_answers_as_one_with_it() {
    let (with_scratch, with_home) = home("with", true);
    let (with_verdict, with_seen) = mgave(&with_scratch, &with_home);
    let _ = std::fs::remove_dir_all(&with_scratch);
    let (without_scratch, without_home) = home("without", false);
    let (without_verdict, without_seen) = mgave(&without_scratch, &without_home);
    let _ = std::fs::remove_dir_all(&without_scratch);
    // The case is meaningful: with the column the turn's capacity retries are read and MGAVE passes.
    assert_eq!(with_verdict, "pass", "with the column: {with_seen:?}");
    assert_eq!(number(&with_seen, "offsets_missing"), Value::from(0));
    // Without it the history is read (no BLOCKED "could not be read"), the turn counted as one with no bound, and the
    // answer is the same.
    assert_eq!(
        number(&without_seen, "history_read"),
        Value::Bool(true),
        "without the column: {without_seen:?}"
    );
    assert_eq!(without_verdict, with_verdict, "{without_seen:?}");
    assert_eq!(number(&without_seen, "offsets_missing"), Value::from(1));
    for name in [
        "failed_turns",
        "overloaded_turns",
        "overloaded_after_capacity_retries",
        "retries_seen",
        "rollouts_read",
    ] {
        assert_eq!(
            number(&without_seen, name),
            number(&with_seen, name),
            "{name}"
        );
    }
}

#[test]
fn a_history_without_a_column_mgave_needs_is_still_not_read() {
    let (scratch, home) = home("no-status", true);
    open(&home, "thread_history_1.sqlite")
        .execute_batch("ALTER TABLE thread_turns RENAME COLUMN status TO zz_status")
        .expect("a column renamed");
    let (verdict, seen) = mgave(&scratch, &home);
    let _ = std::fs::remove_dir_all(&scratch);
    assert_eq!(verdict, "blocked");
    assert_eq!(number(&seen, "history_read"), Value::Bool(false));
}
