//! Usage from the output of `agy`, as bytes, and from the stops the conversations themselves tell of.
mod app;
mod world;
use antigravity_io::data::kept::Kept;
use antigravity_io::meter::{Gauge, Reading};
use app::*;
use app_antigravity::quota::QuotaReason;
use app_contract::error::{Answer, Coverage, FaultKind, Reason};
use app_contract::evidence::{QuotaKey, Reset, Usage};
use app_contract::ids::{PoolId, Time};
use app_contract::traits::Meter;
use serde_json::{Value, json};
use std::fs;

fn time(at: f64) -> Time {
    Time::new(at).unwrap()
}
/// What `agy` prints, in the shape of `quota.py`'s own tests.
pub fn output(gemini: Value, other: Value) -> Vec<u8> {
    let pool = |id: &str, left: Value| {
        json!([{"id": format!("{id}-5h"), "window": "5h", "remaining_fraction": 1, "reset_time": iso(EVENING + 9000.0)},
               {"id": format!("{id}-weekly"), "window": "weekly", "remaining_fraction": left,
                "reset_time": iso(EVENING + 90_000.0)}])
    };
    json!({"status": "SUCCESS", "command": {"data": {"groups": [
        {"name": "Gemini", "buckets": pool("gemini", gemini)},
        {"name": "Claude and GPT", "buckets": pool("3p", other)}]}}})
    .to_string()
    .into_bytes()
}
fn ask(app: &App, reading: Option<&[u8]>, pool: &'static str) -> Usage {
    let desktop = app.desktop();
    let reading = reading.map(|raw| Reading::from_output(raw, time(NOW - 5.0)));
    let key = QuotaKey {
        owner: Answer::of(None, "not_said"),
        pool: PoolId::lit(pool),
    };
    Gauge::new(&desktop, reading)
        .usage(&scope(), &key)
        .expect("an answer")
}
fn left(usage: &Usage) -> Option<bool> {
    match usage.live.as_ref().and_then(|live| live.some_left()) {
        Answer::Known(left) => Some(left),
        Answer::Unknown(_) => None,
    }
}
fn reset(usage: &Usage) -> Option<Reset> {
    match usage.last_stop.items.first()?.reset {
        Answer::Known(reset) => Some(reset),
        Answer::Unknown(_) => None,
    }
}

#[test]
fn the_output_of_agy_is_a_reading_of_each_pool() {
    let app = App::new("reading");
    let raw = output(json!(0.4), json!(0));
    let gemini = ask(&app, Some(&raw), "gemini");
    assert_eq!(left(&gemini), Some(true));
    assert!(gemini.live.holds(|live| {
        live.windows[0].length.holds(|d| d.as_secs() == 18000)
            && live.windows[1].length.holds(|d| d.as_secs() == 604800)
            && live
                .windows
                .iter()
                .all(|w| w.used_percent.why_unknown().is_some())
    }));
    let unnamed = String::from_utf8(raw.clone())
        .unwrap()
        .replace("\"5h\"", "\"other\"");
    assert!(
        ask(&app, Some(unnamed.as_bytes()), "gemini")
            .live
            .holds(|live| live.windows[0].length.why_unknown().is_some())
    );
    assert!(
        gemini
            .live
            .holds(|live| live.windows.len() == 2 && live.read_at == time(NOW - 5.0))
    );
    assert_eq!(left(&ask(&app, Some(&raw), "claude_gpt")), Some(false));
    assert_eq!(gemini.last_stop.coverage, Coverage::Whole);
    assert!(gemini.last_stop.items.is_empty());
    // What is no reading says so, and nothing about what is left.
    let cut = &raw[..raw.len() - 9];
    let sign_in = br#"{"status":"ERROR","error":"sign in"}"#.as_slice();
    let huge = [b" ".repeat(300 << 10), raw.clone()].concat();
    for bad in [cut, sign_in, &huge, b"", &output(json!(2), json!(1))] {
        assert_eq!(left(&ask(&app, Some(bad), "gemini")), None);
    }
    let unread = |usage: Usage| usage.live.why_unknown().unwrap().as_str();
    assert_eq!(unread(ask(&app, None, "gemini")), "agy_missing");
    let desktop = app.desktop();
    let late = Reading::missing(QuotaReason::AgyTimeout, time(NOW));
    let key = |pool| QuotaKey {
        owner: Answer::of(None, "not_said"),
        pool: PoolId::lit(pool),
    };
    let gauge = Gauge::new(&desktop, Some(late));
    let usage = gauge.usage(&scope(), &key("gemini")).unwrap();
    assert_eq!(unread(usage), "agy_timeout");
    // One on its way is asked for again in a moment, and nothing else is.
    let soon = Reading::missing(QuotaReason::AgyReadingPending, time(NOW));
    let usage = Gauge::new(&desktop, Some(soon)).usage(&scope(), &key("gemini"));
    assert_eq!(unread(usage.unwrap()), "refresh_pending");
    assert_eq!(
        gauge.usage(&scope(), &key("other")).unwrap_err().kind,
        FaultKind::Undetermined
    );
}

