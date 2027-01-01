//! Examples from the published adapter, with each public answer checked separately.
use app_antigravity::delivery::{confirm_live_delivery, parse_rows};
use app_antigravity::errors::{Pool, pool_for_model};
use app_antigravity::models::prefix;
use app_antigravity::quota::{QuotaReason, parse_usage, pool_ready, pool_usage};
use serde_json::{Value, json};

#[test]
fn stopped_models_and_sendable_names() {
    use Pool::*;
    assert_eq!(pool_for_model(None), Unknown);
    for (name, expected) in [
        ("gemini-2.5-pro", Gemini),
        ("Gemini-3-Flash", Gemini),
        ("gemini-4-neon-high", Gemini),
        ("gemini-4-carbon-high", Gemini),
        ("gemini-4-hydrogen-high", Gemini),
        ("gemini-helium-high", Gemini),
        ("claude-opus-5-5-high", ClaudeGpt),
        ("claude-sonnet-5-5-high", ClaudeGpt),
        ("claude-4-sonnet", ClaudeGpt),
        ("gpt-5.2", ClaudeGpt),
        ("", Unknown),
        ("mystery-model", Unknown),
        ("Orchestrator (Neon)", Unknown),
        ("Orchestrator (Carbon)", Unknown),
    ] {
        assert_eq!(pool_for_model(Some(name)), expected, "{name}");
        assert_eq!(prefix(name), expected, "{name}");
    }
    assert_eq!(pool_for_model(Some("o3-mini")), ClaudeGpt);
    for alias in ["gemini-pro-orchestrator", "gemini-pro-orchestrator-neon"] {
        assert_eq!(pool_for_model(Some(alias)), Gemini);
        assert_eq!(prefix(alias), Unknown);
    }
}

#[test]
fn only_the_blocked_pool_with_safe_credits_can_open() {
    use Pool::*;
    for (g, c) in [(1, 0), (0, 1), (1, 1)] {
        let usage = json!({"command":{"data":{"groups":[{"buckets":[
            {"id":"gemini-5h","window":"5h","remaining_fraction":g},
            {"id":"3p-5h","window":"5h","remaining_fraction":c}
        ]}]}}});
        let mut pools = parse_usage(usage.to_string().as_bytes());
        pools.gemini.reset_at = Some(9000.);
        pools.claude_gpt.reset_at = Some(3000.);
        for (pool, left) in [(Gemini, g), (ClaudeGpt, c)] {
            assert_eq!(
                pool_ready(Some(&pools), pool, Some(true)).0,
                Some(left == 1)
            );
            for safe in [Some(true), Some(false), None] {
                let projected = pool_usage(Some(&pools), pool, safe, false);
                if safe == Some(true) {
                    assert_eq!(projected.available, Some(left == 1));
                    let reset = if pool == Gemini { 9000. } else { 3000. };
                    assert_eq!(projected.reset_at, Some(reset));
                } else {
                    assert_eq!(projected.available, None);
                    assert_eq!(projected.reason, QuotaReason::AiCreditsNotSafe);
                }
            }
        }
        assert_eq!(
            pool_ready(Some(&pools), Unknown, Some(true)),
            (None, QuotaReason::UnknownBlockedPool)
        );
    }
}

const MARK: &str = "[antigravity-auto-resume:bbbbbbbbbbbbbbbb]";

fn request(step: i64, content: &str) -> Value {
    json!({"type":"USER_INPUT","step_index":step,"source":"USER_EXPLICIT","content":content})
}

#[test]
fn only_one_later_request_body_confirms_delivery() {
    let body = format!("<USER_REQUEST>\nContinue {MARK}\n</USER_REQUEST>");
    let good = request(4, &body);
    let mut system = good.clone();
    system["source"] = json!("SYSTEM");
    let metadata =
        format!("<USER_REQUEST>\nContinue\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\n{MARK}");
    for (rows, sent) in [
        (vec![good.clone()], true),
        (vec![request(2, &body)], false),
        (vec![request(4, &metadata)], false),
        (vec![system], false),
        (vec![good.clone(), request(4, "another")], false),
        (vec![good, request(3, "earlier")], false),
        (vec![request(4, &format!("{MARK} {MARK}"))], false),
    ] {
        let rows: Vec<_> = rows.into_iter().map(Some).collect();
        let parsed = parse_rows(&rows, true).unwrap();
        assert_eq!(
            confirm_live_delivery(&parsed, MARK, 2).confirmed == Some(true),
            sent,
            "{rows:?}"
        );
    }
}

#[test]
fn a_truncated_input_and_an_echo_prove_nothing() {
    let mut row = request(1, MARK);
    row["model"] = json!("claude-4-sonnet");
    let error = json!({"type":"ERROR_MESSAGE","step_index":2,"error":"sample"});
    let parsed = parse_rows(&[Some(row.clone()), Some(error)], true).unwrap();
    assert_eq!(
        parsed.conversation_model.as_deref(),
        Some("claude-4-sonnet")
    );
    assert_eq!(parsed.conversation_pool, Pool::ClaudeGpt);
    assert_eq!(parsed.errors.len(), 1);
    assert_eq!(parsed.markers, [MARK]);
    assert_eq!(
        confirm_live_delivery(&parsed, MARK, -1).confirmed,
        Some(true)
    );
    let other = "[antigravity-auto-resume:cccccccccccccccc]";
    assert_eq!(
        confirm_live_delivery(&parsed, other, -1).confirmed,
        Some(false)
    );
    row["truncated_fields"] = json!(["content"]);
    let echo = json!({"type":"PLANNER_RESPONSE","step_index":2,"content":MARK});
    let parsed = parse_rows(&[Some(row), Some(echo)], true).unwrap();
    assert_eq!(
        confirm_live_delivery(&parsed, MARK, -1).confirmed,
        Some(false)
    );
}

