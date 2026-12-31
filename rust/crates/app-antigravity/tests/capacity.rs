mod fixtures;
use app_antigravity::{
    admission,
    capacity::*,
    errors::{Category, ErrorShape, Form, Pool},
    quota::{self, Bucket, Pools, QuotaReason, Window},
    switching::{self, ActiveSwitch, Decision, Listed, ReturnMode, RowState},
};
use serde_json::{Value, json};
const NOW: f64 = 20000.0;
fn pool(v: &Value) -> Pool {
    match v.as_str() {
        Some("gemini") => Pool::Gemini,
        Some("claude_gpt") => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}
fn cat(v: &Value) -> Category {
    match v.as_str() {
        Some("server_5xx") => Category::Server5xx,
        Some("usage_limit") => Category::UsageLimit,
        _ => Category::Unknown,
    }
}
fn reading(kind: &str) -> Option<Pools> {
    if kind == "none" {
        return None;
    }
    let reason = match kind {
        "failed" => QuotaReason::AgyFailed,
        "pending" => QuotaReason::AgyReadingPending,
        _ => QuotaReason::LiveReading,
    };
    let mut pools = quota::unread(reason);
    let left = match kind {
        "spent" => (0.0, 0.5),
        "low_5h" => (0.09, 0.8),
        "low_weekly" => (0.5, 0.2),
        _ => (0.5, 0.5),
    };
    for p in [&mut pools.gemini, &mut pools.claude_gpt] {
        if reason == QuotaReason::LiveReading {
            p.available = Some(kind != "spent");
            p.buckets = [(Window::FiveHours, left.0), (Window::Weekly, left.1)]
                .into_iter()
                .map(|(window, n)| Bucket {
                    id: "example".into(),
                    window: Some(window),
                    disabled: false,
                    remaining: Some(n),
                    fraction: true,
                    reset_at: Some(NOW + 3600.0),
                })
                .collect();
        }
    }
    Some(pools)
}
fn active_from(v: &Value) -> Option<ActiveSwitch<'_>> {
    v.as_object()?;
    Some(ActiveSwitch {
        from_model: v["from_model"].as_str(),
        from_pool: pool(&v["from_pool"]),
        to_model: v["to_model"].as_str().unwrap(),
        to_pool: pool(&v["to_pool"]),
    })
}

#[test]
fn python_retry_and_fallback_decisions() {
    let all = fixtures::read(include_str!("golden/capacity.json"));
    let mut count = 0;
    let mut strict = 0;
    for c in all["retries"].as_array().unwrap() {
        count += 1;
        let f = &c["failure"];
        let shape = ErrorShape {
            code: Some("sample".into()),
            status: None,
            form: if f["form"] == "tagged" {
                Form::Tagged
            } else {
                Form::Absent
            },
            has_message: true,
            capacity_reason: f["capacity_reason"].as_str().map(str::to_owned),
            grpc: None,
            asked_wait: f["asked_wait"].as_u64(),
            antigravity: true,
        };
        let facts = admission::Facts {
            shape: &shape,
            category: cat(&f["category"]),
            conversation_pool: pool(&f["conversation_pool"]),
            blocked_pool: pool(&f["blocked_pool"]),
            turn_id: f["turn_id"].as_str().unwrap_or(""),
            ordinal: f["ordinal"].as_u64(),
            retry_after: f["retry_after"].as_u64(),
        };
        let chain = if c["started"] == "first" {
            Chain::First
        } else {
            Chain::Existing(c["started"].as_f64())
        };
        let got = app_antigravity::capacity::admission(&facts, chain, NOW, c["hours"].as_i64());
        assert_eq!(
            got == Retry::Capacity,
            c["admission"].as_bool().unwrap(),
            "{c}"
        );
        if got == Retry::Unknown {
            strict += 1;
        }
        let got = gate(
            true,
            cat(&f["category"]),
            Some(true),
            c["started"].as_f64(),
            NOW,
            c["hours"].as_i64(),
        );
        assert_eq!(got == Retry::Capacity, c["gate"].as_bool().unwrap(), "{c}");
    }
    for c in all["models"].as_array().unwrap() {
        count += 1;
        let pools = reading(c["reading_kind"].as_str().unwrap());
        let ours: Vec<String> = serde_json::from_value(c["ours"].clone()).unwrap();
        let listed = c["listed"].as_array().unwrap();
        let shared = switching::Facts {
            model_due: c["model_due"] == true,
            blocked_pool: pool(&c["pool"]),
            conversation_model: c["model"].as_str(),
            model_before_ours: None,
            ours: &ours,
            primary_home: c["primary"] == true,
            relay_takes_model: c["relay"].as_bool(),
            credits_safe: Some(true),
            live_reading: pools.as_ref(),
            reading_at: c["reading_at"].as_f64(),
            stop_at: c["stop_at"].as_f64(),
            now: NOW,
            min_percent: None,
            return_mode: ReturnMode::Back,
            picks: switching::Picks::default(),
            active: active_from(&c["active"]),
        };
        let facts = FallbackFacts {
            shared,
            ledger_known: true,
            conversation_pool: pool(&c["pool"]),
            category: cat(&c["category"]),
            at_capacity: c["at_capacity"].as_bool(),
            continuations: c["continuations"].as_u64(),
            attempts: c["attempts"].as_i64(),
            picks: Picks {
                gemini: c["picked"].as_str(),
                claude_gpt: c["picked"].as_str(),
            },
        };
        let mut asked = false;
        let got = decide(&facts, |model| {
            asked = true;
            match c["lister"].as_str().unwrap() {
                "listing_unavailable" => Listed::Unavailable,
                "listing_stale" => Listed::Stale,
                _ if listed.iter().any(|v| v == model) => Listed::Present,
                _ => Listed::Absent,
            }
        });
        if got.why == Some(StandAside::Unknown) {
            assert!(matches!(got.selection, Decision::Defer { .. }));
            assert!(c["strict"] == true || c["expected"].is_null(), "{c}");
            strict += 1;
            continue;
        }
        let count = got.count();
        let offer = match got.selection {
            Decision::Offer(o) => {
                json!({"model":o.model,"pool":o.pool.as_str(),"returning":o.returning,"min":o.minimum,"early":o.early})
            }
            Decision::Defer { .. } => Value::Null,
        };
        assert_eq!(offer, c["expected"], "{c}");
        assert_eq!(count, c["count"].as_str(), "{c}");
        assert_eq!(got.mark_returned, c["returned"].as_bool().unwrap(), "{c}");
        assert_eq!(asked, c["lister_asked"].as_bool().unwrap(), "{c}");
    }
    for c in all["rechecks"].as_array().unwrap() {
        count += 1;
        let listed = c["listed"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| (v.as_str().unwrap().to_owned(), "example".to_owned()))
            .collect();
        let facts = switching::RecheckFacts {
            armed: c["armed"].as_bool(),
            credits_safe: Some(true),
            from_pool: Pool::Gemini,
            target_pool: Pool::Gemini,
            model: c["model"].as_str().unwrap(),
            returning: c["returning"] == true,
            return_mode: Some(ReturnMode::Back),
            active: active_from(&c["active"]),
            picks: switching::Picks::default(),
            fresh_listing: Some(switching::FreshListing {
                taken_at: NOW - c["age"].as_f64().unwrap(),
                models: &listed,
            }),
            now: NOW,
        };
        assert_eq!(
            recheck(
                &facts,
                Picks {
                    gemini: c["picked"].as_str(),
                    claude_gpt: None
                }
            ),
            c["expected"].as_bool().unwrap(),
            "{c}"
        );
    }
    println!("capacity: {count} cases, {strict} stricter projections");
}

