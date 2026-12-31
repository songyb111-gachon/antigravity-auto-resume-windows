use super::powertasks::{end_of, judge};
use super::supervise::word;
use car_machine::json::{Map, Value};
use car_machine::vocab_gen::domain_power_vocabulary::PowerTasks;

fn object(fields: &[(&str, &str)]) -> Value {
    let mut map = Map::new();
    for &(name, value) in fields {
        map.insert(name.into(), word(value));
    }
    Value::Object(map)
}

#[test]
fn missing_turn_cannot_authorize_power_after_cancelled_recovery() {
    let thread = "11111111-1111-4111-8111-111111111111";
    let turn = "22222222-2222-4222-8222-222222222222";
    let task = object(&[("thread_id", thread), ("turn_id", turn)]);
    let record = object(&[
        ("thread_id", thread),
        ("turn_id", turn),
        ("interruption_id", "33333333-3333-4333-8333-333333333333"),
        ("state", "cancelled"),
    ]);
    // Turns::status found no row. The person counts failures but excludes interruptions.
    let end = end_of(&task, &[record], &mut |_, _| Ok(Value::Null), None);
    assert_eq!(
        judge(&[word(end)], true, false),
        PowerTasks::Unknown.as_str()
    );
}

/// Its neighbours: a word this version does not know is as unknown as no row; a turn the history knows, whose recovery
/// ended with nothing done, is a failure as before; and one unknown among several is enough.
#[test]
fn only_a_turn_the_history_knows_lets_a_cancelled_recovery_count_as_a_failure() {
    let thread = "11111111-1111-4111-8111-111111111111";
    let turn = "22222222-2222-4222-8222-222222222222";
    let task = object(&[("thread_id", thread), ("turn_id", turn)]);
    let record = object(&[
        ("thread_id", thread),
        ("turn_id", turn),
        ("interruption_id", "33333333-3333-4333-8333-333333333333"),
        ("state", "cancelled"),
    ]);
    let end = |status: Value| {
        end_of(
            &task,
            std::slice::from_ref(&record),
            &mut |_, _| Ok(status.clone()),
            None,
        )
    };
    let failed = end(word("failed"));
    let unknown = end(word("a word of a later Codex"));
    let judged = |ends: &[&'static str]| {
        let ends: Vec<Value> = ends.iter().map(|end| word(end)).collect();
        judge(&ends, true, false)
    };
    assert_ne!(judged(&[failed]), PowerTasks::Unknown.as_str());
    assert_eq!(judged(&[unknown]), PowerTasks::Unknown.as_str());
    assert_eq!(judged(&[failed, unknown]), PowerTasks::Unknown.as_str());
    assert_eq!(judged(&[unknown, failed]), PowerTasks::Unknown.as_str());
}

#[test]
fn missing_expiry_is_not_an_explicit_nonexpiring_credit() {
    let reply = car_machine::compat::loads(
        r#"{"rateLimitsByLimitId":{"codex":{"primary":{
            "usedPercent":100,"windowDurationMins":300,"resetsAt":1800003600}}},
            "rateLimitResetCredits":{"availableCount":1,"credits":[{"status":"available"}]}}"#,
    )
    .unwrap();
    let parsed = crate::codex::credits::parse(&reply).unwrap();
    let field = super::supervise::field;
    assert_eq!(field(&parsed, "credits"), &Value::from(1));
    assert_eq!(field(&parsed, "expiry_known"), &Value::Bool(false));
}

/// Its neighbours: said to never expire is known; one credit of two that does not say is enough to not know.
#[test]
fn a_credit_said_never_to_expire_is_known_and_one_silent_credit_is_not() {
    let known = |credits: &str| {
        let reply = car_machine::compat::loads(&format!(
            r#"{{"rateLimitsByLimitId":{{"codex":{{"primary":{{
                "usedPercent":100,"windowDurationMins":300,"resetsAt":1800003600}}}}}},
                "rateLimitResetCredits":{{"availableCount":2,"credits":[{credits}]}}}}"#
        ))
        .unwrap();
        let parsed = crate::codex::credits::parse(&reply).unwrap();
        super::supervise::field(&parsed, "expiry_known").clone()
    };
    let never = r#"{"status":"available","expiresAt":null}"#;
    let dated = r#"{"status":"available","expiresAt":1900000000}"#;
    let silent = r#"{"status":"available"}"#;
    assert_eq!(known(&format!("{never},{dated}")), Value::Bool(true));
    assert_eq!(known(&format!("{dated},{silent}")), Value::Bool(false));
    assert_eq!(known(&format!("{silent},{never}")), Value::Bool(false));
}

#[cfg(windows)]
#[test]
fn agents_window_is_recognized_once_an_exclusive_reader_leaves() {
    use crate::codex::session::{Channel, Session, SessionError};
    use car_codex::transport::Backend;
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::Arc;

    let home =
        std::env::temp_dir().join(format!("car-v0629-hunt-adve-host-{}", std::process::id()));
    let id = "0a1b2c3d-0001-7000-8000-00000000000a";
    std::fs::create_dir(&home).unwrap();
    let sessions = home.join("sessions");
    std::fs::create_dir(&sessions).unwrap();
    let path = sessions.join(format!("rollout-{id}.jsonl"));
    let db = rusqlite::Connection::open(home.join("state_5.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE threads (id TEXT, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER, history_mode TEXT)").unwrap();
    db.execute(
        "INSERT INTO threads VALUES (?,?,'vscode','user',0,'paginated')",
        [id, path.to_str().unwrap()],
    )
    .unwrap();
    drop(db);
    std::fs::write(
        &path,
        format!(
            r#"{{"type":"session_meta","payload":{{"originator":"vscode_agent_host","id":"{id}"}}}}
"#
        ),
    )
    .unwrap();
    let backend = Backend::new(
        Arc::new(car_codex::system::Platform::new()),
        home.to_str().unwrap(),
        r"C:\no-such-folder\codex.exe",
        false,
        "0.6.29",
    );
    let mut session = Session::new(backend, None, Some("headless_run"), Vec::new())
        .unwrap()
        .for_recovery();
    let params = object(&[("threadId", id)]);
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let _ = session.submit("thread/resume", Some(params.clone()));
    drop(held);
    let direct = car_codex::rollout::requires_vscode(path.to_str().unwrap());
    // No session process or pipe. Getting as far as a write is already a failure.
    let retried = session.submit("thread/resume", Some(params));
    std::fs::remove_dir_all(home).unwrap();
    assert_eq!(direct, Some(true));
    assert_eq!(retried, Err(SessionError::Refused));
}