#[test]
fn the_newest_stop_of_a_pool_in_any_conversation_counts() {
    let app = App::new("stops");
    let hour = 3600.0;
    let at = |offset: f64| Some(Reset::At(time(EVENING + offset)));
    // A stop, and work that went on after it: it is still the pool's newest stop.
    let mut first = Talk::new(
        1,
        &[(EVENING - 900.0, Some(Error::Limit(GEMINI, EVENING + hour)))],
    );
    first.turn(EVENING - 100.0, "Again.", None);
    app.write(&first);
    app.write(&Talk::new(
        2,
        &[(
            EVENING - 800.0,
            Some(Error::Limit(CLAUDE, EVENING + 2.0 * hour)),
        )],
    ));
    // A temporary error says nothing of the quota.
    app.write(&Talk::new(3, &[(EVENING, Some(Error::Server(GEMINI)))]));
    assert_eq!(reset(&ask(&app, None, "gemini")), at(hour));
    assert_eq!(reset(&ask(&app, None, "claude_gpt")), at(2.0 * hour));
    // A later one of a subagent, which spends the same.
    let mut helper = Talk::new(
        4,
        &[(EVENING, Some(Error::Limit(GEMINI, EVENING + 3.0 * hour)))],
    );
    helper.over = json!({"nesting_depth": 1, "parent_conversation_id": first.id.as_str()});
    app.write(&helper);
    let usage = ask(&app, None, "gemini");
    assert_eq!(reset(&usage), at(3.0 * hour));
    assert!(
        usage.last_stop.items[0]
            .stopped_at
            .holds(|stop| *stop == time(EVENING + 2.0))
    );
    assert_eq!(usage.last_stop.coverage, Coverage::Whole);
    // Two at one moment that name two resets: not before the later one.
    app.write(&Talk::new(
        5,
        &[(EVENING, Some(Error::Limit(GEMINI, EVENING + 4.0 * hour)))],
    ));
    let both = reset(&ask(&app, None, "gemini"));
    assert_eq!(both, Some(Reset::NotBefore(time(EVENING + 4.0 * hour))));
}

#[test]
fn a_conversation_that_was_not_read_may_hold_a_later_stop() {
    let app = App::new("partial");
    app.write(&Talk::stopped(1));
    // Listed and never opened here: it has no stop to hide.
    app.put_summary(&app.summaries(), &Talk::stopped(2));
    assert_eq!(
        ask(&app, None, "gemini").last_stop.coverage,
        Coverage::Whole
    );
    let bad = Talk::stopped(3);
    app.put_summary(&app.summaries(), &bad);
    fs::write(app.database(&bad.id), vec![7u8; 5000]).unwrap();
    let usage = ask(&app, None, "gemini");
    assert_eq!(
        usage.last_stop.coverage,
        Coverage::Partial(Reason::new("damaged"))
    );
    assert!(reset(&usage).is_some());
    // Without the list nothing is known of any stop, and the reading still stands.
    let list = app.home().join("conversation_summaries.db");
    for end in ["db", "db-wal", "db-shm"] {
        let _ = fs::remove_file(list.with_extension(end));
    }
    let usage = ask(&app, Some(&output(json!(0.4), json!(1))), "gemini");
    assert_eq!(left(&usage), Some(true));
    assert!(usage.last_stop.items.is_empty());
    assert_ne!(usage.last_stop.coverage, Coverage::Whole);
}

#[test]
fn more_errors_than_are_looked_at_are_not_taken_for_all() {
    let app = App::new("errors");
    let mut talk = Talk::stopped(1);
    for _ in 0..998 {
        talk.push(17, EVENING + 5.0, "", Some(Error::Server(GEMINI)));
    }
    app.write(&talk);
    // The limit is the oldest of 999, and is still found.
    let usage = ask(&app, None, "gemini");
    assert_eq!(usage.last_stop.coverage, Coverage::Whole);
    assert!(reset(&usage).is_some());
    let from = talk.steps.len();
    for _ in 0..2 {
        talk.push(17, EVENING + 5.0, "", Some(Error::Server(GEMINI)));
    }
    app.put_steps(&app.steps(&talk.id), &talk.steps[from..]);
    let usage = ask(&app, None, "gemini");
    assert_eq!(
        usage.last_stop.coverage,
        Coverage::Partial(Reason::new("too_large_to_read"))
    );
}

