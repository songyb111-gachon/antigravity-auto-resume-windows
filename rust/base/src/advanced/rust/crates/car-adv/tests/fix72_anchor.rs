//! Seat fix72 (issue #72): with "Start the 5-hour window early" on, the anchor started its window until the watcher's
//! first recovery claim; from then on every start was refused `(state)`, retried every 5 minutes and skipped with
//! `anchor.skip_state` until the watcher restarted.
//!
//! The cause, end to end in a scratch home: core's claim asks the plug's ledger on core's own connection, and the ledger
//! ATTACHes advanced.sqlite there for the rest of the process (`AdvancedState::attach`); from then on every
//! `BEGIN IMMEDIATE` core takes on that connection reserves advanced.sqlite too. The anchor's start is made inside core's
//! errand guard (one such transaction) and stamps its start on the advanced state's OWN connection - which waits out
//! its 10 s busy time on a lock its own thread holds, fails, and the start is refused "state".
//!
//! Each case below is window_anchor's whole path (advtime's `an`, the probe `diffs_advtime_anchor_claim` runs against the
//! v0.6.26 tag): a reset seen gone by, two idle reads, the start inside core's real errand guard (car-store's, recovery
//! on), the request (a scripted one: no process is started), two running reads. The fixed product starts the window
//! after a claim as it does before one; a Pause that commits first still refuses it.
//!
//! Run: `cargo test --locked -p car-adv --test fix72_anchor` (in src/advanced/rust).

#[path = "../examples/advtime/anchor_ops.rs"]
#[allow(dead_code)]
mod anchor_ops;
#[path = "../examples/advtime/common.rs"]
#[allow(dead_code)]
mod common;
#[path = "../examples/advportfix/gil.rs"]
#[allow(dead_code)]
mod gil;
#[path = "../examples/advtime/wake_ops.rs"]
#[allow(dead_code)]
mod wake_ops;

use std::time::{Duration, Instant};

use car_machine::json::{Map, Value};

const NOW: i64 = 1_800_000_000;
const RECORD: &str = "f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72f72a";
const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn limits(used: f64, reset: i64) -> String {
    format!(
        r#"{{"rateLimitsByLimitId": {{"codex": {{"primary": {{"usedPercent": {used:.1}, "windowDurationMins": 300, "resetsAt": {reset}}}, "secondary": {{"usedPercent": 40.0, "windowDurationMins": 10080, "resetsAt": {week}}}}}}}}}"#,
        week = NOW + 500_000
    )
}

/// The diffs' `full()` path with core's guard; `before` are the steps taken first (a claim, a Pause).
fn case(home: &std::path::Path, before: &str) -> Map {
    let printed = r#"{\"type\": \"thread.started\"}\n{\"type\": \"turn.completed\", \"usage\": {\"input_tokens\": 24000, \"cached_input_tokens\": 12000, \"output_tokens\": 5}}"#;
    let text = format!(
        r#"{{"op": "an", "capability": "window_anchor", "now": {NOW}.0, "home": {home}, "core": true,
            "asked": {{"code": 0, "out": "{printed}", "err": ""}},
            "setup": [["stamp", ["window_anchor", "anchor_seen_reset", {seen}], {{}}]],
            "steps": [{before} ["tick"], ["run"], ["clock", {later}.0], ["tick"], ["run"], ["tick"], ["run"],
                      ["clock", {last}.0], ["tick"], ["run"], ["tick"], ["run"]],
            "script": {{"call:account/read": [{{"account": {{"type": "chatgpt"}}}}],
                        "call:account/rateLimits/read": [{a}, {b}, {c}, {c}]}},
            "python": "", "child": "", "armed": ["window_anchor"]}}"#,
        home = car_machine::json::to_string(
            &Value::Str(home.to_string_lossy().as_ref().into()),
            &car_machine::json::Options::new()
        )
        .expect("the home as JSON"),
        seen = NOW - 120,
        later = NOW + 25,
        last = NOW + 50,
        a = limits(0.0, NOW + 18000),
        b = limits(0.0, NOW + 18025),
        c = limits(1.0, NOW + 18025),
    );
    match car_machine::compat::loads(&text)
        .expect("the case")
        .into_object()
    {
        Ok(map) => map,
        Err(other) => panic!("not an object: {other:?}"),
    }
}

fn scratch(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("car-v0627-fix72-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    home
}

/// (the answers, the log, how long it took) of one case.
fn run(name: &str, before: &str) -> (Vec<Value>, Vec<Value>, Duration) {
    let home = scratch(name);
    let started = Instant::now();
    let found = anchor_ops::answer("an", &case(&home, before))
        .expect("an is an op")
        .expect("the case ran");
    let took = started.elapsed();
    let _ = std::fs::remove_dir_all(&home);
    let field = |name: &str| match &found {
        Value::Object(map) => match map.get(name) {
            Some(Value::Array(items)) => items.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    (field("answers"), field("log"), took)
}

fn entry(words: &[Value]) -> Value {
    Value::Array(words.to_vec())
}

fn began(log: &[Value]) -> usize {
    log.iter()
        .filter(|each| **each == entry(&["begin".into()]))
        .count()
}

fn guards(log: &[Value]) -> Vec<Value> {
    log.iter()
        .filter(|each| matches!(each, Value::Array(items) if items.first() == Some(&Value::from("guard"))))
        .cloned()
        .collect()
}

fn claim_step() -> String {
    format!(r#"["claim", "{RECORD}", "{THREAD}"],"#)
}

#[test]
fn the_anchor_starts_its_window_before_any_claim() {
    let (_, log, _) = run("before", "");
    assert_eq!(
        guards(&log),
        vec![entry(&["guard".into(), true.into()])],
        "{log:?}"
    );
    assert_eq!(began(&log), 1, "the request began: {log:?}");
}

#[test]
fn after_a_claim_the_anchor_still_starts_its_window() {
    let (answers, log, took) = run("after", &claim_step());
    assert_eq!(
        answers.first(),
        Some(&Value::Array(vec![
            false.into(),
            "submission_safe".into(),
            "held".into()
        ])),
        "core's claim asked the plug's ledger (which attached advanced.sqlite) and was held: {answers:?}"
    );
    assert_eq!(
        guards(&log),
        vec![entry(&["guard".into(), true.into()])],
        "{log:?}"
    );
    assert_eq!(
        began(&log),
        1,
        "#72: after a claim the start was refused (state) - its stamp waited on advanced.sqlite, which core's errand \
         guard held reserved through the attach; took {took:?}: {log:?}"
    );
    // A wait on the lock comes every time; a runner whose disk stood still for a while does it once (1.2 s became 13.4 s
    // on 2026-12-25, the start made): so a slow run is taken again, and the wait is there when both are slow.
    let limit = Duration::from_secs(8);
    let took = if took < limit {
        took
    } else {
        run("after-again", &claim_step()).2
    };
    assert!(
        took < limit,
        "the start waited {took:?} (a busy wait on a lock its own thread holds)"
    );
}

#[test]
fn after_a_claim_a_pause_that_commits_first_still_refuses_the_start() {
    let (_, log, _) = run(
        "paused",
        &format!(r#"{} ["enabled", false],"#, claim_step()),
    );
    assert_eq!(
        guards(&log),
        vec![entry(&["guard".into(), false.into()])],
        "{log:?}"
    );
    assert_eq!(began(&log), 0, "nothing began: {log:?}");
}

#[path = "fix72_anchor/permission.rs"]
mod permission;