#[test]
fn the_first_step_has_one_special_summary_value() {
    use app_antigravity::steps::names_user_step;
    for (last, step, agrees) in [
        (-1, 0, true),
        (0, 0, true),
        (4, 4, true),
        (-1, 4, false),
        (0, 4, false),
        (4, 0, false),
        (-2, 0, false),
    ] {
        assert_eq!(names_user_step(&json!(last), &json!(step)), Some(agrees));
    }
    for (last, step) in [
        (Value::Null, json!(0)),
        (json!(-1), Value::Null),
        (json!(0), Value::Null),
        (json!(true), json!(1)),
        (json!("0"), json!(0)),
    ] {
        assert_eq!(names_user_step(&last, &step), None);
    }
}

#[test]
fn both_bindings_and_a_safe_argument_are_required_before_publication() {
    use app_antigravity::relay::{
        NotStarted, Outcome, Refusal, SendAnswer,
        document::Identity,
        watcher::{Draft, DraftFacts},
    };
    let home = "a1".repeat(32);
    let run = Identity {
        pid: 7,
        started_at: 900.,
    };
    let draft = |relay, home_key, text| {
        Draft::new(DraftFacts {
            id: "0123456789abcdef0123456789abcdef",
            conversation: "0a1b2c3d-0001-4000-8000-000000000001",
            text,
            relay,
            home_key,
            record_claim: None,
        })
    };
    let refused = |why| SendAnswer::NotStarted(NotStarted::Relay(Outcome::Refused(why)));
    assert!(draft(Some(run), Some(&home), MARK).is_ok());
    for (relay, key) in [(None, Some(home.as_str())), (Some(run), None), (None, None)] {
        assert_eq!(
            draft(relay, key, MARK).unwrap_err(),
            refused(Refusal::Unbound)
        );
    }
    for text in [
        "ordinary text",
        "[antigravity-auto-resume:bbbbbbbbbbbbbbbbf]",
    ] {
        assert_eq!(
            draft(Some(run), Some(&home), text).unwrap_err(),
            SendAnswer::NotStarted(NotStarted::Preflight)
        );
    }
    let words = format!("--model=other {MARK}");
    assert_eq!(
        draft(Some(run), Some(&home), &words).unwrap_err(),
        refused(Refusal::Text)
    );
    assert!(draft(Some(run), Some(&home), "--model=other").is_err());
}

fn pools(buckets: Value) -> app_antigravity::quota::Pools {
    let usage = json!({"command":{"data":{"groups":[{"buckets":buckets}]}}});
    parse_usage(usage.to_string().as_bytes())
}

#[test]
fn only_empty_enabled_windows_determine_the_last_reset() {
    let early = "2026-12-14T11:41:40Z";
    let late = "2026-12-15T11:41:40Z";
    let at = 1797248500.;
    let gem = json!({"id":"gemini-weekly","remaining_fraction":0,"reset_time":early});
    let disabled = json!({"id":"gemini-5h","remaining_fraction":0.98993,"disabled":true});
    for (left, expected) in [(0., at + 86400.), (0.5, at)] {
        let got = pools(json!([gem,disabled,
            {"id":"3p-weekly","remaining_fraction":left,"reset_time":late},
            {"id":"3p-5h","remaining_fraction":0,"reset_time":early}
        ]));
        assert_eq!(got.gemini.available, Some(false));
        assert_eq!(got.gemini.reset_at, Some(at));
        assert_eq!(got.claude_gpt.available, Some(false));
        assert_eq!(got.claude_gpt.reset_at, Some(expected));
    }
    let got = pools(json!([disabled, {"id":"3p-weekly","remaining_fraction":0}]));
    assert_eq!(got.gemini.reason, QuotaReason::NoBindingBucket);
    assert_eq!(got.claude_gpt.available, Some(false));
    assert_eq!(got.claude_gpt.reset_at, None);
    let got = pools(json!([
        {"id":"gemini-weekly","remaining_amount":12,"reset_time":early},
        {"id":"gemini-5h","remaining_amount":0,"reset_time":early}
    ]));
    assert_eq!(got.gemini.reset_at, Some(at));
    assert_eq!(got.claude_gpt.reason, QuotaReason::PoolAbsent);
}

#[test]
fn a_reset_has_to_name_a_time_zone() {
    let at = 1797248500.;
    for (time, value) in [
        (json!("2026-12-14T11:41:40Z"), Some(at)),
        (json!("2026-12-14T11:41:40.000000000Z"), Some(at)),
        (json!("2026-12-14T20:41:40+09:00"), Some(at)),
        (json!("2026-12-14t11:41:40.5z"), Some(at + 0.5)),
        (json!("2026-12-14T11:41:40"), None),
        (json!("2026-12-14 11:41:40Z"), None),
        (json!("2026-13-14T11:41:40Z"), None),
        (json!(1796724000), None),
    ] {
        let got = pools(json!([{"id":"gemini-weekly","remaining_fraction":0,"reset_time":time}]));
        assert_eq!(got.gemini.reset_at, value, "{time}");
        assert_eq!(got.gemini.available, value.map(|_| false));
    }
}
