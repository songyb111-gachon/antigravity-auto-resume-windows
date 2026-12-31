//! "Start the 5-hour window early" across a watcher restart in the middle of a weekly wait (the maintainer's PC, 2026-12-19).
//!
//! A reset seen under a full weekly window is held open until a window's length past that weekly reset - in the watcher's
//! memory alone. A watcher started again in those days reads usage anew, and where that first look failed (2026-12-18
//! 14:24:27, a PC just started: `anchor.skip_unreadable`) the span counted from the old reset was over at once: the chain
//! ended and nothing started when the weekly limit reset. The earlier process had stamped its next look; now a failed
//! first look takes the wait up from there. Since v0.6.28 no first look after a start or a sleep ends the chain by itself,
//! wait or no wait: a reset is tried for half an hour from that look, and then ends as before.
//!
//! Each case is window_anchor's own path (advtime's `an`, the probe `diffs_advtime_anchor_left` runs against the v0.6.26
//! tag) in a scratch home, its usage reads and its request scripted: no process is started, no real home read.
//!
//! Run: `cargo test --locked -p car-adv --test anchor_left_look` (in src/advanced/rust).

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

use car_machine::json::{Map, Value};

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;
const BROKEN: &str = r#"{"raise": "RuntimeError"}"#;

fn limits(used: f64, reset: i64, week: f64, week_reset: i64) -> String {
    format!(
        r#"{{"rateLimitsByLimitId": {{"codex": {{"primary": {{"usedPercent": {used:.1}, "windowDurationMins": 300, "resetsAt": {reset}}}, "secondary": {{"usedPercent": {week:.1}, "windowDurationMins": 10080, "resetsAt": {week_reset}}}}}}}}}"#
    )
}

/// The window idle at `at`, read twice, then running: what a start reads.
fn starting(at: i64) -> Vec<String> {
    let week = at + 6 * DAY;
    let running = limits(1.0, at + 18_025, 3.0, week);
    vec![
        limits(0.0, at + 18_000, 3.0, week),
        limits(0.0, at + 18_025, 3.0, week),
        running.clone(),
        running,
    ]
}

/// The steps of a look at `at`, its second read, the request and its check.
fn start_at(at: i64) -> String {
    format!(
        r#"["clock", {at}.0], ["tick"], ["run"], ["clock", {second}.0], ["tick"], ["run"], ["tick"], ["run"],
           ["clock", {last}.0], ["tick"], ["run"], ["tick"], ["run"]"#,
        second = at + 25,
        last = at + 50
    )
}

/// A reset seen four days ago, `left` the next look an earlier watcher stamped, `reads` the usage answers in order.
fn case(home: &std::path::Path, left: Option<i64>, reads: &[String], steps: &str) -> Map {
    let printed = r#"{\"type\": \"thread.started\"}\n{\"type\": \"turn.completed\", \"usage\": {\"input_tokens\": 24000, \"cached_input_tokens\": 12000, \"output_tokens\": 5}}"#;
    let left = left.map_or(String::new(), |look| {
        format!(r#", ["stamp", ["window_anchor", "anchor_next_look", {look}], {{}}]"#)
    });
    let text = format!(
        r#"{{"op": "an", "capability": "window_anchor", "now": {NOW}.0, "home": {home},
            "asked": {{"code": 0, "out": "{printed}", "err": ""}},
            "setup": [["stamp", ["window_anchor", "anchor_seen_reset", {seen}], {{}}]{left}],
            "steps": [{steps}],
            "script": {{"call:account/read": [{{"account": {{"type": "chatgpt"}}}}],
                        "call:account/rateLimits/read": [{reads}]}},
            "python": "", "child": "", "armed": ["window_anchor"]}}"#,
        home = car_machine::json::to_string(
            &Value::Str(home.to_string_lossy().as_ref().into()),
            &car_machine::json::Options::new()
        )
        .expect("the home as JSON"),
        seen = NOW - 4 * DAY,
        reads = reads.join(", "),
    );
    match car_machine::compat::loads(&text)
        .expect("the case")
        .into_object()
    {
        Ok(map) => map,
        Err(other) => panic!("not an object: {other:?}"),
    }
}

/// (how many requests began, the log's lines) of one case.
fn run(name: &str, left: Option<i64>, reads: &[String], steps: &str) -> (usize, Vec<String>) {
    run_with(name, left, reads, steps, &[true])
}

