mod fixtures;

use app_antigravity::{early::*, errors::Pool};
use serde_json::{Value, json};

fn pool(word: Option<&str>) -> Pool {
    match word {
        Some("gemini") => Pool::Gemini,
        Some("claude_gpt") => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}

fn record(e: &Value) -> Record<'_> {
    Record {
        id: e["id"].as_str(),
        usage_limit: e["usage"].as_bool(),
        waiting: e["waiting"].as_bool(),
        not_before: e["postponed"].as_f64(),
        stopped_at: e["stopped"].as_f64(),
        blocked_pool: pool(e["pool"].as_str()),
        sending_pool: e["sending"].as_str().map(|s| pool(Some(s))),
    }
}

fn stamps(writes: &Writes) -> Value {
    json!(
        writes
            .stamps
            .iter()
            .map(|(key, at)| {
                let word = match key {
                    Stamp::Checked => "checked_at",
                    Stamp::Asked => "check_asked",
                    Stamp::Found => "found_at",
                    Stamp::Available => "available_at",
                    Stamp::Lifted => "lifted_at",
                };
                (word, at)
            })
            .collect::<Vec<_>>()
    )
}

#[test]
fn python_probes_and_control_requests() {
    let all = fixtures::read(include_str!("golden/early.json"));
    let mut events = 0;
    let mut strict = 0;
    for (n, case) in all["probes"].as_array().unwrap().iter().enumerate() {
        let mut state = Probe::default();
        for e in case["events"].as_array().unwrap() {
            events += 1;
            let expected = &e["expected"];
            let at = e["at"].as_f64().unwrap();
            let rec = record(e);
            let (answer, writes) = match e["op"].as_str().unwrap() {
                "schedule" => {
                    let (ans, writes) = schedule(
                        &mut state,
                        rec,
                        at,
                        e["eligible"].as_f64(),
                        e["asked"].as_f64(),
                        case["patient"].as_bool().unwrap(),
                    );
                    (json!(ans == Schedule::Early), writes)
                }
                "not_taken" => {
                    not_taken(&mut state, rec.id);
                    (Value::Null, Writes::default())
                }
                "gate" => {
                    let (ans, writes) = gate(
                        &mut state,
                        rec,
                        at,
                        e["usage_gate"].as_bool().unwrap(),
                        e["early"].as_bool().unwrap(),
                        e["available"].as_bool(),
                        e["reading"].as_f64(),
                    );
                    if e["strict"] == true {
                        assert_eq!(ans, Gate::Unknown, "{n}: {e}");
                        assert_eq!(writes, Writes::default());
                        strict += 1;
                        continue;
                    }
                    assert_ne!(ans, Gate::Unknown, "{n}: {e}");
                    (json!(ans == Gate::FirstReading), writes)
                }
                _ => unreachable!(),
            };
            assert_eq!(answer, expected["answer"], "{n}: {e}");
            assert_eq!(stamps(&writes), expected["stamps"], "{n}: {e}");
            let counts = writes
                .counts
                .iter()
                .map(|key| match key {
                    Count::Probed => "probed",
                    Count::Lifted => "lifted",
                })
                .collect::<Vec<_>>();
            assert_eq!(json!(counts), expected["counts"], "{n}: {e}");
            assert_eq!(state.probe_at, expected["probe"].as_f64(), "{n}: {e}");
            assert_eq!(state.read_at, expected["read"].as_f64(), "{n}: {e}");
            assert_eq!(
                state.first_available_at(),
                expected["first"].as_f64(),
                "{n}: {e}"
            );
            assert_eq!(state.lifted_at, expected["lifted"].as_f64(), "{n}: {e}");
        }
    }
    let checks = all["checks"].as_array().unwrap();
    for e in checks {
        let ans = check(
            e["registered"].as_bool(),
            e["armed"].as_bool(),
            e["waiting"].as_u64().map(|n| n as usize),
            1000.0,
            e["checked"].as_f64(),
            e["asked"].as_f64(),
            e["core_asked"].as_bool(),
        );
        let word = match ans {
            Check::UnknownCapability => "unknown_capability",
            Check::NotOn => "not_on",
            Check::NothingWaits => "nothing_waits",
            Check::Coalesced => "coalesced",
            Check::Unknown => "unknown",
            Check::Request => match finish_check(e["written"].as_bool(), e["running"].as_bool()) {
                RequestResult::Asked => "asked",
                RequestResult::NotRunning => "not_running",
                RequestResult::StateUnavailable => "state_unavailable",
            },
        };
        assert_eq!(word, e["expected"].as_str().unwrap(), "{e}");
    }
    assert!(strict > 0);
    println!(
        "early: {events} probe events ({strict} stricter), {} requests",
        checks.len()
    );
}

fn stopped(id: &str, pool: Pool, at: f64) -> Record<'_> {
    Record {
        id: Some(id),
        usage_limit: Some(true),
        waiting: Some(true),
        not_before: None,
        stopped_at: Some(at),
        blocked_pool: pool,
        sending_pool: None,
    }
}