#[test]
fn an_error_nobody_can_read_hides_only_the_stops_it_may_be_newer_than() {
    let blank = |app: &App, talk: &Talk, index: u64, to: &str| {
        let query = format!("UPDATE steps SET step_payload = {to} WHERE idx = {index}");
        assert_eq!(app.steps(&talk.id).execute(&query, []).unwrap(), 1);
    };
    let whole = |usage: &Usage| usage.last_stop.coverage == Coverage::Whole;
    let at = |offset: f64| Some(Reset::At(time(EVENING + offset)));
    let limit = |reset: f64| Some(Error::Limit(GEMINI, EVENING + reset));
    let cut = "substr(step_payload, 1, length(step_payload) - 3)";
    for (n, to) in ["NULL", "'words'", "7", "zeroblob(1048577)", cut]
        .iter()
        .enumerate()
    {
        let app = App::new(&format!("behind-{n}"));
        let talk = Talk::new(
            1,
            &[(EVENING - 900.0, limit(3600.0)), (EVENING, limit(7200.0))],
        );
        app.write(&talk);
        // The older one is behind the stop after it. It may still be the other quota's only stop.
        blank(&app, &talk, 1, to);
        let usage = ask(&app, None, "gemini");
        assert!(whole(&usage), "{to}: {usage:?}");
        assert_eq!(reset(&usage), at(7200.0));
        assert!(!whole(&ask(&app, None, "claude_gpt")), "{to}");
        // The other quota has a later stop in another conversation: nothing is hidden from it either.
        app.write(&Talk::new(
            2,
            &[(EVENING - 60.0, Some(Error::Limit(CLAUDE, EVENING + 60.0)))],
        ));
        assert!(whole(&ask(&app, None, "claude_gpt")), "{to}");
    }

    // The newest one: it may be a later stop, and what the one before it said still counts.
    let app = App::new("in-front");
    let talk = Talk::new(
        1,
        &[(EVENING - 900.0, limit(3600.0)), (EVENING, limit(7200.0))],
    );
    app.write(&talk);
    blank(&app, &talk, 3, "NULL");
    let usage = ask(&app, None, "gemini");
    assert_eq!(
        usage.last_stop.coverage,
        Coverage::Partial(Reason::new("damaged"))
    );
    assert_eq!(reset(&usage), at(3600.0));
    // A stop of the same second in another conversation is not later. One a minute on is.
    app.write(&Talk::new(2, &[(EVENING, limit(5000.0))]));
    assert!(!whole(&ask(&app, None, "gemini")));
    app.write(&Talk::new(3, &[(EVENING + 60.0, limit(6000.0))]));
    let usage = ask(&app, None, "gemini");
    assert!(whole(&usage));
    assert_eq!(reset(&usage), at(6000.0));
    // Without a time of its own it may be later than any.
    app.steps(&talk.id)
        .execute("UPDATE steps SET metadata = NULL WHERE idx = 3", [])
        .unwrap();
    assert!(!whole(&ask(&app, None, "gemini")));
}

/// What was read once is not read again, and nothing that was written since is missed: with rows in the log, after the app
/// closed its file, and where a conversation is gone from the list.
#[test]
fn a_stop_from_after_the_last_look_is_seen_whatever_is_kept() {
    let app = App::new("kept");
    let pool = QuotaKey {
        owner: Answer::of(None, "not_said"),
        pool: PoolId::lit("gemini"),
    };
    let limit = |reset| Some(Error::Limit(GEMINI, reset));
    let mut talk = Talk::new(1, &[(EVENING, limit(EVENING + 600.0))]);
    app.write(&talk);
    app.write(&Talk::new(2, &[(EVENING - 60.0, None)]));
    let kept = Kept::default();
    let desktop = app.desktop();
    let ask = |kept: &Kept| {
        let gauge = Gauge::new(&desktop, None).with_kept(kept);
        reset(&gauge.usage(&scope(), &pool).expect("an answer"))
    };
    let at = |seconds| Some(Reset::At(time(seconds)));
    assert_eq!(ask(&kept), at(EVENING + 600.0));
    let held = format!("{kept:?}");
    assert_eq!(ask(&kept), at(EVENING + 600.0));
    assert_eq!(format!("{kept:?}"), held);
    // The app has the file open: its new rows stand in the log only.
    let open = app.steps(&talk.id);
    let more = talk.steps.len();
    talk.turn(EVENING + 60.0, "Again.", limit(EVENING + 1200.0));
    app.put_steps(&open, &talk.steps[more..]);
    assert_eq!(ask(&kept), at(EVENING + 1200.0));
    assert_ne!(format!("{kept:?}"), held);
    drop(open);
    assert_eq!(ask(&kept), at(EVENING + 1200.0));
    let list = app.summaries();
    list.execute(
        "DELETE FROM conversation_summaries WHERE conversation_id = ?",
        [talk.id.as_str()],
    )
    .unwrap();
    assert_eq!(ask(&kept), None);
    assert!(!format!("{kept:?}").contains(talk.id.as_str()));
}
