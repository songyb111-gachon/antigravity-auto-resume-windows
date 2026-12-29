use app_antigravity::{delivery::*, errors::Pool, quota::*, steps::*};
use serde_json::{Value, json};

fn usage(buckets: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"command":{"data":{"groups":[{"buckets":buckets}]}}}))
        .expect("fixture")
}

fn positive() -> Pools {
    parse_usage(&usage(
        json!([{"id":"gemini-5h","window":"5h","remaining_fraction":1}]),
    ))
}

#[test]
fn differs_conflicting_resets_open_once_the_latest_has_passed() {
    // Python collapses conflicting resets into an absent stop: a live reading then opens a pool before its reset, and
    // without one it stays shut after the last of them. The latest reset counts here, as one that all agree on does.
    let reset = newest_reset(&[(Some(5.0), 20.0), (Some(5.0), 30.0)]);
    let live = positive();
    assert_eq!(reset, ResetEvidence::Conflicting { latest_reset: 30.0 });
    assert_eq!(
        combined(Pool::Gemini, reset, Some(&live.gemini), 10.0, false).available,
        Some(false)
    );
    let after = |live, unread| combined(Pool::Gemini, reset, live, 30.0, unread);
    // Before the latest nothing opens it, not a good reading and not the earlier reset.
    for now in [19.9, 20.0, 25.0, 29.9] {
        for live in [None, Some(&live.gemini)] {
            assert_eq!(
                combined(Pool::Gemini, reset, live, now, false).available,
                Some(false)
            );
        }
    }
    // After it a live reading decides, a spent pool as well.
    assert_eq!(after(Some(&live.gemini), false).available, Some(true));
    assert_eq!(
        after(Some(&live.gemini), false).reason,
        QuotaReason::LiveReading
    );
    let mut spent = live.gemini.clone();
    spent.available = Some(false);
    assert_eq!(after(Some(&spent), false).available, Some(false));
    // Without one the passed reset opens it, unless a conversation was not read: that one may hold a newer stop.
    let alone = after(None, false);
    assert_eq!(
        (alone.available, alone.reset_at, alone.reason),
        (Some(true), Some(30.0), QuotaReason::QuotaStopReset)
    );
    assert_eq!(after(None, true).available, None);
    assert_eq!(newest_reset(&[]), ResetEvidence::NoStop);
    let elapsed = combined(Pool::Gemini, ResetEvidence::Agreed(10.0), None, 10.0, false);
    assert_eq!(elapsed.available, Some(true));
    assert_eq!(elapsed.reason, QuotaReason::QuotaStopReset);
    assert_eq!(elapsed.unread, Some(QuotaReason::QuotaStopUnknown));
}

#[test]
fn differs_impossible_fraction_is_unreadable() {
    // Python permits impossible positive fractions; they cannot establish quota.
    let pools = parse_usage(&usage(
        json!([{"id":"gemini-5h","window":"5h","remaining_fraction":2},{"id":"gemini-weekly","window":"weekly","remaining_fraction":2}]),
    ));
    assert_eq!(pools.gemini.available, None);
    assert!(!complete_pool(&pools, Pool::Gemini));
    assert_eq!(pool_ready(Some(&pools), Pool::Gemini, Some(true)).0, None);
    // It never counts as available by itself, and is no worse than any other reading that failed: a passed reset
    // still opens the pool, and one that has not passed keeps it shut.
    let odd = |reset, unread| {
        let found = combined(Pool::Gemini, reset, Some(&pools.gemini), 10.0, unread);
        (found.available, found.reason)
    };
    let unreadable = QuotaReason::InvalidFraction;
    assert_eq!(odd(ResetEvidence::NoStop, false), (None, unreadable));
    assert_eq!(odd(ResetEvidence::Agreed(9.0), true), (None, unreadable));
    assert_eq!(odd(ResetEvidence::Agreed(11.0), false).0, Some(false));
    assert_eq!(
        odd(ResetEvidence::Agreed(9.0), false),
        (Some(true), QuotaReason::QuotaStopReset)
    );
}

#[test]
fn differs_model_length_and_retained_copy_bound() {
    // The pre-fix run used one error row; the fixed code handles the reviewer's full 8,192-row input.
    let mut rows = vec![Some(json!({"step_index":0,"model":"x".repeat(1048576)}))];
    rows.extend((1..=8192).map(|i| Some(json!({"step_index":i,"type":"ERROR_MESSAGE"}))));
    let parsed = parse_rows(&rows, true).expect("bounded transcript");
    assert!(parsed.conversation_model.is_none());
    assert!(parsed.errors.iter().all(|e| e.model.is_none()));
    let rows = [
        Some(json!({"step_index":0,"model":"한".repeat(256)})),
        Some(json!({"step_index":1,"type":"ERROR_MESSAGE"})),
    ];
    assert!(
        parse_rows(&rows, true).expect("limit").errors[0]
            .model
            .is_some()
    );
    let mut rows = vec![Some(json!({"step_index":0,"model":"한".repeat(256)}))];
    rows.extend((1..=40_000).map(|i| Some(json!({"step_index":i,"type":"ERROR_MESSAGE"}))));
    assert!(parse_rows(&rows, true).is_none());
}

