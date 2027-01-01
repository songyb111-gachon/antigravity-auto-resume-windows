mod fixtures;
use app_antigravity::errors::Pool;
use app_antigravity::quota::{
    QuotaReason, Reading, ResetEvidence, Window, combined, live_windows, newest_reset, newest_stop,
    parse_usage,
};
use serde_json::{Value, json};

fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|b| equal(v, b)))
        }
        _ => a == b,
    }
}

fn reading(r: &Reading) -> Value {
    json!({"available":r.available,"reset_at":r.reset_at,"reason":r.reason.as_str(),"buckets":r.buckets.iter().map(|b|json!({"id":b.id,"window":b.window.map(Window::as_str),"disabled":b.disabled,"remaining":b.remaining,"fraction":b.fraction,"reset_at":b.reset_at})).collect::<Vec<_>>()})
}

fn expected_projection_reason(case: &Value, strict_projection: bool) -> &str {
    if strict_projection {
        "agy_output_unreadable"
    } else {
        case["projection"]["reason"]
            .as_str()
            .expect("projection reason")
    }
}

#[test]
fn projection_checks_its_own_saved_reason() {
    let cases: Vec<Value> =
        serde_json::from_value(fixtures::read(include_str!("golden/quota.json")))
            .expect("fixtures");
    let mut case = cases.get(600).expect("review case").clone();
    assert_eq!(case["pool"], "gemini");
    assert_eq!(case["ready"][1], "ready");
    assert_eq!(case["projection"]["reason"], "ready");
    let raw: Vec<u8> = serde_json::from_value(case["data"].clone()).expect("bytes");
    let pools = parse_usage(&raw);
    let projected = app_antigravity::quota::pool_usage(
        Some(&pools),
        Pool::Gemini,
        case["credits"].as_bool(),
        false,
    );
    assert_eq!(projected.reason.as_str(), "ready");
    case["projection"]["reason"] = json!("pool_unavailable");
    assert_ne!(
        projected.reason.as_str(),
        expected_projection_reason(&case, false)
    );
}

