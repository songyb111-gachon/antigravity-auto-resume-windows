mod fixtures;
use app_antigravity::{messages::*, resets::RecordState};
use serde_json::{Value, json};
const NOW: f64 = 3_000_000.0;

fn trigger(v: &Value) -> Trigger {
    match v["trigger"].as_str() {
        Some("after_turn") => Trigger::AfterTurn,
        Some("at_time") => Trigger::AtTime,
        Some("recurring") => match v["every"].as_str() {
            Some("day") => Trigger::Recurring(Period::Day),
            Some("week") => Trigger::Recurring(Period::Week),
            _ => Trigger::Unknown,
        },
        _ => Trigger::Unknown,
    }
}
fn record(v: &Value) -> Option<RecordState> {
    match v.as_str() {
        Some("waiting") => Some(RecordState::Waiting),
        Some("in_flight") => Some(RecordState::InFlight),
        _ => None,
    }
}
fn prompt<'a>(v: &'a Value, valid: Option<bool>) -> Prompt<'a> {
    Prompt {
        id: v["prompt_id"].as_u64().unwrap(),
        position: v["position"].as_u64().unwrap(),
        state: match v["state"].as_str().unwrap() {
            "waiting" => PromptState::Waiting,
            "ready" => PromptState::Ready,
            "held" => PromptState::Held,
            "done" => PromptState::Done,
            "cancelled" => PromptState::Cancelled,
            _ => panic!("{v}"),
        },
        reason: v["reason"].as_str().map(|r| match r {
            "delivered" => Reason::Delivered,
            "turn_running" => Reason::TurnRunning,
            "unknown" => Reason::Unknown,
            _ => Reason::Other,
        }),
        record: record(&v["record_state"]),
        has_record: v["record_id"].is_string(),
        words: v["words"].as_str(),
        valid_words: valid,
        trigger: trigger(v),
        depends: v["depends"].as_bool(),
        created_at: v["created_at"].as_f64(),
        due_at: v["due_at"].as_f64(),
        waiting_since: v["waiting_since"].as_f64(),
        finished_at: v["finished_at"].as_f64(),
        launching_at: v["launching_at"].as_f64(),
        sent_at: v["sent_at"].as_f64(),
        used: v["sent_count"].as_u64().unwrap(),
        occurrences: v["occurrences"].as_u64().unwrap(),
        until: v["until"].as_f64(),
    }
}

