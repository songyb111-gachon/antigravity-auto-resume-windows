mod fixtures;

use app_antigravity::{
    delivery,
    rescan::{
        Decision, Evidence, Reason, Record, Retired, StepsRead, TranscriptRead, WaitingRow,
        is_rescan_eligible, judge, record_markers, scan_order,
    },
    steps::Step,
};
use serde_json::{Value, json};

const THREAD: &str = "00000000-0000-4000-8000-000000000001";
const KEY_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const KEY_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn parse_rows(rows: &[Value], stable: bool) -> delivery::Transcript {
    let raw: Vec<Option<Value>> = rows
        .iter()
        .map(|row| (!row.is_null()).then(|| row.clone()))
        .collect();
    delivery::parse_rows(&raw, stable).expect("bounded test transcript")
}

#[test]
fn reason_keys_match_english_locale() {
    let all = fixtures::read(include_str!("golden/rescan.json"));
    let expected: Vec<&str> = all["reason_keys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    let got: Vec<&str> = Reason::ALL.iter().map(|reason| reason.text_key()).collect();
    assert_eq!(got, expected);
    for reason in Reason::ALL {
        assert_eq!(
            reason.text_key(),
            format!("desktop.rescan.reason.{}", reason.as_str())
        );
    }
}

#[test]
fn python_rescan_golden_cases() {
    let all = fixtures::read(include_str!("golden/rescan.json"));
    let cases = all["cases"].as_array().unwrap();
    let mut count = 0usize;
    let mut strict = 0usize;

    for case in cases {
        count += 1;
        let name = case["name"].as_str().unwrap();
        let steps_vec: Vec<Step> = case["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| Step {
                index: pair[0].as_u64().unwrap(),
                step_type: pair[1].as_u64().unwrap(),
            })
            .collect();
        let steps = match case["steps_kind"].as_str().unwrap() {
            "read" => StepsRead::Read(&steps_vec),
            "unreadable" => StepsRead::Unreadable,
            other => panic!("unexpected steps_kind {other}"),
        };
        let parsed = (case["tx_kind"].as_str() == Some("read")).then(|| {
            parse_rows(
                case["tx_rows"].as_array().unwrap(),
                case["tx_stable"].as_bool().unwrap(),
            )
        });
        let transcript = match case["tx_kind"].as_str().unwrap() {
            "read" => TranscriptRead::Read(parsed.as_ref().unwrap()),
            "missing" => TranscriptRead::Missing,
            "too_large" => TranscriptRead::TooLarge,
            "unreadable" => TranscriptRead::Unreadable,
            other => panic!("unexpected tx_kind {other}"),
        };
        let markers: Vec<&str> = case["markers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect();
        let evidence = Evidence {
            record: Record {
                interruption_id: case["interruption_id"].as_str(),
                conversation: case["thread_id"].as_str(),
                turn_id: case["turn_id"].as_str(),
                anchor_step: case["anchor"].as_i64(),
                markers: &markers,
            },
            home_known: case["home_known"].as_bool(),
            deadline: case["deadline"].as_f64(),
            monotonic: case["monotonic"].as_f64(),
            steps,
            transcript,
            history_settled: case["history_settled"].as_bool(),
            fresh_throughout: case["fresh"].as_bool(),
            valid_interruption: case["valid"].as_bool(),
        };

        let decision = judge(&evidence);
        let expected_outcome = case["expected"][0].as_str().unwrap();
        let expected_reason = case["expected"][1].as_str();

        // Five documented stricter cases where Rust refuses to trust missing/ambiguous/unsettled evidence.
        match name {
            "deadline_with_none_monotonic" => {
                assert_eq!(decision, Decision::Unresolved(Reason::OutOfTime), "{name}");
                strict += 1;
                continue;
            }
            "steps_duplicate_index" => {
                assert_eq!(decision, Decision::Unresolved(Reason::Unreadable), "{name}");
                strict += 1;
                continue;
            }
            "tx_unstable_no_newer_mock_fresh"
            | "history_unsettled_false"
            | "history_unsettled_none" => {
                assert_eq!(
                    decision,
                    Decision::Unresolved(Reason::ProjectionStale),
                    "{name}"
                );
                strict += 1;
                continue;
            }
            _ => {}
        }

        assert_eq!(
            (decision.outcome_str(), decision.reason_str()),
            (expected_outcome, expected_reason),
            "case {name}: {case}"
        );
    }

    assert_eq!(strict, 5);
    assert!(count >= 70, "expected full branch coverage, got {count}");
    println!("rescan: {count} golden cases, {strict} stricter projections");
}

#[test]
fn waiting_order_matches_python_rescan_pending() {
    let all = fixtures::read(include_str!("golden/rescan.json"));
    let ordering = &all["ordering"];
    let rows: Vec<WaitingRow<'_>> = ordering["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| WaitingRow {
            interruption_id: row["interruption_id"].as_str().unwrap(),
            conversation: row["thread_id"].as_str().unwrap(),
            state: row["state"].as_str().unwrap(),
            detected_at: row["detected_at"].as_f64().unwrap(),
            cancel_requested: row["cancel_requested"].as_bool().unwrap(),
            submitted: !row["submitted_at"].is_null(),
            queued: !row["queue_id"].is_null(),
        })
        .collect();
    let expected: Vec<&str> = ordering["expected_order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert_eq!(scan_order(&rows), expected);
    assert!(is_rescan_eligible(&rows[0]));
    assert!(!is_rescan_eligible(&rows[3]));
}