#[test]
fn golden_quota() {
    let cases: Vec<Value> =
        serde_json::from_value(fixtures::read(include_str!("golden/quota.json")))
            .expect("fixtures");
    let mut differences = std::collections::BTreeMap::<&str, usize>::new();
    let mut count = |reason| *differences.entry(reason).or_default() += 1;
    for c in cases {
        let raw: Vec<u8> = serde_json::from_value(c["data"].clone()).expect("bytes");
        let pools = parse_usage(&raw);
        let strict_fraction = pools.gemini.reason == QuotaReason::InvalidFraction;
        let strict_reading =
            json!({"available":null,"reset_at":null,"reason":"agy_output_unreadable","buckets":[]});
        if strict_fraction {
            let text: Value = serde_json::from_slice(&raw).expect("fraction fixture");
            assert!(
                text["command"]["data"]["groups"]
                    .as_array()
                    .expect("groups")
                    .iter()
                    .any(
                        |g| g["buckets"].as_array().expect("buckets").iter().any(|b| {
                            b["remaining_fraction"]
                                .as_f64()
                                .is_some_and(|n| !(0.0..=1.0).contains(&n))
                                && (b["id"].as_str().is_some_and(|s| {
                                    s.starts_with("gemini-") || s.starts_with("3p-")
                                }) || g["name"].as_str().is_some_and(|s| {
                                    s.to_lowercase().contains("claude")
                                        || s.to_lowercase().contains("gpt")
                                }))
                        })
                    )
            );
            assert!(equal(&reading(&pools.gemini), &strict_reading));
            assert!(equal(&reading(&pools.claude_gpt), &strict_reading));
        } else {
            assert!(
                equal(&reading(&pools.gemini), &c["reading"]["gemini"]),
                "{c}"
            );
            assert!(
                equal(&reading(&pools.claude_gpt), &c["reading"]["claude_gpt"]),
                "{c}"
            );
        }
        assert_eq!(pools.gemini.pool(), Pool::Gemini);
        assert_eq!(pools.claude_gpt.pool(), Pool::ClaudeGpt);
        let windows=live_windows(&pools).map(|w|w.into_iter().map(|w|json!({"bucket":w.pool.as_str(),"window":match w.window{Window::FiveHours=>"primary",Window::Weekly=>"secondary"},"used_percent":w.used_percent,"window_minutes":w.window_minutes,"reset_at":w.reset_at})).collect::<Vec<_>>());
        assert!(
            equal(
                &json!(windows),
                if strict_fraction {
                    &Value::Null
                } else {
                    &c["windows"]
                }
            ),
            "{c}"
        );
        let times: Vec<Option<f64>> = serde_json::from_value(c["times"].clone()).expect("times");
        let stops: Vec<(Option<f64>, f64)> =
            serde_json::from_value(c["stops"].clone()).expect("stops");
        assert_eq!(newest_stop(&times), c["newest_stop"].as_f64());
        let reset = newest_reset(&stops);
        match reset {
            ResetEvidence::Agreed(n) => assert_eq!(Some(n), c["newest_reset"].as_f64()),
            ResetEvidence::NoStop => {
                assert!(stops.is_empty());
                assert!(c["newest_reset"].is_null());
            }
            ResetEvidence::Conflicting { latest_reset } => {
                assert!(!stops.is_empty());
                assert!(c["newest_reset"].is_null());
                let latest = if stops.iter().all(|(t, _)| t.is_some()) {
                    stops.iter().filter_map(|(t, _)| *t).reduce(f64::max)
                } else {
                    None
                };
                assert_eq!(
                    Some(latest_reset),
                    stops
                        .iter()
                        .filter(|(t, _)| latest.is_none() || *t == latest)
                        .map(|(_, r)| *r)
                        .reduce(f64::max)
                );
                count("conflicting_reset_evidence");
            }
            ResetEvidence::Unknown => {
                panic!("finite fixtures must distinguish no stop and conflict")
            }
        }
        let selected = if c["combine_stops"] == true {
            reset
        } else {
            c["reset"]
                .as_f64()
                .map_or(ResetEvidence::NoStop, ResetEvidence::Agreed)
        };
        let now = c["now"].as_f64().expect("now");
        let r = combined(
            Pool::Gemini,
            selected,
            Some(&pools.gemini),
            now,
            c["unread"] == true,
        );
        let mut combined_expected = c["combined"].clone();
        // Where the reference is not followed: conflicting resets, of which the latest counts, and a fraction that
        // cannot be, which is an unreadable reading.
        let (reset_at, conflict) = match selected {
            ResetEvidence::Agreed(at) => (Some(at), false),
            ResetEvidence::Conflicting { latest_reset } => (Some(latest_reset), true),
            _ => (None, false),
        };
        let held = reset_at.is_some_and(|at| now < at);
        let mut opened_by_reset = false;
        if conflict && held {
            combined_expected =
                json!({"available":false,"reset_at":null,"reason":"quota_stop_unknown"});
        } else if !held && pools.gemini.available.is_none() && (conflict || strict_fraction) {
            let reason = pools.gemini.reason.as_str();
            opened_by_reset = reset_at.is_some() && c["unread"] == false;
            combined_expected = if opened_by_reset {
                json!({"available":true,"reset_at":reset_at,"reason":"quota_stop_reset","unread":reason})
            } else {
                json!({"available":null,"reset_at":null,"reason":reason})
            };
        }
        if conflict {
            count("conflicting_reset_combination");
        }
        if opened_by_reset {
            count("opened_by_the_reset");
        }
        assert_eq!(r.pool(), Pool::Gemini);
        assert_eq!(r.available, combined_expected["available"].as_bool());
        assert_eq!(r.reset_at, combined_expected["reset_at"].as_f64());
        assert_eq!(
            r.reason.as_str(),
            combined_expected["reason"].as_str().expect("reason")
        );
        assert_eq!(
            r.unread.map(|r| r.as_str()),
            combined_expected["unread"].as_str()
        );
        assert!(r.available != Some(true) || opened_by_reset || c["combined"]["available"] == true);
        use app_antigravity::quota::{complete_pool, pool_ready, pool_usage};
        let pool = match c["pool"].as_str() {
            Some("gemini") => Pool::Gemini,
            Some("claude_gpt") => Pool::ClaudeGpt,
            _ => Pool::Unknown,
        };
        let (ready, reason) = pool_ready(Some(&pools), pool, c["credits"].as_bool());
        let strict_projection = strict_fraction && pool != Pool::Unknown && c["credits"] == true;
        let expected_available = if strict_fraction {
            None
        } else {
            c["projection"]["available"].as_bool()
        };
        let expected_reason = if strict_projection {
            "agy_output_unreadable"
        } else {
            c["ready"][1].as_str().expect("reason")
        };
        assert_eq!(ready, expected_available);
        assert_eq!(reason.as_str(), expected_reason);
        assert!(ready != Some(true) || c["ready"][0] == true);
        if ready.is_none() {
            count("pool_ready_unknown");
        }
        let projected = pool_usage(Some(&pools), pool, c["credits"].as_bool(), false);
        assert_eq!(projected.available, expected_available);
        assert_eq!(
            projected.reset_at,
            if strict_fraction {
                None
            } else {
                c["projection"]["reset_at"].as_f64()
            }
        );
        assert_eq!(
            projected.reason.as_str(),
            expected_projection_reason(&c, strict_projection)
        );
        assert_eq!(projected.pool(), pool);
        assert_eq!(
            complete_pool(&pools, pool),
            !strict_fraction && c["complete"] == true
        );
        if strict_fraction
            && (!equal(&strict_reading, &c["reading"]["gemini"])
                || !equal(&strict_reading, &c["reading"]["claude_gpt"])
                || !equal(&combined_expected, &c["combined"]))
        {
            count("invalid_fraction");
        }
        if c["combine_stops"] == true {
            let snapshot = app_antigravity::quota::Pools {
                gemini: r,
                claude_gpt: pools.claude_gpt.clone(),
            };
            let projected = pool_usage(
                Some(&snapshot),
                Pool::Gemini,
                Some(true),
                c["live_only"] == true,
            );
            if conflict || strict_fraction {
                // A passed reset is no live reading, and one is all that counts where one is asked for.
                let live_only = opened_by_reset && c["live_only"] == true;
                let expected = if live_only {
                    json!({"available":null,"reset_at":null,"reason":combined_expected["unread"]})
                } else {
                    combined_expected.clone()
                };
                assert_eq!(projected.available, expected["available"].as_bool());
                assert_eq!(projected.reset_at, expected["reset_at"].as_f64());
                let ready = projected.available == Some(true);
                assert_eq!(
                    projected.reason.as_str(),
                    if ready {
                        "ready"
                    } else {
                        expected["reason"].as_str().expect("reason")
                    }
                );
            } else {
                assert_eq!(
                    projected.available,
                    c["combined_projection"]["available"].as_bool()
                );
                assert_eq!(
                    projected.reset_at,
                    c["combined_projection"]["reset_at"].as_f64()
                );
                assert_eq!(
                    projected.reason.as_str(),
                    c["combined_projection"]["reason"].as_str().expect("reason")
                );
            }
            assert!(
                projected.available != Some(true)
                    || opened_by_reset
                    || c["combined_projection"]["available"] == true
            );
        }
    }
    println!("quota differences: {differences:?}");
    assert_eq!(
        differences,
        std::collections::BTreeMap::from([
            ("conflicting_reset_combination", 2),
            ("conflicting_reset_evidence", 208),
            ("invalid_fraction", 25),
            ("opened_by_the_reset", 24),
            ("pool_ready_unknown", 593),
        ])
    );
}