#[test]
fn python_queue_chat_and_occasion_decisions() {
    let all = fixtures::read(include_str!("golden/messages.json"));
    let mut count = 0;
    let mut strict = 0;
    for c in all["queues"].as_array().unwrap() {
        count += 1;
        let valid = c["valid"].as_array().unwrap();
        let rows: Vec<_> = c["rows"]
            .as_array()
            .unwrap()
            .iter()
            .zip(valid)
            .map(|(v, valid)| prompt(v, valid.as_bool()))
            .collect();
        let initial: Vec<_> = c["initial"]
            .as_array()
            .unwrap()
            .iter()
            .zip(valid)
            .map(|(v, valid)| prompt(v, valid.as_bool()))
            .collect();
        let held = holds(c["recovery"].as_bool(), c["runs"].as_bool());
        let expected_keep = c["kept"].as_array().unwrap().first().map(|edit| {
            (
                edit[0].as_u64().unwrap(),
                edit[1]["due_at"].as_f64().unwrap(),
            )
        });
        assert_eq!(keep(&initial, NOW, held), expected_keep, "{c}");
        let chosen = first(&rows, NOW, c["on"].as_bool(), c["long"].as_bool(), held);
        let got = chosen.map_or(Action::None, |(_, action)| action);
        if got == Action::Unknown && c["on"].is_null() {
            strict += 1;
            continue;
        }
        let changes = c["changes"].as_array().unwrap();
        let last = changes.last().map(|edit| &edit[1]);
        let occurs = c["occurs"].as_array().unwrap();
        // The message that Python wrote on, or handed over, is the one that was chosen here.
        let written = occurs.first().or(changes.last()).map(|edit| &edit[0]);
        // Handed over without a write: the row that was ready with a record of its own.
        let ready = |row: &&Value| c["sent"] == true && row["record_id"].is_string();
        let handed = || c["rows"].as_array()?.iter().find(ready);
        if let Some(id) = written.or_else(|| Some(&handed()?["prompt_id"])) {
            assert_eq!(chosen.map(|(id, _)| id), id.as_u64(), "{c}");
        }
        if let Some(occur) = occurs.first() {
            let row = rows
                .iter()
                .find(|r| r.id == occur[0].as_u64().unwrap())
                .unwrap();
            assert_eq!(
                got,
                Action::MakeOccurrence {
                    at: occur[1].as_f64().unwrap(),
                    used: last
                        .and_then(|edit| edit["sent_count"].as_u64())
                        .unwrap_or(row.used),
                    missed: c["counts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v == "missed")
                },
                "{c}"
            );
        } else if c["sent"] == true {
            assert_eq!(got, Action::SendReady, "{c}");
        } else if !c["ends"].as_array().unwrap().is_empty() {
            assert_eq!(got, Action::EndConversation, "{c}");
        } else if let Some(edit) = last {
            let expected = match edit["reason"].as_str().unwrap() {
                "too_long" => Action::CancelWords,
                "dependency_failed" => Action::DependencyFailed,
                "turn_running" => Action::TurnRunningStamp,
                "missed" => Action::Missed {
                    used: edit["sent_count"].as_u64().unwrap(),
                },
                "expired" => Action::Expire {
                    next: if edit["state"] == "done" {
                        Following::Done {
                            used: edit["sent_count"].as_u64().unwrap(),
                        }
                    } else {
                        Following::Next {
                            used: edit["sent_count"].as_u64().unwrap(),
                            at: edit["due_at"].as_f64().unwrap(),
                        }
                    },
                    drop_record: !c["drops"].as_array().unwrap().is_empty(),
                },
                _ => panic!("{c}"),
            };
            assert_eq!(got, expected, "{c}");
        } else {
            assert!(
                matches!(
                    got,
                    Action::None | Action::Watch | Action::Hold(_) | Action::DependencyWait
                ),
                "{c} => {got:?}"
            );
        }
    }
    for c in all["orders"].as_array().unwrap() {
        count += 1;
        let q = &c["queue"];
        let chat = &c["chat"];
        let row = prompt(q, Some(true));
        assert_eq!(written(&row), c["written"].as_f64());
        let items = [
            Candidate {
                id: q["record_id"].as_str().unwrap(),
                thread: q["thread_id"].as_str().unwrap(),
                source: Source::Queue,
                waiting: true,
                written: written(&row),
                pace: paced(q["gate"].as_str(), q["gate_reason"].as_str()),
            },
            Candidate {
                id: chat["record_id"].as_str().unwrap(),
                thread: chat["thread_id"].as_str().unwrap(),
                source: Source::Chat,
                waiting: true,
                written: chat["created_at"].as_f64(),
                pace: Pace::Clear,
            },
        ];
        assert_eq!(
            in_written_order(&items)
                .iter()
                .map(|v| v.id)
                .collect::<Vec<_>>(),
            c["expected"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>(),
            "{c}"
        );
    }
    for c in all["chats"].as_array().unwrap() {
        count += 1;
        let row = &c["row"];
        let msg = ChatMessage {
            id: row["record_id"].as_str().unwrap(),
            state: if row["state"] == "waiting" {
                ChatState::Waiting
            } else {
                ChatState::InFlight
            },
            record: record(&row["record_state"]),
            words: row["words"].as_str(),
            sent_at: row["sent_at"].as_f64(),
        };
        let got = chat_message(
            &msg,
            c["on"].as_bool(),
            holds(c["recovery"].as_bool(), c["runs"].as_bool()),
        );
        if c["on"].is_null() {
            assert_eq!(got, ChatDecision::Wait(Holds::Unknown));
            strict += 1;
            continue;
        }
        assert_eq!(
            got == ChatDecision::Send,
            c["sent"].as_bool().unwrap(),
            "{c}"
        );
        assert_eq!(
            got == ChatDecision::ConversationOff,
            c["off"].as_bool().unwrap(),
            "{c}"
        );
    }
    for c in all["occasions"].as_array().unwrap() {
        count += 1;
        let got = occasion(
            Some("example"),
            2000,
            trigger(c),
            c["at"].as_f64(),
            c["n"].as_u64().unwrap(),
            c["until"].as_f64(),
            c["while_running"] == "queue",
            NOW,
        );
        assert_eq!(
            got,
            c["expected"]
                .as_f64()
                .map_or(Occasion::Invalid, Occasion::Due),
            "{c}"
        );
    }
    for c in all["slots"].as_array().unwrap() {
        count += 1;
        let row = prompt(&c["row"], Some(true));
        let next = following(series(&row), false);
        let expected =
            c["expected"]
                .as_f64()
                .map_or(Following::Done { used: row.used + 1 }, |at| {
                    Following::Next {
                        at,
                        used: row.used + 1,
                    }
                });
        assert_eq!(next, expected, "{c}");
    }
    println!("messages: {count} cases, {strict} stricter projections");
}

#[test]
fn evening_weekly_message_catches_up_without_sending_twice() {
    let series = Series {
        trigger: Trigger::Recurring(Period::Day),
        due: Some(NOW - 2.0 * DAY),
        used: 0,
        occurrences: 3,
        until: None,
    };
    assert_eq!(
        catch_up(series, NOW),
        Occurrence::Due {
            at: NOW,
            used: 2,
            missed: true
        }
    );
    assert_eq!(
        following(
            Series {
                due: Some(NOW),
                used: 2,
                ..series
            },
            false
        ),
        Following::Done { used: 3 }
    );
    assert_eq!(following(series, true), Following::Done { used: 1 });
}

#[test]
fn a_count_lowered_to_what_was_sent_ends_the_row_and_frees_the_queue() {
    for trigger in [Trigger::Recurring(Period::Day), Trigger::AtTime] {
        for due in [NOW - 2.0 * DAY, NOW, NOW + 60.0] {
            let series = Series {
                trigger,
                due: Some(due),
                used: 2,
                occurrences: 2,
                until: None,
            };
            assert_eq!(catch_up(series, NOW), Occurrence::Done { used: 2 });
        }
    }
    let none = Series {
        trigger: Trigger::Unknown,
        due: Some(NOW),
        used: 2,
        occurrences: 2,
        until: None,
    };
    assert_eq!(catch_up(none, NOW), Occurrence::Unknown);
    let row = json!({"prompt_id":1,"position":0,"thread_id":"example","state":"waiting","trigger":"recurring","every":"day",
 "depends":false,"words":"example","created_at":NOW-100.0,"due_at":NOW-1.0,"sent_count":2,"occurrences":2});
    let mut over = prompt(&row, Some(true));
    let held = holds(Some(false), Some(false));
    let got = first(&[over], NOW, Some(true), Some(true), held);
    assert_eq!(got, Some((1, Action::Missed { used: 2 })));
    over.occurrences = 3;
    let got = first(&[over], NOW, Some(true), Some(true), held);
    assert!(
        matches!(got, Some((1, Action::MakeOccurrence { used: 2, .. }))),
        "{got:?}"
    );
}

#[test]
fn evening_recovery_then_wrapup_then_the_oldest_writable_message() {
    assert_eq!(
        send_priority(Source::Queue, Some(true), Some(false)),
        Order::Later
    );
    assert_eq!(
        send_priority(Source::Chat, Some(false), Some(true)),
        Order::Later
    );
    assert_eq!(
        send_priority(Source::Chat, None, Some(false)),
        Order::Unknown
    );
    let q = Candidate {
        id: "example-q",
        thread: "example",
        source: Source::Queue,
        waiting: true,
        written: Some(NOW - 60.0),
        pace: Pace::Clear,
    };
    let chat = Candidate {
        id: "example-chat",
        source: Source::Chat,
        written: Some(NOW - 20.0),
        ..q
    };
    assert_eq!(written_order(chat, q), (Order::Later, Order::First));
    assert_eq!(
        written_order(
            chat,
            Candidate {
                pace: Pace::Held,
                ..q
            }
        ),
        (Order::First, Order::Later)
    );
    assert_eq!(
        written_order(chat, Candidate { written: None, ..q }),
        (Order::Unknown, Order::Unknown)
    );
    assert_eq!(
        queue_room(Some(49), Some(20), Some(false), None),
        QueueRoom::Full
    );
}

#[test]
fn evening_go_on_uses_the_latest_slot_and_watching_writes_nothing() {
    let all = fixtures::read(include_str!("golden/messages.json"));
    let sample = &all["queues"].as_array().unwrap()[0]["rows"][0];
    let mut row = prompt(sample, Some(true));
    row.trigger = Trigger::Recurring(Period::Day);
    row.state = PromptState::Held;
    row.occurrences = 3;
    row.due_at = Some(NOW - 2.0 * DAY);
    assert_eq!(
        go_on(&row, Some(false), NOW),
        GoOn::Ready { at: NOW, used: 2 }
    );
    assert_eq!(go_on(&row, Some(true), NOW), GoOn::Wait);
    assert_eq!(
        watched_due(&[row], NOW, Some(true), Some(true), Holds::Clear),
        None
    );
    row.state = PromptState::Waiting;
    assert_eq!(
        watched_due(&[row], NOW, Some(true), Some(true), Holds::Clear),
        Some((row.id, NOW - 2.0 * DAY))
    );
}