#[test]
fn evening_capacity_retries_end_at_persons_ceiling() {
    assert_eq!(
        (0..7).map(base_wait).collect::<Vec<_>>(),
        vec![60, 120, 240, 300, 300, 300, 300]
    );
    assert_eq!(
        gate(
            true,
            Category::Server5xx,
            Some(true),
            Some(NOW - 7199.0),
            NOW,
            None
        ),
        Retry::Capacity
    );
    assert_eq!(
        gate(
            true,
            Category::Server5xx,
            Some(true),
            Some(NOW - 7200.0),
            NOW,
            None
        ),
        Retry::Defer
    );
    assert_eq!(
        gate(true, Category::Server5xx, None, Some(NOW - 10.0), NOW, None),
        Retry::Unknown
    );
    assert_eq!(ceiling_hours(Some(5)), 2);
    assert_eq!(attempts(Some(6)), 2);
}

#[test]
fn evening_pool_switch_owns_the_return_after_a_fallback() {
    let m = ActiveSwitch {
        from_model: Some("gemini-example-low"),
        from_pool: Pool::Gemini,
        to_model: "gemini-example-high",
        to_pool: Pool::Gemini,
    };
    let fallback = SwitchRecord {
        models: m,
        state: RowState::Verified,
        returning: false,
        returned_at: None,
        switched_at: NOW - 1.0,
    };
    let cross = SwitchRecord {
        models: ActiveSwitch {
            from_model: m.from_model,
            from_pool: Pool::Gemini,
            to_model: "claude-example",
            to_pool: Pool::ClaudeGpt,
        },
        state: RowState::Sent,
        switched_at: NOW,
        ..fallback
    };
    let rows = [fallback, cross];
    assert_eq!(active(&rows, Owner::Capacity), Some(m));
    assert_eq!(active(&rows, Owner::PoolSwitch), Some(cross.models));
    assert_eq!(
        first_model(&rows, Owner::PoolSwitch, m.to_model),
        m.from_model.unwrap()
    );
    assert!(settles(Owner::PoolSwitch, Owner::Capacity));
    assert!(!settles(Owner::Capacity, Owner::PoolSwitch));
    assert_eq!(recent_to(&rows, Pool::Gemini, NOW - 2.0), None);
    assert_eq!(recent_to(&rows, Pool::ClaudeGpt, NOW - 2.0), Some(NOW));
    let row = switching::Row {
        state: RowState::Sent,
        to_model: m.to_model,
        returning: false,
    };
    assert!(verify(&row, Some(m.to_model)).notice().is_none());
    assert!(verify(&row, Some("claude-example")).trip().is_some());
}
