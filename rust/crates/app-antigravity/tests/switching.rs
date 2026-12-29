//! Golden and invariant tests for pure pool-switch decisions (`app_antigravity::switching`).
mod fixtures;

use app_antigravity::{
    errors::Pool,
    quota::{Bucket, Pools, QuotaReason, Window, parse_usage},
    switching::{
        ActiveSwitch, Decision, Facts, FreshListing, Listed, Notice, OffReason, Picks,
        RecheckFacts, ReturnMode, Row, RowState, SwitchRow, Verdict, Why, decide, is_verify_state,
        is_waiting_state, moved, recheck, verify,
    },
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
        let Some(e) = obj.get(name).and_then(Value::as_object) else {
            continue;
        };
        target.available = e.get("available").and_then(Value::as_bool);
        target.reset_at = e.get("reset_at").and_then(Value::as_f64);
        target.reason = reason(e.get("reason").and_then(Value::as_str).unwrap_or_default());
        target.buckets = e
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
    Some(pools)
}

fn decode_active(v: &Value) -> Option<ActiveSwitch<'_>> {
    let o = v.as_object()?;
    let s = |k| o.get(k).and_then(Value::as_str).unwrap_or_default();
    Some(ActiveSwitch {
        from_model: o.get("from_model").and_then(Value::as_str),
        from_pool: pool(s("from_pool")),
        to_model: s("to_model"),
        to_pool: pool(s("to_pool")),
    })
}

