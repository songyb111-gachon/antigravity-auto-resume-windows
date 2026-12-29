//! Transcripts with edited and retried messages against Python 0.1.3 (`golden/export_rewind.py`).
mod fixtures;
mod listed;
use app_antigravity::{
    delivery::{TurnType, check_marker_in_transcript, parse_rows},
    listing::{Read, Row},
    passed::{Around, Judged, Skip, judge},
};
use listed::{Step, cases, read, transcript};
use serde_json::{Value, json};

const UUID: &str = "12345678-1234-4234-8234-123456789abc";

#[test]
fn golden_rewound_transcripts() {
    let all = cases(include_str!("golden/rewind.json"));
    let (mut rewound, mut whole, mut stripped) = (0, 0, 0);
    for c in &all {
        let rows: Vec<Option<Value>> = serde_json::from_value(c["rows"].clone()).expect("rows");
        let ours = parse_rows(&rows, true).expect("a transcript");
        let users: Vec<_> = ours
            .users
            .iter()
            .map(|u| json!([u.step_index, u.created_at_epoch, u.markers]))
            .collect();
        let turns: Vec<_> = ours
            .turns
            .iter()
            .map(|t| {
                let kind = match t.kind {
                    TurnType::UserInput => "USER_INPUT",
                    TurnType::PlannerResponse => "PLANNER_RESPONSE",
                };
                json!([kind, t.step_index, t.created_at_epoch, t.markers])
            })
            .collect();
        let errors: Vec<_> = ours
            .errors
            .iter()
            .map(|e| json!([e.step_index, e.model]))
            .collect();
        let mine = json!({
            "rows": c["rows"], "complete": ours.complete, "rewound": ours.rewound, "markers": ours.markers,
            "users": users, "turns": turns, "errors": errors, "last": ours.last_step_index,
            "tokens": ours.token_total, "model": ours.conversation_model, "pool": ours.conversation_pool.as_str(),
        });
        assert_eq!(&mine, c);
        rewound += usize::from(ours.rewound);
        whole += usize::from(ours.rewound && ours.complete);
        // A marker that only replaced turns showed is known, and proves nothing.
        for marker in &ours.markers {
            if ours.complete && !ours.users.iter().any(|u| u.markers.contains(marker)) {
                assert_eq!(check_marker_in_transcript(&ours, marker, -1), Some(false));
                stripped += 1;
            }
        }
    }
    assert!(
        rewound > 300 && whole > 200 && stripped > 100,
        "{rewound} {whole} {stripped}"
    );
}

/// The stop of a recorded world, judged with these lines.
fn judged(world: &Value, lines: &Value, now: f64) -> Judged {
    let Read::Row(row) = read(&world["row"], true) else {
        panic!("a row")
    };
    let row: &Row = &row;
    judge(
        &Step::read(&world["steps"][0]).lend(),
        &Around {
            conversation: UUID,
            transcript: transcript(lines).as_ref(),
            summary: Some(row),
            latest_turn_step: world["latest"].as_u64(),
            allow_subagent: true,
            now,
        },
    )
    .expect("a conversation")
}

#[test]
fn a_stop_older_than_an_edited_message_is_of_the_turns_it_replaced() {
    let mut checked = 0;
    for c in &cases(include_str!("golden/passed_judge.json")) {
        let world = &c["world"];
        if !c["record"].is_object() || c["summary"] != true {
            continue;
        }
        let now = c["now"].as_f64().expect("now");
        let before = judged(world, &world["lines"], now);
        let (Ok(record), Some(stopped)) = (&before.verdict, before.stopped_at) else {
            continue;
        };
        let lines = world["lines"].as_array().expect("lines");
        let user = world["steps"][0]["user"].clone();
        let at = lines
            .iter()
            .position(|row| row["type"] == "USER_INPUT" && row["step_index"] == user)
            .expect("the message");
        let sent = |when: f64| {
            let mut row = lines[at].clone();
            row["created_at"] = json!(when);
            row["source"] = json!("USER_EXPLICIT");
            row
        };
        let edited = |when: f64| {
            let mut all = lines.clone();
            all.push(sent(when));
            judged(world, &Value::from(all), now)
        };
        let after_the_edit = edited(stopped - 1.0);
        let taken = after_the_edit
            .verdict
            .as_ref()
            .expect("a stop after the edit");
        assert_eq!(taken.step_index, record.step_index);
        assert_eq!(taken.completed_at, stopped);
        assert_eq!(
            edited(stopped + 1.0).verdict.map_err(|why| why.skip).err(),
            Some(Skip::ProjectionStale)
        );
        // With no edit, a time before the message is only a wrong time.
        let mut plain = lines.clone();
        plain[at] = sent(stopped + 1.0);
        let plain = judged(world, &Value::from(plain), now);
        assert_eq!(plain.verdict.expect("a stop").completed_at, stopped + 1.0);
        checked += 1;
    }
    assert!(checked > 50, "{checked}");
}
