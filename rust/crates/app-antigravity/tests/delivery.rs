mod fixtures;
use app_antigravity::delivery::{
    TurnStatus, check_marker_in_transcript, marker_rows, parse_rows, user_input_after,
};
use serde_json::{Value, json};

fn time_value(time: &Option<app_antigravity::delivery::RecordedTime>) -> Value {
    use app_antigravity::delivery::RecordedTime;
    match time {
        Some(RecordedTime::Text(s)) => json!(s),
        Some(RecordedTime::Epoch(n)) => json!(n),
        None => Value::Null,
    }
}

#[test]
fn golden_delivery() {
    let cases: Vec<Value> =
        serde_json::from_value(fixtures::read(include_str!("golden/delivery.json")))
            .expect("fixtures");
    let mut incomplete = 0;
    let mut unknown_status = 0;
    for c in cases {
        let rows: Vec<Option<Value>> = serde_json::from_value(c["rows"].clone()).expect("rows");
        let parsed = parse_rows(&rows, c["complete"] == true).expect("transcript");
        let users:Vec<_>=parsed.users.iter().map(|u|json!({"step_index":u.step_index,"markers":u.markers,"content_complete":u.content_complete,"created_at":time_value(&u.created_at),"created_at_epoch":u.created_at_epoch,"source":u.source,"status":u.status})).collect();
        assert_eq!(json!(users), c["users"]);
        use app_antigravity::delivery::TurnType;
        let turns:Vec<_>=parsed.turns.iter().map(|t|json!({"step_index":t.step_index,"type":match t.kind{TurnType::UserInput=>"USER_INPUT",TurnType::PlannerResponse=>"PLANNER_RESPONSE"},"created_at":time_value(&t.created_at),"created_at_epoch":t.created_at_epoch,"status":t.status,"markers":t.markers})).collect();
        assert_eq!(json!(turns), c["turns"]);
        let errors:Vec<_>=parsed.errors.iter().map(|e|json!({"step_index":e.step_index,"type":e.kind,"created_at":time_value(&e.created_at),"created_at_epoch":e.created_at_epoch,"status":e.status,"model":e.model,"error":e.error})).collect();
        assert_eq!(json!(errors), c["errors"]);
        assert_eq!(json!(parsed.markers), c["markers"]);
        assert_eq!(json!(parsed.token_total), c["token_total"]);
        assert_eq!(json!(parsed.last_step_index), c["last_step_index"]);
        assert_eq!(json!(parsed.conversation_model), c["conversation_model"]);
        assert_eq!(
            json!(parsed.conversation_pool.as_str()),
            c["conversation_pool"]
        );
        assert_eq!(json!(parsed.complete), c["complete"]);
        let found = marker_rows(
            c["thread"].as_str().expect("thread"),
            c["marker"].as_str().expect("marker"),
            &parsed,
        );
        let later = user_input_after(&parsed, c["after"].as_i64().expect("after"));
        if c["complete"] == false {
            assert!(found.is_none());
            assert!(later.is_none());
            assert_eq!(c["found"], json!([]));
            assert_eq!(c["later"], json!({}));
            incomplete += 1;
            continue;
        }
        let found = found.expect("complete marker evidence");
        let found:Vec<_>=found.iter().map(|r|json!({"ordinal":r.ordinal,"turn_id":r.turn_id,"status":match r.status{TurnStatus::Failed=>"failed",TurnStatus::InProgress=>"inProgress",TurnStatus::Completed=>"completed",TurnStatus::Unknown=>"unknown"},"first_unset":r.first_unset,"starts_turn":r.starts_turn,"client_id":r.client_id})).collect();
        let expected = c["found"].as_array().expect("reference hits");
        assert_eq!(found.len(), expected.len());
        let mut differs = false;
        for (actual, original) in found.iter().zip(expected) {
            let mut strict = original.clone();
            if actual["status"] == "unknown" {
                assert_eq!(original["status"], "completed");
                let ordinal = original["ordinal"].as_u64().expect("ordinal");
                let next = parsed
                    .users
                    .iter()
                    .filter_map(|u| u.step_index)
                    .filter(|i| *i > ordinal)
                    .min();
                assert!(parsed.turns.iter().any(|t| {
                    t.kind == TurnType::PlannerResponse
                        && t.step_index
                            .is_some_and(|i| i >= ordinal && next.is_none_or(|n| i < n))
                        && !matches!(t.status.as_deref(), Some("DONE" | "RUNNING"))
                }));
                strict["status"] = json!("unknown");
                differs = true;
            }
            assert_eq!(*actual, strict);
        }
        unknown_status += usize::from(differs);
        let later: serde_json::Map<String, Value> = later
            .expect("complete user evidence")
            .into_iter()
            .map(|(k, v)| (k.to_string(), json!(v.map(|v| &v.markers))))
            .collect();
        assert_eq!(json!(later), c["later"]);
    }
    println!("incomplete_delivery: {incomplete}; unknown_planner_status: {unknown_status}");
    assert_eq!(incomplete, 46);
    assert_eq!(unknown_status, 2);
}

#[test]
fn differs_incomplete_marker_is_unknown() {
    let parsed = parse_rows(&[], false).expect("parsed");
    assert_eq!(
        check_marker_in_transcript(&parsed, "[antigravity-auto-resume:0123456789abcdef]", -1),
        None
    );
    let outcome = app_antigravity::delivery::confirm_live_delivery(
        &parsed,
        "[antigravity-auto-resume:0123456789abcdef]",
        -1,
    );
    assert_eq!(outcome.confirmed, None);
    assert_eq!(outcome.reason, None);
}

#[test]
fn differs_malformed_error_text_is_unknown() {
    let parsed = parse_rows(
        &[Some(
            json!({"step_index":0,"type":"ERROR_MESSAGE","error":{"sample":1},"created_at":false}),
        )],
        true,
    )
    .expect("transcript");
    assert_eq!(parsed.errors[0].error, None);
    assert_eq!(parsed.errors[0].created_at, None);
}

#[test]
fn differs_ambiguous_marker_and_reconciles_order() {
    use app_antigravity::delivery::delivery_rows;
    use app_antigravity::steps::Step;
    let marker = "[antigravity-auto-resume:0123456789abcdef]";
    let thread = "00000000-0000-0000-0000-000000000001";
    let rows = vec![
        Some(
            json!({"step_index":1,"type":"USER_INPUT","source":"USER_EXPLICIT","content":"sample"}),
        ),
        Some(json!({"step_index":2,"type":"USER_INPUT","source":"USER_EXPLICIT","content":marker})),
    ];
    let transcript = parse_rows(&rows, true).expect("transcript");
    let steps = [
        Step {
            index: 1,
            step_type: 14,
        },
        Step {
            index: 2,
            step_type: 14,
        },
    ];
    let hits = delivery_rows(thread, marker, &transcript, &steps, 0).expect("agreed order");
    assert_eq!(hits[0].before_user_work, Some(true));
    assert!(delivery_rows(thread, marker, &transcript, &steps[1..], 0).is_none());
    let duplicate=parse_rows(&[Some(json!({"step_index":2,"type":"USER_INPUT","source":"USER_EXPLICIT","content":marker.repeat(2)}))],true).expect("transcript");
    assert_eq!(
        marker_rows(thread, marker, &duplicate)
            .expect("copies")
            .len(),
        2
    );
    assert_eq!(check_marker_in_transcript(&duplicate, marker, 0), None);
}
