mod fixtures;
use app_antigravity::{
    errors::Pool,
    quota::{self, QuotaReason, Window},
    resets::{Counted, Family, Rule, RuleState},
    switching::Picks,
    wake::*,
};
use serde_json::Value;
const NOW: f64 = 1_000_000.0;
fn recovery(c: &Value) -> Recovery<'_> {
    Recovery {
        state: c["state"].as_str(),
        usage_limit: c["category"].as_str().map(|word| word == "usage_limit"),
        held: Some(!c["hold"].is_null()),
        retry_at: c["next_retry_at"].as_f64(),
        reset_at: c["reset_at"].as_f64(),
        not_before: c["not_before"].as_f64(),
        blocked_pool: Pool::Gemini,
    }
}
fn armed(a: bool, b: bool) -> Armed {
    Armed {
        runtime: Some(a),
        stored: Some(b),
    }
}
fn on() -> Armed {
    armed(true, true)
}

#[test]
fn python_wake_decisions() {
    let all = fixtures::read(include_str!("golden/wake.json"));
    let mut n = 0;
    let mut stricter = 0;
    for c in all["recoveries"].as_array().unwrap() {
        n += 1;
        let got = earliest(
            NOW,
            c["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| recovery_due(recovery(row))),
        );
        assert_eq!(got.at, c["expected"].as_f64(), "{c}");
        if got.unknown {
            stricter += 1;
        }
    }
    // What each recorded case is, in its own words: a time is only ever unknown where a fact is missing.
    let pools_due = [
        Due::At(NOW + 300.0), // spent, and back before the first
        Due::None,            // usable now
        Due::Unknown,         // nobody knows whether it is spent
        Due::None,            // already back
        Due::Unknown,         // spent, with no time
        Due::None,            // no model chosen
        Due::Unknown,         // the chosen model belongs to the quota that stopped
        Due::None,            // held by a person
        Due::At(NOW + 700.0), // not before the time a person set
    ];
    let cases = all["pools"].as_array().unwrap();
    assert_eq!(cases.len(), pools_due.len());
    for (c, due) in cases.iter().zip(pools_due) {
        n += 1;
        let mut pools = quota::unread(QuotaReason::LiveReading);
        pools.claude_gpt.available = c["available"].as_bool();
        pools.claude_gpt.reset_at = c["reset"].as_f64();
        let got = earlier_pool_reset(
            on(),
            recovery(&c["row"]),
            Picks {
                to_claude: c["pick"].as_str(),
                to_gemini: None,
            },
            Some(&pools),
            NOW,
        );
        assert_eq!(got, due, "{c}");
        if due != c["expected"].as_f64().map_or(Due::None, Due::At) {
            stricter += 1;
        }
    }
    for c in all["combined"].as_array().unwrap() {
        n += 1;
        let stored = c["stored"] == true;
        let rule = Rule {
            family: Family {
                pool: Pool::Gemini,
                window: Window::FiveHours,
            },
            state: RuleState::Counting,
            ordinal: 1,
            base: Some(0),
            adopted_at: Some(NOW - 100.0),
            created_at: NOW - 100.0,
            credit: false,
        };
        let reset = reset_due(
            armed(c["rule_on"] == true, stored),
            rule,
            Some(Counted {
                open_reset_at: Some(NOW + 40.0),
                ..Counted::default()
            }),
            None,
            NOW,
        );
        let got = earliest(
            NOW,
            [
                Due::At(NOW + 600.0),
                reset.at.map_or(Due::None, Due::At),
                pause_due(
                    armed(c["meter_on"] == true, stored),
                    Some(NOW + 120.0),
                    Some(NOW + 120.0),
                ),
                anchor_due(armed(c["anchor_on"] == true, stored), Due::At(NOW + 140.0)),
                wrap_due(
                    armed(c["wrap_on"] == true, stored),
                    c["after"].as_bool(),
                    Some(true),
                    Some(false),
                    Some(NOW + 100.0),
                ),
            ],
        );
        assert_eq!(got.at, c["expected"].as_f64(), "{c}");
    }
    for c in all["timers"].as_array().unwrap() {
        n += 1;
        let mut permission = Permission {
            asked_at: c["asked"].as_f64(),
            allowed: c["cached"].as_bool(),
        };
        let mut current = c["current"].as_f64();
        let due = Earliest {
            at: c["due"].as_f64(),
            unknown: false,
        };
        let mut counts = Vec::new();
        let mut choice = timer(due, NOW, c["lead"].as_i64(), current, permission);
        let mut asks = 0;
        if choice == Timer::AskPermission {
            asks = 1;
            let (read, denied) = permission_read(permission, NOW, c["allowed"].as_bool());
            permission = read;
            if denied {
                counts.push("not_allowed");
            }
            choice = timer(due, NOW, c["lead"].as_i64(), current, permission);
        }
        match choice {
            Timer::None | Timer::Keep => {}
            Timer::Cancel => {
                if current.take().is_some() {
                    counts.push("cancelled");
                }
            }
            Timer::Set { at, first } => match timer_set(first, c["success"].as_bool()) {
                SetResult::Watch { count_set } => {
                    current = Some(at);
                    if count_set {
                        counts.push("set");
                    }
                }
                SetResult::Cancel => {
                    if current.take().is_some() {
                        counts.push("cancelled");
                    }
                }
            },
            Timer::AskPermission => panic!("{c}"),
        }
        assert_eq!(current, c["expected"].as_f64(), "{c}");
        assert_eq!(asks, c["asks"].as_u64().unwrap(), "{c}");
        assert_eq!(
            counts,
            c["counts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>(),
            "{c}"
        );
    }
    for c in all["watches"].as_array().unwrap() {
        n += 1;
        let stale = stale_after(c["poll"].as_i64());
        assert_eq!(stale, c["stale"].as_u64().unwrap());
        let got = watch(
            Some(NOW + 500.0),
            armed(c["armed"] == true, c["stored"] == true),
            c["paused"].as_bool(),
            Some(NOW - c["elapsed"].as_f64().unwrap()),
            stale,
            NOW,
        );
        assert_eq!(
            got == Watch::Continue,
            c["expected"].as_bool().unwrap(),
            "{c}"
        );
        assert_eq!(got == Watch::Cancel, c["cancelled"].as_bool().unwrap());
    }
    println!("wake: {n} cases, {stricter} stricter projections");
}

#[test]
fn evening_unknown_conversation_cannot_hide_anothers_reset() {
    assert_eq!(
        earliest(
            NOW,
            [Due::Unknown, Due::At(NOW + 600.0), Due::At(NOW + 300.0)]
        ),
        Earliest {
            at: Some(NOW + 300.0),
            unknown: true
        }
    );
    assert_eq!(
        timer(
            Earliest {
                at: None,
                unknown: true
            },
            NOW,
            None,
            Some(NOW + 500.0),
            Permission::default()
        ),
        Timer::Cancel
    );
    assert_eq!(
        pause_due(on(), Some(NOW + 700.0), Some(NOW + 600.0)),
        Due::None
    );
    assert_eq!(
        wrap_due(on(), Some(true), Some(true), Some(true), Some(NOW + 600.0)),
        Due::None
    );
    assert_eq!(
        wrap_due(on(), Some(true), Some(true), None, Some(NOW + 600.0)),
        Due::Unknown
    );
}

#[test]
fn evening_timer_permissions_are_rechecked_and_stale_watch_cancels() {
    let due = Earliest {
        at: Some(NOW + 600.0),
        unknown: false,
    };
    let cached = Permission {
        asked_at: Some(NOW - 59.0),
        allowed: Some(true),
    };
    assert_eq!(
        timer(due, NOW, Some(2), None, cached),
        Timer::Set {
            at: NOW + 480.0,
            first: true
        }
    );
    assert_eq!(
        timer(due, NOW + 1.0, Some(2), Some(NOW + 480.0), cached),
        Timer::AskPermission
    );
    let (unknown, count) = permission_read(cached, NOW, None);
    assert!(count);
    assert_eq!(
        timer(due, NOW, Some(2), Some(NOW + 480.0), unknown),
        Timer::Cancel
    );
    assert!(!permission_read(unknown, NOW + 60.0, None).1);
    assert_eq!(
        watch(
            Some(NOW + 480.0),
            on(),
            Some(false),
            Some(NOW - STALE as f64),
            STALE,
            NOW
        ),
        Watch::Cancel
    );
}
