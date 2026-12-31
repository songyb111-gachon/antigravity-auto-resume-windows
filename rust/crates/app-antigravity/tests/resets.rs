mod fixtures;
use app_antigravity::{
    errors::Pool,
    quota::{LiveWindow, Window},
    resets::*,
};
use serde_json::{Value, json};

const NOW: f64 = 1_000_000.0;
fn pool(v: &Value) -> Pool {
    match v.as_str() {
        Some("gemini") => Pool::Gemini,
        Some("claude_gpt") => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}
fn family(v: &Value) -> Family {
    Family {
        pool: pool(&v["bucket"]),
        window: if v["minutes"].as_u64() == Some(10080) {
            Window::Weekly
        } else {
            Window::FiveHours
        },
    }
}
fn counted(v: &Value) -> Option<Counted> {
    v.as_object()?;
    Some(Counted {
        open_reset_at: v["open_reset_at"].as_f64(),
        open_full: v["open_full"].as_bool().unwrap(),
        last_closed_at: v["last_closed_at"].as_f64(),
        resets: v["resets"].as_u64().unwrap(),
        hits: v["hits"].as_u64().unwrap(),
        seen_at: v["seen_at"].as_f64(),
        misses: v["misses"].as_u64().unwrap(),
    })
}
fn rule(v: &Value) -> Rule {
    Rule {
        family: family(v),
        state: match v["state"].as_str().unwrap() {
            "counting" => RuleState::Counting,
            "ready" => RuleState::Ready,
            "held" => RuleState::Held,
            _ => panic!("{v}"),
        },
        ordinal: v["ordinal"].as_u64().unwrap(),
        base: v["base"].as_u64(),
        adopted_at: v["adopted_at"].as_f64(),
        created_at: v["created_at"].as_f64().unwrap(),
        credit: v["capability"] == "reset_credit",
    }
}
fn msg(v: &Value) -> Message<'_> {
    Message {
        rule: rule(v),
        record: match v["record_state"].as_str() {
            Some("waiting") => Some(RecordState::Waiting),
            Some("in_flight") => Some(RecordState::InFlight),
            _ => None,
        },
        words: v["words"].as_str(),
        due_at: v["due_at"].as_f64(),
        waiting_since: v["waiting_since"].as_f64(),
        launching_at: v["launching_at"].as_f64(),
        sent_at: v["sent_at"].as_f64(),
    }
}
fn event(v: &Value) -> Event {
    match v.as_str().unwrap() {
        "gap" => Event::Gap,
        "gone" => Event::Gone,
        "reset" => Event::Reset,
        "opened" => Event::Opened,
        "hit" => Event::Hit,
        "missing" => Event::Missing,
        _ => panic!("{v}"),
    }
}

