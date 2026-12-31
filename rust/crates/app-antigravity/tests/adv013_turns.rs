use app_antigravity::{
    delivery::parse_rows,
    listing::{Read, Row},
    steps::SummaryFacts,
    turns::{End, Interruption, Turns, judge, summary_is_running},
};
use serde_json::{Value, json};

fn end(v: &Value) -> End {
    match v.as_str() {
        Some("running" | "inProgress") => End::Running,
        Some("failed") => End::Failed,
        Some("completed") => End::Completed,
        Some("interrupted") => End::Interrupted,
        Some("unknown") | None => End::Unknown,
        _ => panic!("{v}"),
    }
}

fn answers() -> Value {
    serde_json::from_str(include_str!("golden/adv013_turns.json")).unwrap()
}

fn read(c: &Value) -> Turns {
    let s = &c[0];
    let facts = SummaryFacts {
        summary_status: s["summary_status"].as_u64(),
        termination_reason: s["termination_reason"].as_u64(),
        cut_off: s["cut_off"] == true,
        background_task_count: s["background_task_count"].as_u64(),
        has_running_subagents: s["has_running_subagents"].as_u64(),
        summary_not_fully_idle: s["summary_not_fully_idle"].as_u64(),
        ..Default::default()
    };
    let Read::Row(row) = Row::read(s.clone(), facts, false) else {
        panic!()
    };
    assert_eq!(summary_is_running(&row), c[3]);
    let rows: Vec<_> = c[1].as_array().unwrap().iter().cloned().map(Some).collect();
    Turns::read(row, parse_rows(&rows, true).unwrap(), None, None, 0.0).unwrap()
}

#[test]
fn only_the_last_turn_can_end() {
    let a = answers();
    for c in a[1].as_array().unwrap() {
        let t = read(c);
        let first = a[0].as_str().unwrap();
        assert_eq!(t.status(first), end(&c[4]), "{c}");
        assert_eq!(t.latest().unwrap().turn_id, c[5]);
        assert_eq!(json!(t.error_turns(first).unwrap()), c[6]);
    }
}

#[test]
fn the_last_step_and_the_turn_can_disagree() {
    for c in answers()[1].as_array().unwrap() {
        match read(c).latest_taken_up() {
            None => assert!(c[8].is_null()),
            Some(last) => {
                assert_eq!(last.ordinal, c[8][0]);
                assert_eq!(last.status, end(&c[8][1]));
                assert_eq!(last.turn_status, end(&c[8][2]));
            }
        }
    }
}

#[test]
fn follow_the_task() {
    let a = answers();
    let mut stricter = 0;
    for c in a[1].as_array().unwrap() {
        let records: Vec<_> = c[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Interruption {
                thread: c[0]["conversation_id"].as_str().unwrap(),
                turn: r["turn_id"].as_str().unwrap(),
                parent: r["parent_interruption_id"].as_str(),
                detected_at: r["detected_at"].as_f64().unwrap(),
                id: r["interruption_id"].as_str().unwrap(),
                state: r["state"].as_str().unwrap(),
                recovery: r["recovery_turn_id"].as_str(),
            })
            .collect();
        let got = read(c).end_of(a[0].as_str().unwrap(), &records);
        // A future state is unreadable; a supersession without a newer turn cannot prove an ending.
        if records.iter().any(|r| r.state == "future")
            || (c[5] == a[0]
                && records
                    .iter()
                    .any(|r| matches!(r.state, "superseded" | "superseded_by_user")))
        {
            assert!(matches!(end(&c[7]), End::Running | End::Failed), "{c}");
            assert_eq!(got, End::Unknown, "{c}");
            stricter += 1;
        } else {
            assert_eq!(got, end(&c[7]), "{c}");
        }
    }
    assert_eq!(stricter, 4);
}

#[test]
fn all_tasks_must_count() {
    for v in answers()[2].as_array().unwrap() {
        let ends: Vec<_> = v[0].as_array().unwrap().iter().map(end).collect();
        assert_eq!(judge(&ends, v[1] == true, v[2] == true), v[3]);
    }
}
#[test]
fn wider_stops_are_distinct_from_pending_recovery() {
    use app_antigravity::{passed::ErrorStep, steps::StepTimes};
    let a = answers();
    for c in a[3].as_array().unwrap() {
        let Read::Row(row) = Row::read(
            c[1].clone(),
            SummaryFacts {
                termination_reason: Some(1),
                ..Default::default()
            },
            false,
        ) else {
            panic!()
        };
        let parsed=parse_rows(&[Some(json!({"type":"USER_INPUT","step_index":0,"status":"DONE","created_at":1700000000,"model":"gemini-test"})),
            Some(json!({"type":"ERROR_MESSAGE","step_index":1}))],true).unwrap();
        let payload: Vec<u8> = serde_json::from_value(c[0].clone()).unwrap();
        let step = ErrorStep {
            step_index: 1,
            user_index: Some(0),
            status: &json!(7),
            payload: Some(&payload),
            times: &StepTimes {
                completed_at: Some(1700000002.),
                ..Default::default()
            },
        };
        let turns = Turns::read(row, parsed, Some(&step), Some(1), 1700000003.).unwrap();
        let last = turns.latest_taken_up().unwrap();
        assert_eq!(last.ordinal, c[2]);
        assert_eq!(json!(last.category.map(|v| v.as_str())), c[3]);
        assert_eq!(json!(last.blocked_pool.map(|v| v.as_str())), c[4]);
        assert_eq!(last.identity_at, c[5].as_f64());
        assert_eq!(last.at, c[6].as_f64());
        assert_eq!(last.admissible, c[7]);
        assert_eq!(turns.pending_failure(a[0].as_str().unwrap()), c[8]);
    }
}

#[test]
fn a_newer_database_turn_may_be_missing_from_both_other_files() {
    let Read::Row(row) = Row::read(
        json!({"conversation_id":"00000000-0000-4000-8000-000000000001",
        "status":"IDLE","step_count":2,"last_user_input_step_index":0,"nesting_depth":0,"killed":0,"not_fully_idle":0}),
        SummaryFacts {
            termination_reason: Some(4),
            ..Default::default()
        },
        false,
    ) else {
        panic!()
    };
    let parsed = parse_rows(
        &[
            Some(json!({"type":"USER_INPUT","step_index":0})),
            Some(json!({"type":"PLANNER_RESPONSE","step_index":1,"status":"DONE"})),
        ],
        true,
    )
    .unwrap();
    assert!(Turns::read(row, parsed, None, Some(2), 1700000003.).is_none());
}

#[test]
fn an_unlisted_input_never_ends_a_task() {
    let a = answers();
    let case = a[1]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c[4] == "completed")
        .unwrap();
    let Read::Row(row) = Row::read(
        case[0].clone(),
        SummaryFacts {
            termination_reason: Some(4),
            ..Default::default()
        },
        false,
    ) else {
        panic!()
    };
    let parsed = parse_rows(
        &[
            Some(json!({"type":"USER_INPUT","step_index":0})),
            Some(json!({"type":"PLANNER_RESPONSE","step_index":1,"status":"DONE"})),
        ],
        true,
    )
    .unwrap();
    assert_eq!(
        app_antigravity::turns::turn_status(&row, &parsed, 1),
        End::Unknown
    );
    let error = app_antigravity::passed::ErrorStep {
        step_index: 2,
        user_index: Some(0),
        status: &json!(7),
        payload: None,
        times: &Default::default(),
    };
    assert!(Turns::read(row, parsed, Some(&error), Some(2), 1700000003.).is_none());
}