#[test]
fn evening_second_pool_and_newer_stop_do_not_inherit_the_first_yes() {
    let mut state = Probe::default();
    let gemini = stopped("example-a", Pool::Gemini, 990.0);
    let claude = stopped("example-b", Pool::ClaudeGpt, 990.0);
    let newer = stopped("example-c", Pool::Gemini, 1100.0);
    for (at, record, want) in [
        (1000.0, gemini, Gate::FirstReading),
        (1300.0, claude, Gate::FirstReading),
        (1300.0, gemini, Gate::Confirmed),
        (1300.0, newer, Gate::FirstReading),
        (1600.0, newer, Gate::Confirmed),
    ] {
        assert_eq!(
            schedule(&mut state, record, at, Some(9000.0), None, true).0,
            Schedule::Early
        );
        assert_eq!(
            gate(&mut state, record, at, true, true, Some(true), Some(at)).0,
            want
        );
    }
}

#[test]
fn evening_retry_click_does_not_make_an_old_reading_new() {
    let mut state = Probe::default();
    let record = stopped("example-a", Pool::Gemini, 990.0);
    assert_eq!(
        schedule(&mut state, record, 1000.0, Some(9000.0), None, true).0,
        Schedule::Early
    );
    assert_eq!(
        gate(
            &mut state,
            record,
            1000.0,
            true,
            true,
            Some(true),
            Some(1000.0)
        )
        .0,
        Gate::FirstReading
    );
    assert_eq!(
        schedule(&mut state, record, 1300.0, Some(9000.0), Some(1299.0), true).0,
        Schedule::Early
    );
    assert_eq!(
        gate(
            &mut state,
            record,
            1300.0,
            true,
            true,
            Some(true),
            Some(1000.0)
        )
        .0,
        Gate::Unknown
    );
    assert_eq!(
        gate(
            &mut state,
            record,
            1300.0,
            true,
            true,
            Some(true),
            Some(1300.0)
        )
        .0,
        Gate::Confirmed
    );
}

#[test]
fn pending_waits_for_a_background_reading_and_keeps_unknown_count() {
    let stamps = Stamps {
        checked: Some(1000.0),
        available: Some(900.0),
        ..Stamps::default()
    };
    let rows = [Observation {
        evaluated_at: Some(1000.0),
        read: Read::Unknown,
    }];
    let pending = view(Some(true), true, 1059.0, stamps, Some(&rows)).unwrap();
    assert_eq!(pending.read, None);
    assert_eq!(pending.checked_at, None);
    assert_eq!(pending.confirm_at, Some(1200.0));
    assert_eq!(
        view(Some(true), true, 1060.0, stamps, Some(&rows))
            .unwrap()
            .read,
        Some(Read::Unknown)
    );
    assert_eq!(
        view(Some(true), true, 1060.0, stamps, None)
            .unwrap()
            .waiting,
        None
    );
}

#[test]
fn python_pending_views() {
    let all = fixtures::read(include_str!("golden/early.json"));
    let cases = all["views"].as_array().unwrap();
    for e in cases {
        let rows: Vec<_> = e["reads"]
            .as_array()
            .unwrap()
            .iter()
            .map(|word| Observation {
                evaluated_at: e["evaluated"].as_f64(),
                read: match word.as_str().unwrap() {
                    "held" | "available" => Read::Available,
                    "still_limited" => Read::Limited,
                    "unknown" => Read::Unknown,
                    _ => Read::NotRead,
                },
            })
            .collect();
        let got = view(
            Some(true),
            e["desktop"].as_bool().unwrap(),
            1000.0,
            Stamps {
                checked: e["checked"].as_f64(),
                found: e["found"].as_f64(),
                asked: e["asked"].as_f64(),
                available: Some(900.0),
                lifted: Some(941.0),
            },
            Some(&rows),
        )
        .unwrap();
        let word = got.read.map(|read| match read {
            Read::Available => "available",
            Read::Limited => "still_limited",
            Read::Unknown => "unknown",
            Read::NotRead => "not_read",
        });
        let expected = &e["expected"];
        assert_eq!(got.checked_at, expected["checked_at"].as_f64(), "{e}");
        assert_eq!(word, expected["read"].as_str(), "{e}");
        assert_eq!(got.available_at, expected["available_at"].as_f64(), "{e}");
        assert_eq!(got.confirm_at, expected["confirm_at"].as_f64(), "{e}");
        assert_eq!(got.lifted_at, expected["lifted_at"].as_f64(), "{e}");
        assert_eq!(got.lifted, expected["lifted"].as_bool().unwrap(), "{e}");
        assert_eq!(
            got.waiting,
            expected["waiting"].as_u64().map(|n| n as usize),
            "{e}"
        );
        assert_eq!(got.asked, expected["asked"].as_bool().unwrap(), "{e}");
    }
    println!("early: {} Pending projections", cases.len());
}