#[test]
fn differs_unknown_pool_readiness_and_independent_pools() {
    use app_antigravity::errors::Pool;
    use app_antigravity::quota::{QuotaReason, complete_pool, pool_ready, pool_usage};
    let raw=br#"{"command":{"data":{"groups":[{"buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":1},{"id":"gemini-weekly","window":"weekly","remaining_fraction":1},{"id":"3p-5h","window":"5h","remaining_fraction":0}]}]}}}"#;
    let pools = parse_usage(raw);
    assert!(complete_pool(&pools, Pool::Gemini));
    assert!(!complete_pool(&pools, Pool::ClaudeGpt));
    assert_eq!(
        pool_ready(Some(&pools), Pool::Gemini, Some(true)),
        (Some(true), QuotaReason::Ready)
    );
    assert_eq!(
        pool_ready(Some(&pools), Pool::ClaudeGpt, Some(true)).0,
        Some(false)
    );
    assert_eq!(pool_ready(Some(&pools), Pool::Unknown, Some(true)).0, None);
    assert_eq!(
        pool_usage(Some(&pools), Pool::Gemini, None, false).available,
        None
    );
    assert_eq!(
        parse_usage(&vec![b' '; 256 * 1024 + 1]).gemini.available,
        None
    );
}

/// Outputs the drawn cases above never have: at the size limit, not UTF-8, groups without buckets, times of other
/// places (`golden/export_reads.py`).
#[test]
fn golden_rarer_outputs() {
    let all = fixtures::read(include_str!("golden/reads.json"));
    let cases = all["usage"].as_array().expect("cases");
    for c in cases {
        let hex = c["data"].as_str().expect("hex");
        let mut raw: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
            .collect();
        let pad = c["pad"].as_u64().expect("a length") as usize;
        raw.resize(raw.len() + pad, b' ');
        let pools = parse_usage(&raw);
        for (ours, name) in [(&pools.gemini, "gemini"), (&pools.claude_gpt, "claude_gpt")] {
            let (ours, theirs) = (reading(ours), &c["reading"][name]);
            assert!(
                equal(&ours, theirs),
                "{name}: {ours} and {theirs} with {pad} spaces after {}",
                String::from_utf8_lossy(&raw[..raw.len() - pad])
            );
        }
    }
    assert_eq!(cases.len(), 94);
}

#[test]
fn tiny_positive_remainder_never_rounds_to_used_up() {
    let raw = json!({
        "status": "SUCCESS",
        "command": {"data": {"groups": [
            {"name": "Gemini", "buckets": [
                {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 1e-12}
            ]},
            {"name": "Claude and GPT", "buckets": [
                {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 0.5}
            ]}
        ]}}
    });
    let pools = parse_usage(&serde_json::to_vec(&raw).unwrap());
    let windows = live_windows(&pools).expect("live windows");
    assert_eq!(windows[0].pool, Pool::Gemini);
    assert!(
        windows[0].used_percent < 100.0,
        "got {}",
        windows[0].used_percent
    );
}
