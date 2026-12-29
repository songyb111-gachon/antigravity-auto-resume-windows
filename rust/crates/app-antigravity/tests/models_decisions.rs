//! Golden table verification of `direction_for_pool`, `reading_problem`, and `earlier_reset_for`
//! against Python 0.1.2 (`golden/export2_models.py`).
mod fixtures;
use app_antigravity::{
    errors::{Category, Pool},
    models::{ReadingProblem, WaitingStop, direction_for_pool, earlier_reset_for, reading_problem},
    quota::{Bucket, Pools, QuotaReason, Reading, Window, parse_usage},
};
use serde_json::Value;
use std::collections::BTreeMap;

fn pool(text: &str) -> Pool {
    match text {
        "gemini" => Pool::Gemini,
        "claude_gpt" => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}

fn category(text: &str) -> Option<Category> {
    match text {
        "usage_limit" => Some(Category::UsageLimit),
        "server_5xx" => Some(Category::Server5xx),
        "timeout" => Some(Category::Timeout),
        _ => None,
    }
}

fn reason(text: &str) -> QuotaReason {
    match text {
        "live_reading" => QuotaReason::LiveReading,
        "agy_reading_pending" => QuotaReason::AgyReadingPending,
        "agy_failed" => QuotaReason::AgyFailed,
        "agy_timeout" => QuotaReason::AgyTimeout,
        "pool_absent" => QuotaReason::PoolAbsent,
        _ => QuotaReason::AgyOutputUnreadable,
    }
}

fn decode_pools(v: &Value) -> Option<Pools> {
    let obj = v.as_object()?;
    let mut pools = parse_usage(b"");
    for (name, target) in [
        ("gemini", &mut pools.gemini),
        ("claude_gpt", &mut pools.claude_gpt),
    ] {
        let Some(entry) = obj.get(name).and_then(Value::as_object) else {
            continue;
        };
        apply_entry(target, entry);
    }
    Some(pools)
}

fn apply_entry(target: &mut Reading, entry: &serde_json::Map<String, Value>) {
    target.available = entry.get("available").and_then(Value::as_bool);
    target.reset_at = entry.get("reset_at").and_then(Value::as_f64);
    target.reason = reason(
        entry
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    target.buckets = entry
        .get("buckets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|b| Bucket {
                    id: b["id"].as_str().unwrap_or_default().to_owned(),
                    window: match b["window"].as_str() {
                        Some("5h") => Some(Window::FiveHours),
                        Some("weekly") => Some(Window::Weekly),
                        _ => None,
                    },
                    disabled: b["disabled"].as_bool().unwrap_or(false),
                    remaining: b["remaining"].as_f64(),
                    fraction: b["fraction"].as_bool().unwrap_or(false),
                    reset_at: b["reset_at"].as_f64(),
                })
                .collect()
        })
        .unwrap_or_default();
}

#[test]
fn golden_model_decisions() {
    let all = fixtures::read(include_str!("golden/models_decisions.json"));

    let directions = all["directions"].as_array().unwrap();
    assert!(directions.len() >= 4);
    for c in directions {
        let got = direction_for_pool(pool(c["from_pool"].as_str().unwrap()));
        assert_eq!(got.map(|d| d.wording), c["wording"].as_str(), "{c}");
        assert_eq!(got.map(|d| d.target.as_str()), c["target"].as_str(), "{c}");
    }

    let problems = all["reading_problems"].as_array().unwrap();
    let mut ready = 0usize;
    let mut seen = BTreeMap::new();
    for c in problems {
        let pools = decode_pools(&c["reading"]);
        let got = reading_problem(
            pools.as_ref(),
            c["reading_at"].as_f64(),
            c["stop_at"].as_f64(),
            pool(c["target_pool"].as_str().unwrap()),
            u8::try_from(c["min_percent"].as_u64().unwrap()).unwrap(),
            c["now"].as_f64().unwrap(),
        );
        let got_word = got.map(ReadingProblem::as_str);
        assert_eq!(got_word, c["expected"].as_str(), "{c}");
        if let Some(word) = got_word {
            *seen.entry(word).or_insert(0usize) += 1;
        } else {
            ready += 1;
        }
    }
    assert!(ready >= 10, "ready={ready}");
    assert_eq!(seen.len(), 5, "all five problem words covered: {seen:?}");

    let resets = all["earlier_resets"].as_array().unwrap();
    let mut found_some = 0usize;
    let mut found_none = 0usize;
    for c in resets {
        let waiting: Vec<WaitingStop> = c["waiting"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| WaitingStop {
                category: row["category"].as_str().and_then(category),
                blocked_pool: pool(row["blocked_pool"].as_str().unwrap_or_default()),
            })
            .collect();
        let pools = decode_pools(&c["reading"]);
        let wordings: BTreeMap<String, String> = c["wordings"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()))
            .collect();
        let got = earlier_reset_for(
            &waiting,
            pools.as_ref(),
            c["now"].as_f64().unwrap(),
            &wordings,
        );
        assert_eq!(got, c["expected"].as_f64(), "{c}");
        if got.is_some() {
            found_some += 1;
        } else {
            found_none += 1;
        }
    }
    assert!(
        found_some >= 10 && found_none >= 100,
        "{found_some} {found_none}"
    );
}

#[test]
fn non_finite_inputs_fail_closed() {
    let raw = serde_json::json!({"command":{"data":{"groups":[{"buckets":[
        {"id":"3p-5h","window":"5h","remaining_fraction":0.5,"reset_time":"2026-12-31T00:00:00Z"},
        {"id":"3p-weekly","window":"weekly","remaining_fraction":0.5,"reset_time":"2026-12-31T00:00:00Z"}
    ]}]}}});
    let pools = parse_usage(raw.to_string().as_bytes());
    assert_eq!(
        reading_problem(
            Some(&pools),
            Some(1000.0),
            Some(900.0),
            Pool::ClaudeGpt,
            10,
            f64::NAN
        ),
        Some(ReadingProblem::ReadingUnavailable)
    );
    assert_eq!(
        reading_problem(
            Some(&pools),
            Some(f64::NAN),
            Some(900.0),
            Pool::ClaudeGpt,
            10,
            1000.0
        ),
        Some(ReadingProblem::ReadingUnavailable)
    );
    assert_eq!(
        reading_problem(
            Some(&pools),
            Some(1000.0),
            Some(f64::INFINITY),
            Pool::ClaudeGpt,
            10,
            1000.0
        ),
        Some(ReadingProblem::ReadingUnavailable)
    );
    let mut wordings = BTreeMap::new();
    wordings.insert("pool_switch_to_claude".into(), "claude-sonnet".into());
    let waiting = [WaitingStop {
        category: Some(Category::UsageLimit),
        blocked_pool: Pool::Gemini,
    }];
    assert_eq!(
        earlier_reset_for(&waiting, Some(&pools), f64::NAN, &wordings),
        None
    );
}
