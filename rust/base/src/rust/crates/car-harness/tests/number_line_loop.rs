//! v0.6.28 (seat line): the watcher's loop asks for its number line between two ticks, on time inside a long wait, and
//! the ticks come when they would have come without it. Run over car-harness's scripted world on a scratch home.

use car_machine::json::{Map, Value, from_str};

const T0: f64 = 1_800_000_000.0;

/// The calls of one run with a poll of 1,000 s, each wait running out; `every` the line's own spacing (None: no line).
fn calls(case: &str, every: Option<f64>, waits: usize) -> Vec<Value> {
    let home = std::env::temp_dir().join(format!("car-line-{}-{case}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("scratch home");
    let mut scripted = vec![r#"{"fired": null}"#; waits];
    scripted.push(r#"{"fired": "stop"}"#);
    let every = every.map_or(String::new(), |every| {
        format!(r#", "line_every": {every:.1}"#)
    });
    let script = format!(
        r#"{{"name": "{case}", "clock": {T0:.1}, "values": {{}}, "poll": 1000, "version": "0.6.28", "waits": [{}]{every}}}"#,
        scripted.join(", ")
    );
    let mut request = Map::new();
    request.insert("home".into(), Value::from(home.to_str().expect("a path")));
    request.insert("script".into(), from_str(&script).expect("script"));
    let done = car_harness::watcher::run_loop(&request);
    let _ = std::fs::remove_dir_all(&home);
    match &done {
        Value::Object(done) => match done.get("calls") {
            Some(Value::Array(calls)) => calls.clone(),
            other => panic!("no calls: {other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn name(call: &Value) -> &str {
    match call {
        Value::Array(parts) => match parts.first() {
            Some(Value::Str(text)) => text.as_str().unwrap_or(""),
            _ => "",
        },
        _ => "",
    }
}

fn last(call: &Value) -> f64 {
    match call {
        Value::Array(parts) => match parts.last() {
            Some(Value::Float(number)) => *number,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_long_wait_is_cut_for_the_line_and_the_next_tick_is_not_moved() {
    let with = calls("with", Some(400.0), 6);
    let waits: Vec<f64> = with
        .iter()
        .filter(|c| name(c) == "wait")
        .map(last)
        .collect();
    // The first tick's wait of 1,000 s: two lines inside it, then the rest of it.
    assert_eq!(waits[..3], [400.0, 400.0, 200.0], "{with:?}");
    let lines: Vec<f64> = with
        .iter()
        .filter(|c| name(c) == "numbers")
        .map(last)
        .collect();
    assert!(lines.len() >= 3, "{with:?}");
    for pair in lines.windows(2) {
        assert!((pair[1] - pair[0] - 400.0).abs() < 1.0, "{lines:?}");
    }
    // Without a line the same 1,000 s are one wait, and nothing is asked.
    let without = calls("without", None, 2);
    let waits: Vec<f64> = without
        .iter()
        .filter(|c| name(c) == "wait")
        .map(last)
        .collect();
    assert_eq!(waits[0], 1_000.0);
    assert!(without.iter().all(|c| name(c) != "numbers"));
}
