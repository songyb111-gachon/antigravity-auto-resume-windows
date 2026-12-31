mod fixtures;
use app_antigravity::{power::*, turns::Interruption};
use serde_json::{Value, json};
use std::collections::BTreeSet;
const NOW: f64 = 1_000_000.0;
const THREAD: &str = "00000000-0000-4000-8000-000000000101";
const OTHER: &str = "00000000-0000-4000-8000-000000000102";
const FIRST: &str = "00000000-0000-4000-8000-000000000001";
fn end(value: &Value) -> End {
    match value.as_str() {
        Some("inProgress" | "running") => End::Running,
        Some("completed") => End::Completed,
        Some("failed") => End::Failed,
        Some("interrupted") => End::Interrupted,
        _ => End::Unknown,
    }
}
struct Evidence<'a> {
    rows: &'a [Value],
    latest: Option<&'a str>,
}
impl Evidence<'_> {
    fn row(&self, turn: &str) -> Option<&Value> {
        self.rows.iter().find(|r| r["id"] == turn)
    }
}
impl TaskTurns for Evidence<'_> {
    fn ordinal(&self, turn: &str) -> Option<u64> {
        self.row(turn)?["ordinal"].as_u64()
    }
    fn status(&self, turn: &str) -> End {
        self.row(turn).map_or(End::Unknown, |r| end(&r["status"]))
    }
    fn error_turns(&self, turn: &str) -> Option<BTreeSet<String>> {
        self.row(turn)?["aliases"]
            .as_array()?
            .iter()
            .map(|v| v.as_str().map(str::to_owned))
            .collect()
    }
    fn latest(&self) -> Option<(String, u64)> {
        let id = self.latest?;
        Some((id.to_owned(), self.ordinal(id)?))
    }
    fn pending_failure(&self, turn: &str) -> Option<bool> {
        self.row(turn)?["pending"].as_bool()
    }
}

#[test]
fn python_task_power_decisions() {
    let all = fixtures::read(include_str!("golden/power.json"));
    let mut count = 0;
    let mut stricter = 0;
    for c in all["ends"].as_array().unwrap() {
        count += 1;
        let records: Vec<_> = c["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Interruption {
                thread: r["thread_id"].as_str().unwrap(),
                turn: r["turn_id"].as_str().unwrap(),
                parent: r["parent_interruption_id"].as_str(),
                detected_at: r["detected_at"].as_f64().unwrap(),
                id: r["interruption_id"].as_str().unwrap(),
                state: r["state"].as_str().unwrap(),
                recovery: r["recovery_turn_id"].as_str(),
            })
            .collect();
        let turns = Evidence {
            rows: c["turns"].as_array().unwrap(),
            latest: c["latest"].as_str(),
        };
        let got = end_of(
            c["task"]["thread_id"].as_str().unwrap(),
            c["task"]["turn_id"].as_str().unwrap(),
            &records,
            &turns,
        );
        if c["strict"] == true {
            stricter += 1;
            assert_eq!(got, End::Unknown, "{c}");
        } else {
            assert_eq!(got, end(&c["expected"]), "{c}");
        }
    }
    for c in all["docs"].as_array().unwrap() {
        count += 1;
        let raw = serde_json::to_vec(&c["doc"]).unwrap();
        assert_eq!(
            document(&raw).is_some(),
            c["valid"].as_bool().unwrap(),
            "{c}"
        );
    }
    for c in all["judges"].as_array().unwrap() {
        count += 1;
        let ends: Vec<_> = c["ends"].as_array().unwrap().iter().map(end).collect();
        assert_eq!(
            judge(&ends, c["failed"] == true, c["interrupted"] == true),
            c["expected"].as_str().unwrap(),
            "{c}"
        );
    }
    let rows = [json!({"id":FIRST,"status":"completed","aliases":[],"pending":false,"ordinal":1})];
    let turns = Evidence {
        rows: &rows,
        latest: Some(FIRST),
    };
    let views = [TaskView {
        thread: THREAD,
        turns: Some(&turns),
    }];
    for c in all["powers"].as_array().unwrap() {
        count += 1;
        let doc = decode(&c["doc"]).unwrap();
        let work = match c["kind"].as_str().unwrap() {
            "reset" => Work::Reset {
                ready: c["value"].as_bool(),
            },
            "wrap" => Work::WrapUp {
                has_record: c["value"].as_bool(),
            },
            "chat" => Work::Chat,
            "queue" => Work::Queue {
                held: c["value"].as_bool(),
                due_at: c["due"].as_f64(),
            },
            _ => panic!("{c}"),
        };
        let pending = [Pending {
            thread: c["thread"].as_str().unwrap(),
            armed: c["armed"].as_bool(),
            work,
        }];
        assert_eq!(
            stand(&doc, Some(&[]), &views, Some(&pending), NOW),
            c["stand"]
                .as_array()
                .unwrap()
                .iter()
                .map(end)
                .collect::<Vec<_>>(),
            "{c}"
        );
        let got = power(
            c["nonce"].as_str(),
            Some(&doc),
            Some(&[]),
            &views,
            Some(&pending),
            NOW,
        );
        assert_eq!(got.tasks, c["expected"]["tasks"].as_str().unwrap(), "{c}");
        assert_eq!(
            got.threads,
            c["expected"]["threads"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>()
        );
    }
    println!("power: {count} cases, {stricter} stricter projections");
}

