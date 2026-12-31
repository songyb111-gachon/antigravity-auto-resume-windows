use super::wait_sample;
use rusqlite::Connection;

#[test]
fn all_wait_streams_only_eligible_records_and_confirmed_progress() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE threads(thread_id TEXT, enabled INTEGER);
    INSERT INTO threads VALUES ('off',0);
    CREATE TABLE interruptions(home_key TEXT DEFAULT '',thread_id TEXT DEFAULT 'on',state TEXT DEFAULT 'waiting_for_app',
        last_error TEXT DEFAULT 'app_server_unmatched', cancel_requested INTEGER DEFAULT 0,
        hold TEXT, not_before REAL, reset_at REAL, next_retry_at REAL DEFAULT 0, gate_eval_at REAL,
        turn_started_at REAL, submitted_at REAL);
    INSERT INTO interruptions(thread_id) VALUES ('off');
    INSERT INTO interruptions(cancel_requested) VALUES (1);
    INSERT INTO interruptions(hold) VALUES ('person');
    INSERT INTO interruptions(not_before) VALUES (1001);
    INSERT INTO interruptions(reset_at) VALUES (1001),(996);
    INSERT INTO interruptions(next_retry_at) VALUES (2000);
    INSERT INTO interruptions(state,submitted_at) VALUES ('submitted',999);
    INSERT INTO interruptions(state,turn_started_at) VALUES ('recovered',900);
    INSERT INTO interruptions(next_retry_at,gate_eval_at) VALUES (1030,1000);
    INSERT INTO interruptions(last_error) VALUES ('offline'),(NULL);",
    )
    .unwrap();
    let mut seen = Vec::new();
    let success = wait_sample(&db, 1000., 5., |_, _, reason| seen.push(reason.to_owned())).unwrap();
    seen.sort();
    assert_eq!(seen, ["", "app_server_unmatched", "offline"]);
    assert_eq!(success, 900.);
}
