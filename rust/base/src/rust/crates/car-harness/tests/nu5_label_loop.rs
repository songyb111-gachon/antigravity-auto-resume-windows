//! v0.6.27 beta.2 (seat nu-a2; NO-UPKEEP-PLAN NU5): the watcher's loop counts the labels of Codex's this version does not
//! know among the conversations it passed over, writes the newest in its self-check note, and says ONE notice per Codex
//! version and label however many looks see it. Run over car-harness's scripted world on a scratch home, no Codex, no
//! window, no real install: what the loop asks of its world is the script's.

use car_machine::json::{Map, Value, from_str};

const T0: f64 = 1_700_000_000.0 + 86_400.0 * 400.0;

fn row(thread: &str, kind: &str, at: f64) -> String {
    format!(
        "{{\"thread_id\": \"{thread}\", \"turn_id\": \"turn-{thread}-{at}\", \"turn\": 1, \"reason\": \"other_kind\", \"kind\": \"{kind}\", \"completed_at\": {at}}}"
    )
}

/// One run: `passed` rows (None: the scenario has none), `looks` ticks of 61 s each. Returns (calls, the note).
fn run(case: &str, passed: Option<Vec<String>>, looks: usize) -> (Vec<Value>, Option<Value>) {
    let home = std::env::temp_dir().join(format!("car-nu5-{}-{case}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("scratch home");
    let mut waits = vec!["{\"fired\": null, \"after\": 61.0}".to_owned(); looks];
    waits.push("{\"fired\": \"stop\"}".to_owned());
    let passed = passed.map_or(String::new(), |rows| {
        format!(", \"passed\": [{}]", rows.join(", "))
    });
    let script = format!(
        "{{\"name\": \"{case}\", \"clock\": {T0}, \"values\": {{}}, \"version\": \"0.6.27-beta.2\", \"waits\": [{}]{passed}}}",
        waits.join(", ")
    );
    let mut request = Map::new();
    request.insert(
        "home".into(),
        Value::from(home.to_str().expect("utf-8 path")),
    );
    request.insert("script".into(), from_str(&script).expect("script"));
    let done = car_harness::watcher::run_loop(&request);
    let Value::Object(done) = &done else {
        panic!("{done:?}")
    };
    let Some(Value::Array(calls)) = done.get("calls") else {
        panic!("no calls: {done:?}")
    };
    let note = std::fs::read_to_string(home.join("config").join("selfcheck.json"))
        .ok()
        .map(|text| from_str(&text).expect("the note is JSON"));
    let calls = calls.clone();
    let _ = std::fs::remove_dir_all(&home);
    (calls, note)
}

fn calls_named(calls: &[Value], name: &str) -> Vec<Value> {
    calls
        .iter()
        .filter(
            |call| matches!(call, Value::Array(parts) if parts.first() == Some(&Value::from(name))),
        )
        .cloned()
        .collect()
}

fn label_of(note: &Option<Value>) -> Option<Map> {
    match note {
        Some(Value::Object(map)) => match map.get("unknown_label") {
            Some(Value::Object(label)) => Some(label.clone()),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn an_unknown_thread_source_is_counted_by_conversation_written_and_told_once_over_three_looks() {
    let (calls, note) = run(
        "unknown",
        Some(vec![
            row("conv-a", "thread_source brand_new", T0 - 300.0),
            row("conv-b", "thread_source brand_new", T0 - 200.0),
            row("conv-b", "thread_source brand_new", T0 - 100.0),
            row("conv-c", "thread_source user", T0 - 50.0),
        ]),
        3,
    );
    let label = label_of(&note).expect("the note has the label");
    assert_eq!(label.get("kind"), Some(&Value::from("thread_source")));
    assert_eq!(label.get("word"), Some(&Value::from("brand_new")));
    assert_eq!(
        label.get("count"),
        Some(&Value::from(2i64)),
        "b's two turns are one conversation"
    );
    assert_eq!(label.get("pointer"), Some(&Value::Bool(false)));
    let notices = calls_named(&calls, "notice");
    assert_eq!(notices.len(), 1, "one notice over three looks: {notices:?}");
    let Value::Array(parts) = &notices[0] else {
        panic!()
    };
    assert_eq!(parts[1], Value::from("unknown_label"));
    let Value::Object(detail) = &parts[2] else {
        panic!()
    };
    assert_eq!(detail.get("word"), Some(&Value::from("brand_new")));
    assert_eq!(parts[3], Value::Bool(false), "never the final toast");
    // The look asks for the last day's turns.
    let asked = calls_named(&calls, "passed_over");
    assert!(!asked.is_empty());
    let Value::Array(first) = &asked[0] else {
        panic!()
    };
    // The clock moves a little before the first look; the day is counted back from it.
    let Value::Float(since) = first[1] else {
        panic!("{first:?}")
    };
    assert!((since - (T0 - 86_400.0)).abs() < 300.0, "{since}");
}

#[test]
fn known_words_and_other_skips_are_counted_for_nothing() {
    let (calls, note) = run(
        "known",
        Some(vec![
            row("a", "thread_source user", T0 - 10.0),
            row("b", "thread_source subagent", T0 - 10.0),
            row("c", "thread_source guardian_review", T0 - 10.0),
            row("d", "originator codex_exec", T0 - 10.0),
            row("e", "source cli", T0 - 10.0),
            row("f", "archived", T0 - 10.0),
        ]),
        2,
    );
    assert!(label_of(&note).is_none(), "{note:?}");
    assert!(calls_named(&calls, "notice").is_empty());
    // The look was still made.
    assert!(!calls_named(&calls, "passed_over").is_empty());
}

#[test]
fn a_scenario_with_no_passed_turns_asks_nothing_and_says_nothing() {
    let (calls, note) = run("none", None, 2);
    assert!(calls_named(&calls, "passed_over").is_empty());
    assert!(calls_named(&calls, "notice").is_empty());
    assert!(label_of(&note).is_none());
}

#[test]
fn a_turn_passed_over_for_another_reason_is_not_a_label() {
    let mut other = row("a", "thread_source brand_new", T0 - 10.0);
    other = other.replace("other_kind", "not_recovered_kind");
    let (calls, note) = run("reason", Some(vec![other]), 2);
    assert!(label_of(&note).is_none());
    assert!(calls_named(&calls, "notice").is_empty());
}