#[test]
fn python_reset_decisions() {
    let all = fixtures::read(include_str!("golden/resets.json"));
    let mut n = 0;
    let mut stricter = 0;
    for c in all["advance"].as_array().unwrap() {
        n += 1;
        let f = family(&c["row"]);
        let r = counted(&c["row"]).unwrap();
        let w = &c["window"];
        let live = w.as_object().map(|_| LiveWindow {
            pool: pool(&w["bucket"]),
            window: f.window,
            used_percent: w["used_percent"].as_f64().unwrap(),
            window_minutes: w["window_minutes"].as_u64().unwrap() as u32,
            reset_at: w["reset_at"].as_u64(),
        });
        let got = advance(
            f,
            r,
            live.as_ref().map_or(Seen::Missing, Seen::Window),
            c["now"].as_f64().unwrap(),
            c["early"].as_bool().unwrap(),
        );
        if c["strict"] == true {
            assert_eq!(got, None, "{c}");
            stricter += 1;
            continue;
        }
        let (after, events) = got.unwrap();
        assert_eq!(after, counted(&c["after"]).unwrap(), "{c}");
        assert_eq!(
            events,
            c["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(event)
                .collect::<Vec<_>>(),
            "{c}"
        );
    }
    for c in all["rules"].as_array().unwrap() {
        n += 1;
        let r = rule(&c["rule"]);
        let row = counted(&c["row"]);
        let got = due(r, row);
        if got.is_none() {
            assert_eq!(c["due"], false);
            stricter += 1;
        } else {
            assert_eq!(json!(got), c["due"], "{c}");
        }
        assert_eq!(next_due(r, row), c["next"].as_f64(), "{c}");
        let changes = &c["changes"];
        let out = settle(
            r,
            row,
            &c["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(event)
                .collect::<Vec<_>>(),
            true,
        );
        if changes.as_array().unwrap().is_empty() {
            assert_eq!(out, Settle::Keep, "{c}");
        } else {
            let edit = &changes[0][1];
            let expected = match edit["reason"].as_str() {
                Some("count_gap") => Settle::Gap {
                    ordinal: edit["ordinal"].as_u64().unwrap(),
                },
                Some("window_gone") => Settle::Gone {
                    ordinal: edit["ordinal"].as_u64().unwrap(),
                },
                _ => Settle::Adopt {
                    base: edit["base"].as_u64().unwrap(),
                },
            };
            assert_eq!(out, expected, "{c}");
        }
    }
    for c in all["messages"].as_array().unwrap() {
        n += 1;
        let message_ = msg(&c["rule"]);
        let got = message(
            message_,
            Some(Counted {
                resets: 3,
                ..Counted::default()
            }),
            NOW,
            c["on"].as_bool(),
            c["long"].as_bool(),
        );
        let word = match got {
            MessageDecision::Wait => "wait",
            MessageDecision::Unknown => {
                stricter += 1;
                // Only what is not known may be held back: a due message with every fact in hand goes.
                assert!(c["on"].is_null() || c["rule"]["base"].is_null(), "{c}");
                assert!(
                    matches!(c["expected"].as_str(), Some("wait" | "waiting")),
                    "{c}"
                );
                continue;
            }
            MessageDecision::HandWaiting { .. } => "waiting",
            MessageDecision::Watch { sent_at } => {
                assert_eq!(sent_at, message_.launching_at.or(message_.sent_at));
                "in_flight"
            }
            MessageDecision::ConversationOff => "conversation_off",
            MessageDecision::Expired => "expired",
            MessageDecision::LongOff => "turned_off",
        };
        assert_eq!(word, c["expected"].as_str().unwrap(), "{c}");
    }
    for c in all["gates"].as_array().unwrap() {
        n += 1;
        let record = Recovery {
            usage_limit: Some(true),
            reset: c["reset"].as_f64(),
            blocked_pool: Pool::Gemini,
            sending_pool: c["sending"].as_str().map(|_| pool(&c["sending"])),
            completed_at: Some(NOW - 300.0),
            confirmed_early: c["early"].as_bool().unwrap(),
            send_now: c["ordered"].as_bool(),
        };
        let since = goes_since(record, None, NOW);
        let time = match since {
            Since::Time(at) => at,
            Since::Lifted(l) => l.at,
            Since::Unrelated => 0.0,
            Since::Unknown => panic!("{c}"),
        };
        assert_eq!(time, c["since"].as_f64().unwrap());
        assert_eq!(
            recovery_gate(
                record,
                since,
                Some(&[(msg(&c["rule"]), counted(&c["row"]))]),
                NOW
            ) == RecoveryGate::Hold,
            c["hold"].as_bool().unwrap(),
            "{c}"
        );
    }
    for c in all["keep"].as_array().unwrap() {
        n += 1;
        assert_eq!(
            move_due(
                msg(&c["rule"]),
                NOW,
                c["reset"].as_f64(),
                c["reason"] == "usage_unavailable"
            )
            .is_some(),
            c["moved"].as_bool().unwrap(),
            "{c}"
        );
    }
    println!("resets: {n} cases, {stricter} stricter projections");
}

#[test]
fn evening_offline_window_counts_once_and_the_persons_message_goes_first() {
    let f = Family {
        pool: Pool::Gemini,
        window: Window::FiveHours,
    };
    let row = Counted {
        open_reset_at: Some(NOW - 60.0),
        ..Counted::default()
    };
    let (row, reset) = by_time(row, NOW).unwrap();
    assert!(reset);
    assert_eq!(by_time(row, NOW + 100.0), Some((row, false)));
    let rule = Rule {
        family: f,
        state: RuleState::Counting,
        ordinal: 1,
        base: Some(0),
        adopted_at: Some(NOW - 1000.0),
        created_at: NOW - 1000.0,
        credit: false,
    };
    let mut m = Message {
        rule,
        record: Some(RecordState::Waiting),
        words: Some("example"),
        due_at: None,
        waiting_since: None,
        launching_at: None,
        sent_at: None,
    };
    assert_eq!(
        message(m, Some(row), NOW, Some(true), Some(false)),
        MessageDecision::HandWaiting { became_due: true }
    );
    m.rule.state = RuleState::Ready;
    m.due_at = Some(NOW);
    let record = Recovery {
        usage_limit: Some(true),
        reset: Some(NOW - 60.0),
        blocked_pool: f.pool,
        sending_pool: None,
        completed_at: Some(NOW - 1000.0),
        confirmed_early: false,
        send_now: Some(false),
    };
    assert_eq!(
        recovery_gate(
            record,
            goes_since(record, None, NOW),
            Some(&[(m, Some(row))]),
            NOW + 1799.0
        ),
        RecoveryGate::Hold
    );
    assert_eq!(
        recovery_gate(
            record,
            goes_since(record, None, NOW),
            Some(&[(m, Some(row))]),
            NOW + 1800.0
        ),
        RecoveryGate::Defer
    );
    let ordinary = Recovery {
        usage_limit: Some(false),
        reset: None,
        blocked_pool: Pool::Unknown,
        ..record
    };
    assert_eq!(goes_since(ordinary, None, NOW), Since::Unrelated);
    assert_eq!(
        recovery_gate(
            ordinary,
            Since::Unrelated,
            Some(&[(m, Some(row))]),
            NOW + 1800.0
        ),
        RecoveryGate::Defer
    );
    assert!(can_carry(m));
    m.launching_at = Some(NOW);
    assert!(!can_carry(m));
    assert_eq!(cancel(Some(m)), Cancel::BeingSent);
}

#[test]
fn evening_more_than_eight_messages_rotate_and_disabled_windows_are_not_missing() {
    let waiting: Vec<_> = (0..10).collect();
    assert_eq!(
        order(&[99], &waiting, 1).0,
        vec![99, 8, 9, 0, 1, 2, 3, 4, 5, 6, 7]
    );
    let f = Family {
        pool: Pool::Gemini,
        window: Window::FiveHours,
    };
    let row = Counted {
        misses: 2,
        ..Counted::default()
    };
    let (row, events) = advance(f, row, Seen::Resting, NOW, true).unwrap();
    assert_eq!(row.misses, 0);
    assert!(events.is_empty());
    assert_eq!(reading_needed(NOW, Some(900.0), true, None), None);
    assert_eq!(reading_needed(NOW, Some(901.0), true, None), Some(900.0));
    assert_eq!(reading_needed(NOW, Some(300.0), false, None), None);
    assert_eq!(reading_needed(NOW, Some(301.0), false, None), Some(900.0));
    assert_eq!(
        add_message(
            Some(1),
            Some("example"),
            Some(false),
            2000,
            Some(50),
            Some(false)
        ),
        AddMessage::Full
    );
    assert_eq!(
        add_message(
            Some(1),
            Some("example"),
            Some(false),
            2000,
            Some(49),
            Some(true)
        ),
        AddMessage::AlreadyScheduled
    );
}

#[test]
fn early_lift_closes_only_the_named_window_and_fresh_reading_is_needed() {
    let f = Family {
        pool: Pool::Gemini,
        window: Window::FiveHours,
    };
    let row = Counted {
        open_reset_at: Some(NOW + 1500.0),
        ..Counted::default()
    };
    let lift = Lift {
        pool: Pool::Gemini,
        reset: NOW + 1500.0,
        at: NOW,
    };
    assert_eq!(
        early_close(
            row,
            Family {
                pool: Pool::ClaudeGpt,
                ..f
            },
            lift
        ),
        Some(row)
    );
    let closed = early_close(row, f, lift).unwrap();
    assert_eq!(closed.resets, 1);
    assert_eq!(early_close(closed, f, lift), Some(closed));
    assert_eq!(wanted(NOW + 60.0, &[], &[closed]), Some(NOW + 60.0));
    assert_eq!(
        reading_needed(NOW + 60.0, Some(1.0), true, Some(NOW + 60.0)),
        Some(0.0)
    );
}