#[test]
fn evening_unknown_task_or_other_messages_keep_power_waiting() {
    let doc = Document {
        nonce: "a".repeat(16),
        armed_at: NOW,
        failed: true,
        interrupted: true,
        tasks: vec![
            Task {
                thread_id: THREAD.into(),
                turn_id: FIRST.into(),
            },
            Task {
                thread_id: OTHER.into(),
                turn_id: FIRST.into(),
            },
        ],
    };
    let rows = [json!({"id":FIRST,"status":"completed","aliases":[],"pending":false,"ordinal":1})];
    let turns = Evidence {
        rows: &rows,
        latest: Some(FIRST),
    };
    let views = [
        TaskView {
            thread: THREAD,
            turns: Some(&turns),
        },
        TaskView {
            thread: OTHER,
            turns: None,
        },
    ];
    assert_eq!(
        stand(&doc, Some(&[]), &views, Some(&[]), NOW),
        vec![End::Completed, End::Unknown]
    );
    assert_eq!(
        power(
            Some(&doc.nonce),
            Some(&doc),
            Some(&[]),
            &views,
            Some(&[]),
            NOW
        )
        .tasks,
        "unknown"
    );
    let views = [
        TaskView {
            thread: THREAD,
            turns: Some(&turns),
        },
        TaskView {
            thread: OTHER,
            turns: Some(&turns),
        },
    ];
    assert_eq!(
        power(
            Some(&doc.nonce),
            Some(&doc),
            Some(&[]),
            &views,
            Some(&[]),
            NOW
        )
        .tasks,
        "met"
    );
    let pending = [Pending {
        thread: "00000000-0000-4000-8000-000000000103",
        armed: Some(true),
        work: Work::Chat,
    }];
    assert_eq!(
        power(
            Some(&doc.nonce),
            Some(&doc),
            Some(&[]),
            &views,
            Some(&pending),
            NOW
        )
        .tasks,
        "running"
    );
    assert_eq!(
        power(Some(&doc.nonce), Some(&doc), Some(&[]), &views, None, NOW).tasks,
        "unknown"
    );
    assert_eq!(
        queued(
            Some(&[Pending {
                thread: OTHER,
                armed: None,
                work: Work::Queue {
                    held: None,
                    due_at: Some(NOW + 1.0)
                }
            }]),
            None,
            NOW
        ),
        Some(false)
    );
    assert_eq!(
        power(
            Some("bbbbbbbbbbbbbbbb"),
            Some(&doc),
            Some(&[]),
            &views,
            Some(&[]),
            NOW
        )
        .threads,
        Vec::<&str>::new()
    );
}

#[test]
fn evening_a_recovery_cannot_bind_the_task_to_an_older_turn() {
    let newer_turn = "00000000-0000-4000-8000-000000000002";
    let rows = [
        json!({"id":FIRST,"status":"completed","aliases":[],"pending":false,"ordinal":1}),
        json!({"id":newer_turn,"status":null,"aliases":[],"pending":false,"ordinal":2}),
    ];
    let turns = Evidence {
        rows: &rows,
        latest: Some(newer_turn),
    };
    let record = Interruption {
        thread: THREAD,
        turn: newer_turn,
        parent: None,
        detected_at: NOW,
        id: "example",
        state: "recovered",
        recovery: Some(FIRST),
    };
    assert_eq!(end_of(THREAD, newer_turn, &[record], &turns), End::Unknown);
    assert_eq!(newer(newer_turn, 2, Some(&(FIRST.to_owned(), 1))), None);
    // Whole but for one key said twice: the first must not win, and neither must the last.
    let task = format!(r#""tasks":[{{"thread_id":"{THREAD}","turn_id":"{FIRST}"}}]"#);
    let rest = format!(
        r#""format":"{FORMAT}","armed_at":{NOW},"failed":false,"interrupted":false,{task}"#
    );
    let nonce = format!(r#""nonce":"{}""#, "a".repeat(16));
    assert!(document(format!("{{{nonce},{rest}}}").as_bytes()).is_some());
    assert!(document(format!("{{{nonce},{nonce},{rest}}}").as_bytes()).is_none());
}