fn decode_wordings(v: &Value) -> BTreeMap<String, String> {
    v.as_object()
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn decode_row_state(text: &str) -> RowState {
    match text {
        "submitting" => RowState::Submitting,
        "cancelled" => RowState::Cancelled,
        "sent" => RowState::Sent,
        "verified" => RowState::Verified,
        "mismatched" => RowState::Mismatched,
        other => panic!("unknown row state: {other}"),
    }
}

#[test]
fn golden_decide_matches_python_and_counts_every_reason() {
    let all = fixtures::read(include_str!("golden/switching.json"));
    let cases = all["decide"].as_array().unwrap();
    let mut offers = 0usize;
    let mut early_true = 0usize;
    let mut early_false = 0usize;
    let mut marked_returned = 0usize;
    let mut silent_defers = 0usize;
    let mut lister_skipped = 0usize;
    let mut lister_called = 0usize;
    let mut by_why: BTreeMap<&'static str, usize> = BTreeMap::new();

    for c in cases {
        let name = c["name"].as_str().unwrap();
        let wordings = decode_wordings(&c["wordings"]);
        let pools = decode_pools(&c["reading"]);
        let active = decode_active(&c["active"]);
        let listed = decode_wordings(&c["listed"]);
        let lister_status = c["lister_status"].as_str().unwrap();
        let ours: Vec<String> = serde_json::from_value(c["ours"].clone()).unwrap();
        let facts = Facts {
            model_due: c["model_due"].as_bool().unwrap(),
            blocked_pool: pool(c["blocked_pool"].as_str().unwrap()),
            conversation_model: c["conversation_model"].as_str(),
            model_before_ours: c["before"].as_str(),
            ours: &ours,
            primary_home: c["primary_home"].as_bool().unwrap(),
            relay_takes_model: c["relay_takes_model"].as_bool(),
            credits_safe: Some(true),
            live_reading: pools.as_ref(),
            reading_at: c["reading_at"].as_f64(),
            stop_at: c["stop_at"].as_f64(),
            now: c["now"].as_f64().unwrap(),
            min_percent: c["min_percent"].as_i64(),
            return_mode: ReturnMode::from_code(c["return_mode"].as_i64()),
            picks: Picks::from_wordings(&wordings),
            active,
        };
        let mut asked = false;
        let got = decide(&facts, |model| {
            asked = true;
            match lister_status {
                "ok" if listed.contains_key(model) => Listed::Present,
                "ok" => Listed::Absent,
                "listing_unavailable" => Listed::Unavailable,
                "listing_stale" => Listed::Stale,
                other => panic!("unexpected lister_status: {other}"),
            }
        });
        let exp = &c["expected"];
        assert_eq!(asked, exp["lister_asked"].as_bool().unwrap(), "{name}");
        if asked {
            lister_called += 1;
        } else {
            lister_skipped += 1;
        }
        if let Some(eo) = exp["offer"].as_object() {
            let Decision::Offer(o) = got else {
                panic!("{name}: expected Offer, got {got:?}");
            };
            assert_eq!(
                (
                    o.model.as_str(),
                    o.pool.as_str(),
                    o.from_model.as_deref(),
                    o.from_pool.as_str(),
                    o.returning,
                    o.early,
                    u64::from(o.minimum),
                ),
                (
                    eo["model"].as_str().unwrap(),
                    eo["pool"].as_str().unwrap(),
                    eo["from_model"].as_str(),
                    eo["from_pool"].as_str().unwrap(),
                    eo["returning"].as_bool().unwrap(),
                    eo["early"].as_bool().unwrap(),
                    eo["min_percent"].as_u64().unwrap(),
                ),
                "{name}"
            );
            offers += 1;
            if o.early {
                early_true += 1;
            } else {
                early_false += 1;
            }
            if facts.model_due {
                assert!(!o.early, "{name}: due return must never be early");
            }
        } else {
            let Decision::Defer { why, mark_returned } = got else {
                panic!("{name}: expected Defer, got {got:?}");
            };
            let counted = why.filter(|w| w.counts_stand_aside()).map(Why::as_str);
            assert_eq!(
                (mark_returned, counted),
                (
                    exp["mark_returned"].as_bool().unwrap(),
                    exp["counted"].as_str()
                ),
                "{name}"
            );
            marked_returned += usize::from(mark_returned);
            match why {
                Some(w) => *by_why.entry(w.as_str()).or_insert(0) += 1,
                None => silent_defers += 1,
            }
        }
    }

    // Prove every single reason word is covered and no blank/default case hid another.
    assert!(offers >= 10, "offers={offers}");
    assert!(
        early_true >= 8 && early_false >= 3,
        "early={early_true}/{early_false}"
    );
    assert!(marked_returned >= 2, "marked_returned={marked_returned}");
    assert!(silent_defers >= 4, "silent_defers={silent_defers}");
    assert!(
        lister_skipped >= 20 && lister_called >= 15,
        "{lister_skipped} {lister_called}"
    );
    for required in [
        "no_model_picked",
        "wrong_pool_prefix",
        "relay_unsupported",
        "reading_unavailable",
        "reading_before_stop",
        "both_pools_spent",
        "below_threshold",
        "agy_reading_pending",
        "listing_unavailable",
        "listing_stale",
        "model_not_listed",
        "user_picked_other",
    ] {
        assert!(
            by_why.get(required).copied().unwrap_or(0) >= 1,
            "missing reason {required}: {by_why:?}"
        );
    }
}

#[test]
fn golden_recheck_moved_and_verify_match_python() {
    let all = fixtures::read(include_str!("golden/switching.json"));

    let mut recheck_yes = 0usize;
    let mut recheck_no = 0usize;
    for c in all["recheck"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let wordings = decode_wordings(&c["wordings"]);
        let active = decode_active(&c["active"]);
        let listed = c["listed"]
            .as_object()
            .map(|_| decode_wordings(&c["listed"]));
        let fresh = listed.as_ref().map(|models| FreshListing {
            taken_at: c["taken_at"].as_f64().unwrap(),
            models,
        });
        let facts = RecheckFacts {
            armed: Some(c["armed"].as_bool().unwrap()),
            credits_safe: Some(true),
            from_pool: pool(c["from_pool"].as_str().unwrap()),
            target_pool: pool(c["target_pool"].as_str().unwrap()),
            model: c["model"].as_str().unwrap(),
            returning: c["returning"].as_bool().unwrap(),
            return_mode: Some(ReturnMode::from_code(c["return_mode"].as_i64())),
            active,
            picks: Picks::from_wordings(&wordings),
            fresh_listing: fresh,
            now: c["now"].as_f64().unwrap(),
        };
        let got = recheck(&facts);
        assert_eq!(got, c["expected"].as_bool().unwrap(), "{name}");
        if got {
            recheck_yes += 1;
        } else {
            recheck_no += 1;
        }
    }
    assert!(
        recheck_yes >= 4 && recheck_no >= 10,
        "{recheck_yes} {recheck_no}"
    );

    let mut moved_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for c in all["moved"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let row_state = match c["kind"].as_str().unwrap() {
            "none" => SwitchRow::None,
            "pending" => SwitchRow::Pending {
                to_model: c["to_model"].as_str().unwrap(),
            },
            "recorded" => SwitchRow::Recorded(decode_row_state(c["row_state"].as_str().unwrap())),
            other => panic!("unknown kind: {other}"),
        };
        let got = moved(
            row_state,
            c["record_state"].as_str().unwrap(),
            c["sending_model"].as_str(),
        );
        assert_eq!(got.map(RowState::as_str), c["expected"].as_str(), "{name}");
        *moved_counts
            .entry(got.map_or("none", RowState::as_str))
            .or_insert(0) += 1;
    }
    assert_eq!(moved_counts.get("submitting").copied(), Some(1));
    assert_eq!(moved_counts.get("cancelled").copied(), Some(7));
    assert_eq!(moved_counts.get("sent").copied(), Some(1));
    assert!(moved_counts.get("none").copied().unwrap_or(0) >= 50);

    let mut verified_sw = 0usize;
    let mut verified_ret = 0usize;
    let mut mismatched = 0usize;
    let mut unchanged = 0usize;
    for c in all["verify"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let row = Row {
            state: decode_row_state(c["row_state"].as_str().unwrap()),
            to_model: c["to_model"].as_str().unwrap(),
            returning: c["returning"].as_bool().unwrap(),
        };
        let got = verify(&row, c["answer_model"].as_str());
        let exp = &c["expected"];
        assert_eq!(
            (
                got.row_state().map(RowState::as_str),
                got.mark_returned(),
                got.notice().map(Notice::kind),
                got.trip().map(OffReason::as_str),
            ),
            (
                exp["new_state"].as_str(),
                exp["mark_returned"].as_bool().unwrap(),
                exp["notice"].as_str(),
                exp["trip"].as_str(),
            ),
            "{name}"
        );
        let (actual_model, actual_count) = match &got {
            Verdict::Unchanged => {
                unchanged += 1;
                (None, None)
            }
            Verdict::Verified {
                answer_model,
                count,
                mark_returned,
                ..
            } => {
                if *mark_returned {
                    verified_ret += 1;
                } else {
                    verified_sw += 1;
                }
                (Some(answer_model.as_str()), Some(*count))
            }
            Verdict::Mismatched {
                answer_model,
                count,
                ..
            } => {
                mismatched += 1;
                (Some(answer_model.as_str()), Some(*count))
            }
        };
        assert_eq!(
            (actual_model, actual_count),
            (exp["answer_model"].as_str(), exp["count"].as_str()),
            "{name}"
        );
    }
    assert_eq!(verified_sw, 4);
    assert_eq!(verified_ret, 4);
    assert_eq!(mismatched, 4);
    assert!(unchanged >= 40, "unchanged={unchanged}");
}

#[test]
fn credits_uncertainty_and_doubt_always_fail_closed() {
    let raw = serde_json::json!({"command":{"data":{"groups":[{"buckets":[
        {"id":"3p-5h","window":"5h","remaining_fraction":0.8,"reset_time":"2026-12-31T00:00:00Z"},
        {"id":"3p-weekly","window":"weekly","remaining_fraction":0.8,"reset_time":"2026-12-31T00:00:00Z"}
    ]}]}}});
    let pools = parse_usage(raw.to_string().as_bytes());
    let mut listed = BTreeMap::new();
    listed.insert("claude-opus-5-5-high".to_owned(), "Claude".to_owned());

    for credits_safe in [None, Some(false)] {
        let facts = Facts {
            model_due: false,
            blocked_pool: Pool::Gemini,
            conversation_model: Some("gemini-4-neon-medium"),
            model_before_ours: None,
            ours: &[],
            primary_home: true,
            relay_takes_model: Some(true),
            credits_safe,
            live_reading: Some(&pools),
            reading_at: Some(19990.0),
            stop_at: Some(19950.0),
            now: 20000.0,
            min_percent: Some(10),
            return_mode: ReturnMode::Back,
            picks: Picks {
                to_claude: Some("claude-opus-5-5-high"),
                to_gemini: None,
            },
            active: None,
        };
        let mut called = false;
        let got = decide(&facts, |_| {
            called = true;
            Listed::Present
        });
        assert!(
            !called,
            "lister must not run when credits_safe={credits_safe:?}"
        );
        assert_eq!(
            got,
            Decision::Defer {
                why: Some(Why::AiCreditsNotSafe),
                mark_returned: false,
            }
        );
        assert_eq!(Why::AiCreditsNotSafe.as_str(), "ai_credits_not_safe");
        assert!(!Why::AiCreditsNotSafe.counts_stand_aside());
    }

    // Any doubt in recheck returns false.
    let base = || RecheckFacts {
        armed: Some(true),
        credits_safe: Some(true),
        from_pool: Pool::Gemini,
        target_pool: Pool::ClaudeGpt,
        model: "claude-opus-5-5-high",
        returning: false,
        return_mode: Some(ReturnMode::Back),
        active: None,
        picks: Picks {
            to_claude: Some("claude-opus-5-5-high"),
            to_gemini: None,
        },
        fresh_listing: Some(FreshListing {
            taken_at: 19990.0,
            models: &listed,
        }),
        now: 20000.0,
    };
    assert!(recheck(&base()));
    for mutate in [
        (|f: &mut RecheckFacts| f.armed = None) as fn(&mut RecheckFacts),
        |f| f.credits_safe = None,
        |f| f.credits_safe = Some(false),
        |f| f.now = f64::NAN,
        |f| {
            if let Some(ref mut fl) = f.fresh_listing {
                fl.taken_at = f64::NAN;
            }
        },
        |f| {
            f.returning = true;
            f.return_mode = None;
            f.active = Some(ActiveSwitch {
                from_model: Some("claude-opus-5-5-high"),
                from_pool: Pool::ClaudeGpt,
                to_model: "gemini-4-neon-medium",
                to_pool: Pool::Gemini,
            });
        },
    ] {
        let mut f = base();
        mutate(&mut f);
        assert!(!recheck(&f));
    }

    for s in "waiting_reset waiting_poll waiting_for_app waiting_for_loaded_thread waiting_for_usage waiting_retry waiting_backoff".split(' ') {
        assert!(is_waiting_state(s) && !is_verify_state(s));
    }
    for s in "turn_started turn_completed recovered recovery_turn_failed handed_over".split(' ') {
        assert!(is_verify_state(s) && !is_waiting_state(s));
    }
}