#[test]
fn differs_missing_planner_status_is_unknown() {
    // Python calls a planner without a status completed; no such completion was observed.
    let marker = "[antigravity-auto-resume:0123456789abcdef]";
    let rows = [
        Some(json!({"step_index":1,"type":"USER_INPUT","source":"USER_EXPLICIT","content":marker})),
        Some(json!({"step_index":2,"type":"PLANNER_RESPONSE"})),
    ];
    let parsed = parse_rows(&rows, true).expect("transcript");
    let found =
        marker_rows("00000000-0000-0000-0000-000000000001", marker, &parsed).expect("marker");
    assert_eq!(found[0].status, TurnStatus::Unknown);
    let mut rows = rows.to_vec();
    rows.push(Some(
        json!({"step_index":3,"type":"PLANNER_RESPONSE","status":"RUNNING"}),
    ));
    let parsed = parse_rows(&rows, true).expect("transcript");
    assert_eq!(
        marker_rows("00000000-0000-0000-0000-000000000001", marker, &parsed).expect("marker")[0]
            .status,
        TurnStatus::Unknown
    );
}

#[test]
fn private_number_object_is_not_quota() {
    let raw = usage(
        json!([{"id":"gemini-5h","remaining_fraction":{"$serde_json::private::Number":"1"}}]),
    );
    assert_eq!(parse_usage(&raw).gemini.available, None);
    let escaped=br#"{"command":{"data":{"groups":[{"buckets":[{"id":"gemini-5h","remaining_fraction":{"\u0024serde_json::private::Number":"1"}}]}]}}}"#;
    assert_eq!(parse_usage(escaped).gemini.available, None);
}

#[test]
fn malformed_offset_is_unreadable() {
    let raw = usage(
        json!([{"id":"gemini-5h","remaining_fraction":1,"reset_time":"2026-01-01T00:00:00++1:00"}]),
    );
    assert_eq!(parse_usage(&raw).gemini.available, None);
}

#[test]
fn duplicate_chronology_differs_from_known_absence() {
    let duplicate = [
        Step {
            index: 1,
            step_type: 17,
        },
        Step {
            index: 1,
            step_type: 14,
        },
    ];
    assert_eq!(latest_error(&[]), LatestError::NoError);
    assert_eq!(latest_error(&duplicate), LatestError::Unknown);
}

#[test]
fn combined_retains_pool_identity() {
    let live = positive();
    let read = combined(
        Pool::Gemini,
        ResetEvidence::NoStop,
        Some(&live.gemini),
        10.0,
        false,
    );
    assert_eq!(read.pool(), Pool::Gemini);
    assert_eq!(read.available, Some(true));
    assert_eq!(
        combined(
            Pool::ClaudeGpt,
            ResetEvidence::NoStop,
            Some(&live.gemini),
            10.0,
            false
        )
        .available,
        None
    );
    let historical = combined(Pool::Gemini, ResetEvidence::Agreed(10.0), None, 10.0, false);
    assert_eq!(
        combined(
            Pool::Gemini,
            ResetEvidence::NoStop,
            Some(&historical),
            10.0,
            false
        )
        .available,
        None
    );
    let swapped = Pools {
        gemini: live.claude_gpt,
        claude_gpt: read,
    };
    assert_eq!(
        pool_ready(Some(&swapped), Pool::ClaudeGpt, Some(true)).0,
        None
    );
}

#[test]
fn differs_oversized_error_model_cannot_select_another_pool() {
    // Python recognizes the token within an oversized name. A malformed model does not identify either pool.
    use app_antigravity::errors::{ErrorRow, classify_error};
    fn bytes(field: u8, value: &[u8]) -> Vec<u8> {
        let tag = field * 8 + 2;
        let mut out = if tag >= 128 { vec![tag, 1] } else { vec![tag] };
        let mut n = value.len();
        while n >= 128 {
            out.push(((n & 127) as u8) | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out.extend_from_slice(value);
        out
    }
    let detail=serde_json::to_vec(&json!({"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":"RATE_LIMIT_EXCEEDED","metadata":{"model":format!("claude-{}","x".repeat(256))}})).expect("fixture");
    let mut err = bytes(6, b"sample-35");
    err.extend([56, 173, 3]);
    err.extend(bytes(10, &detail));
    let envelope = bytes(24, &bytes(3, &err));
    let row = ErrorRow {
        payload: Some(&envelope),
        step_index: &json!(35),
        step_status: &json!(3),
        summary_cut_off: false,
        summary_refusal: None,
    };
    let classified = classify_error(Some(&row), Some("gemini"), true);
    assert!(classified.recoverable);
    assert_eq!(classified.blocked_pool, Pool::Unknown);
}

#[test]
fn healthy_tool_history_keeps_delivered_marker() {
    let marker = "[antigravity-auto-resume:0123456789abcdef]";
    let mut rows: Vec<_> = (0..100_000)
        .map(|i| Some(json!({"step_index":i,"type":"TOOL_CALL","status":"DONE"})))
        .collect();
    rows.push(Some(
        json!({"step_index":100000,"type":"USER_INPUT","source":"USER_EXPLICIT","content":marker}),
    ));
    let parsed = parse_rows(&rows, true).expect("healthy tool transcript fits the budget");
    assert!(parsed.complete);
    assert_eq!(parsed.last_step_index, Some(100_000));
    assert_eq!(parsed.users.len(), 1);
    assert_eq!(parsed.turns.len(), 1);
    assert!(parsed.errors.is_empty());
    assert_eq!(
        check_marker_in_transcript(&parsed, marker, 99_999),
        Some(true)
    );
}