#[test]
fn sibling_records_of_one_conversation_are_ordered_and_independent() {
    // Two waiting records of one conversation: older at step 1 (KEY_A) and newer at step 5 (KEY_B).
    let rows = [
        WaitingRow {
            interruption_id: KEY_B,
            conversation: THREAD,
            state: "waiting_reset",
            detected_at: 200.0,
            cancel_requested: false,
            submitted: false,
            queued: false,
        },
        WaitingRow {
            interruption_id: KEY_A,
            conversation: THREAD,
            state: "waiting_poll",
            detected_at: 100.0,
            cancel_requested: false,
            submitted: false,
            queued: false,
        },
    ];
    assert_eq!(scan_order(&rows), vec![KEY_A, KEY_B]);

    // Step 3 is a person's turn after step 1; step 5 is the newer error stop (no step after 5).
    let steps = [
        Step {
            index: 0,
            step_type: 14,
        },
        Step {
            index: 1,
            step_type: 17,
        },
        Step {
            index: 3,
            step_type: 14,
        },
        Step {
            index: 5,
            step_type: 17,
        },
    ];
    let tx = parse_rows(
        &[
            json!({"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"first"}),
            json!({"step_index":1,"type":"ERROR_MESSAGE","status":"ERROR","error":"limit"}),
            json!({"step_index":3,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"retry myself"}),
            json!({"step_index":5,"type":"ERROR_MESSAGE","status":"ERROR","error":"limit"}),
        ],
        true,
    );
    let all = fixtures::read(include_str!("golden/rescan.json"));
    let turn_1 = all["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "turn_id_wrong_step")
        .unwrap()["turn_id"]
        .as_str()
        .unwrap();
    // Compute turn_id for anchor 5 through the existing delivery::marker_rows helper.
    let marker_a = &record_markers(Some(KEY_A), &[])[0];
    let probe_tx = parse_rows(
        &[
            json!({"step_index":5,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":marker_a}),
        ],
        true,
    );
    let turn_5 = &delivery::marker_rows(THREAD, marker_a, &probe_tx).unwrap()[0].turn_id;

    let decision_a = judge(&Evidence {
        record: Record {
            interruption_id: Some(KEY_A),
            conversation: Some(THREAD),
            turn_id: Some(turn_1),
            anchor_step: Some(1),
            markers: &[],
        },
        home_known: Some(true),
        deadline: None,
        monotonic: Some(10.0),
        steps: StepsRead::Read(&steps),
        transcript: TranscriptRead::Read(&tx),
        history_settled: Some(true),
        fresh_throughout: Some(true),
        valid_interruption: Some(false),
    });
    assert_eq!(decision_a, Decision::Retired(Retired::LaterTurnExists));
    assert_eq!(
        Retired::LaterTurnExists.target_state(),
        "superseded_by_user"
    );

    // Retiring KEY_A does not touch KEY_B: KEY_B has no step after 5 and is still valid.
    let decision_b = judge(&Evidence {
        record: Record {
            interruption_id: Some(KEY_B),
            conversation: Some(THREAD),
            turn_id: Some(turn_5),
            anchor_step: Some(5),
            markers: &[],
        },
        home_known: Some(true),
        deadline: None,
        monotonic: Some(10.0),
        steps: StepsRead::Read(&steps),
        transcript: TranscriptRead::Read(&tx),
        history_settled: Some(true),
        fresh_throughout: Some(true),
        valid_interruption: Some(true),
    });
    assert_eq!(decision_b, Decision::Rechecked);

    // If KEY_A's own marker lands after step 5, KEY_A retires as marker_in_transcript,
    // while KEY_B sees a product-marked input that is not its own and stays LaterUserUnproven.
    let steps_after = [
        Step {
            index: 0,
            step_type: 14,
        },
        Step {
            index: 1,
            step_type: 17,
        },
        Step {
            index: 5,
            step_type: 17,
        },
        Step {
            index: 6,
            step_type: 14,
        },
    ];
    let tx_after = parse_rows(
        &[
            json!({"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"first"}),
            json!({"step_index":1,"type":"ERROR_MESSAGE","status":"ERROR","error":"limit"}),
            json!({"step_index":5,"type":"ERROR_MESSAGE","status":"ERROR","error":"limit"}),
            json!({"step_index":6,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":format!("go on {marker_a}")}),
        ],
        true,
    );
    let a_marked = judge(&Evidence {
        record: Record {
            interruption_id: Some(KEY_A),
            conversation: Some(THREAD),
            turn_id: Some(turn_1),
            anchor_step: Some(1),
            markers: &[],
        },
        home_known: Some(true),
        deadline: None,
        monotonic: Some(10.0),
        steps: StepsRead::Read(&steps_after),
        transcript: TranscriptRead::Read(&tx_after),
        history_settled: Some(true),
        fresh_throughout: Some(true),
        valid_interruption: Some(false),
    });
    let b_sibling = judge(&Evidence {
        record: Record {
            interruption_id: Some(KEY_B),
            conversation: Some(THREAD),
            turn_id: Some(turn_5),
            anchor_step: Some(5),
            markers: &[],
        },
        home_known: Some(true),
        deadline: None,
        monotonic: Some(10.0),
        steps: StepsRead::Read(&steps_after),
        transcript: TranscriptRead::Read(&tx_after),
        history_settled: Some(true),
        fresh_throughout: Some(true),
        valid_interruption: Some(false),
    });
    assert_eq!(a_marked, Decision::Retired(Retired::MarkerInTranscript));
    assert_eq!(Retired::MarkerInTranscript.target_state(), "superseded");
    assert_eq!(b_sibling, Decision::Unresolved(Reason::LaterUserUnproven));
}

#[test]
fn nonfinite_clock_or_deadline_fails_closed() {
    let steps = [Step {
        index: 0,
        step_type: 17,
    }];
    let tx = parse_rows(&[], true);
    for (deadline, monotonic) in [
        (Some(f64::NAN), Some(1.0)),
        (Some(10.0), Some(f64::NAN)),
        (Some(f64::INFINITY), Some(1.0)),
        (Some(10.0), Some(f64::INFINITY)),
        (Some(10.0), None),
    ] {
        let decision = judge(&Evidence {
            record: Record {
                interruption_id: Some(KEY_A),
                conversation: Some(THREAD),
                turn_id: None,
                anchor_step: Some(0),
                markers: &[],
            },
            home_known: Some(true),
            deadline,
            monotonic,
            steps: StepsRead::Read(&steps),
            transcript: TranscriptRead::Read(&tx),
            history_settled: Some(true),
            fresh_throughout: Some(true),
            valid_interruption: Some(true),
        });
        assert_eq!(decision, Decision::Unresolved(Reason::OutOfTime));
    }
}