/// The same, `permitted` what core's guard answers at each look (the last one from then on).
fn run_with(
    name: &str,
    left: Option<i64>,
    reads: &[String],
    steps: &str,
    permitted: &[bool],
) -> (usize, Vec<String>) {
    let home = std::env::temp_dir().join(format!("car-v0627-left-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    let mut case = case(&home, left, reads, steps);
    case.insert(
        "permitted".into(),
        Value::Array(permitted.iter().map(|each| Value::Bool(*each)).collect()),
    );
    let found = anchor_ops::answer("an", &case)
        .expect("an is an op")
        .expect("the case ran");
    let _ = std::fs::remove_dir_all(&home);
    let Value::Object(map) = &found else {
        panic!("not an object: {found:?}")
    };
    let Some(Value::Array(log)) = map.get("log") else {
        panic!("no log: {found:?}")
    };
    let mut began = 0;
    let mut lines = Vec::new();
    for each in log {
        let Value::Array(words) = each else { continue };
        let word = |at: usize| match words.get(at) {
            Some(Value::Str(text)) => text.as_str().unwrap_or(""),
            _ => "",
        };
        match word(0) {
            "begin" => began += 1,
            "log" => lines.push(word(1).to_owned()),
            _ => {}
        }
    }
    (began, lines)
}

const FIRST: &str = r#"["tick"], ["run"]"#;

#[test]
fn a_failed_first_look_takes_up_the_weekly_wait_and_the_window_starts_at_its_reset() {
    let week_reset = NOW + DAY;
    let look = week_reset + 300;
    let mut reads = vec![
        BROKEN.to_owned(),
        limits(0.0, NOW + 18_000, 100.0, week_reset),
    ];
    reads.extend(starting(look));
    let steps = format!(
        r#"{FIRST}, ["clock", {retry}.0], ["tick"], ["run"], {start}"#,
        retry = NOW + 301,
        start = start_at(look)
    );
    let (began, lines) = run("waiting", Some(look), &reads, &steps);
    assert_eq!(
        began, 1,
        "the window starts once the weekly limit has reset: {lines:?}"
    );
    assert!(
        lines[0]
            .contains("could not start the window now (unreadable); trying again every 5 minutes"),
        "{lines:?}"
    );
    assert!(
        lines[1].contains("the weekly limit is reached; looking again"),
        "{lines:?}"
    );
}

#[test]
fn a_watcher_started_after_the_weekly_reset_tries_again_too() {
    let look = NOW - 3_600;
    let mut reads = vec![BROKEN.to_owned()];
    reads.extend(starting(NOW + 301));
    let steps = format!("{FIRST}, {}", start_at(NOW + 301));
    let (began, lines) = run("off", Some(look), &reads, &steps);
    assert_eq!(
        began, 1,
        "the PC was off through the weekly reset: {lines:?}"
    );
}

/// The looks of `minutes` with usage unreadable throughout, one every five minutes from `from` on.
fn looks(from: i64, minutes: i64) -> String {
    (1..=minutes / 5)
        .map(|at| format!(r#", ["clock", {}.0], ["tick"], ["run"]"#, from + at * 301))
        .collect()
}

fn said(lines: &[String], text: &str) -> usize {
    lines.iter().filter(|line| line.contains(text)).count()
}

/// v0.6.28, after a start: the span counted from the reset is long over at the first look, and one failed read does not
/// end it - with the wait's own next look stamped, or none (a PC off for more than five hours past an ordinary reset).
#[test]
fn a_failed_first_look_after_a_start_is_tried_again_whatever_the_reset_s_age() {
    for (name, left) in [("over", Some(NOW - 18_000 + 300)), ("none", None)] {
        let mut reads = vec![BROKEN.to_owned()];
        reads.extend(starting(NOW + 301));
        let steps = format!("{FIRST}, {}", start_at(NOW + 301));
        let (began, lines) = run(name, left, &reads, &steps);
        assert_eq!(began, 1, "{name}: {lines:?}");
        assert!(
            lines[0].contains("could not start the window now (unreadable); trying again"),
            "{name}: {lines:?}"
        );
    }
}

/// The looks fail at the start and every five minutes after it. Usage that reads again in the 29th minute still starts the
/// window; where it reads only after the half hour, the reset is over.
#[test]
fn it_is_tried_for_half_an_hour_and_no_longer() {
    for (name, minutes, read_at, expected) in
        [("within", 20, NOW + 1_790, 1), ("past", 30, NOW + 3_600, 0)]
    {
        let mut reads = vec![BROKEN.to_owned(); 1 + minutes as usize / 5];
        if expected == 0 {
            reads.pop(); // the look at the thirtieth minute finds the span over and reads nothing
        }
        reads.extend(starting(read_at));
        let steps = format!("{FIRST}{}, {}", looks(NOW, minutes), start_at(read_at));
        let (began, lines) = run(name, None, &reads, &steps);
        assert_eq!(began, expected, "{name}: {lines:?}");
        assert_eq!(said(&lines, "trying again"), 1, "{name}: {lines:?}");
    }
}

/// A PC that sleeps between any two looks and never reads usage: the reset ends by itself all the same.
#[test]
fn a_reset_never_read_ends_however_the_pc_sleeps() {
    let mut reads = vec![BROKEN.to_owned(); 9];
    let mut steps = FIRST.to_owned();
    for day in 1..=8 {
        steps += &format!(r#", ["clock", {}.0], ["tick"], ["run"]"#, NOW + day * DAY);
    }
    // The ninth sleep is not looked at again: its span was over.
    reads.extend(starting(NOW + 9 * DAY));
    steps += &format!(", {}", start_at(NOW + 9 * DAY));
    let (began, lines) = run("sleeps", None, &reads, &steps);
    assert_eq!(began, 0, "{lines:?}");
    assert_eq!(said(&lines, "trying again"), 9, "{lines:?}");
}

/// A failure held open, then the PC asleep until long after its span: the look it slept through is made at the wake, and
/// where that one fails too it is tried for half an hour again.
#[test]
fn a_failure_held_when_the_pc_sleeps_past_its_span_is_looked_at_after_the_wake() {
    let wake = NOW + 8 * 3_600;
    for (name, broken_at_wake) in [("wake", false), ("wake-broken", true)] {
        let mut reads = vec![BROKEN.to_owned()];
        let mut steps = FIRST.to_owned();
        let mut at = wake;
        if broken_at_wake {
            reads.push(BROKEN.to_owned());
            steps += &format!(r#", ["clock", {wake}.0], ["tick"], ["run"]"#);
            at += 301;
        }
        reads.extend(starting(at));
        steps += &format!(", {}", start_at(at));
        let (began, lines) = run(name, None, &reads, &steps);
        assert_eq!(began, 1, "{name}: {lines:?}");
        assert_eq!(
            said(&lines, "trying again"),
            1 + usize::from(broken_at_wake),
            "{name}: {lines:?}"
        );
    }
}

/// A pause is a person's word, not a start's bad moment: an old reset seen under it still ends at that look.
#[test]
fn a_recovery_paused_at_the_first_look_still_ends_an_old_reset() {
    let steps = format!("{FIRST}, {}", start_at(NOW + 301));
    let (began, lines) = run_with("paused", None, &starting(NOW + 301), &steps, &[false, true]);
    assert_eq!((began, said(&lines, "trying again")), (0, 0), "{lines:?}");
}

/// The same sleep through a weekly wait and its five hours.
#[test]
fn a_weekly_wait_slept_through_is_looked_at_after_the_wake() {
    let week_reset = NOW + DAY;
    let wake = week_reset + DAY;
    let mut reads = vec![limits(0.0, NOW + 18_000, 100.0, week_reset)];
    reads.extend(starting(wake));
    let steps = format!("{FIRST}, {}", start_at(wake));
    let (began, lines) = run("weekly-slept", None, &reads, &steps);
    assert_eq!(began, 1, "{lines:?}");
}

/// Every look after the wake fails: it ends by itself, once, and a later reading starts nothing for that reset.
#[test]
fn after_a_wake_it_ends_too() {
    let wake = NOW + 8 * 3_600;
    let mut reads = vec![BROKEN.to_owned(); 10];
    reads.extend(starting(wake + 7_200));
    let steps = format!(
        r#"{FIRST}, ["clock", {wake}.0], ["tick"], ["run"]{}, {}"#,
        looks(wake, 40),
        start_at(wake + 7_200)
    );
    let (began, lines) = run("wake-ends", None, &reads, &steps);
    assert_eq!(began, 0, "{lines:?}");
    assert_eq!(said(&lines, "trying again"), 2, "{lines:?}");
}

/// Used by the person in the meantime: the look after the wake finds the window running, and nothing is sent.
#[test]
fn a_window_already_running_after_the_wake_gets_no_request() {
    let wake = NOW + 8 * 3_600;
    let running = limits(4.0, wake + 9_000, 3.0, wake + 6 * DAY);
    let reads = vec![BROKEN.to_owned(), running.clone(), running];
    let (began, lines) = run(
        "running",
        None,
        &reads,
        &format!("{FIRST}, {}", start_at(wake)),
    );
    assert_eq!(began, 0, "{lines:?}");
}

/// A start made at the wake is the only one of its window.
#[test]
fn one_start_and_no_second_in_the_same_window() {
    let wake = NOW + 8 * 3_600;
    let mut reads = vec![BROKEN.to_owned()];
    reads.extend(starting(wake));
    reads.extend(starting(wake + 3_600));
    let steps = format!("{FIRST}, {}, {}", start_at(wake), start_at(wake + 3_600));
    let (began, lines) = run("one", None, &reads, &steps);
    assert_eq!(began, 1, "{lines:?}");
}
