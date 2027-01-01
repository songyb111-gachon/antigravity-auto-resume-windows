//! Type 17 as recorded by the desktop. All examples enter through the classifier.
use app_antigravity::errors::{
    Category::*, Classification, ErrorRow, Form, Pool, classify_error, error_shape,
};
use serde_json::{Value, json};

fn var(mut n: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
    bytes
}
fn int(field: u64, n: u64) -> Vec<u8> {
    [var(field << 3), var(n)].concat()
}
fn blob(field: u64, raw: &[u8]) -> Vec<u8> {
    [var(field << 3 | 2), var(raw.len() as u64), raw.to_vec()].concat()
}
fn any(kind: &str, raw: &[u8]) -> Vec<u8> {
    let name = format!("type.googleapis.com/google.rpc.{kind}");
    blob(10, &[blob(1, name.as_bytes()), blob(2, raw)].concat())
}
fn detail(reason: &str, metadata: Value) -> Vec<u8> {
    let mut raw = blob(1, reason.as_bytes());
    for (key, v) in metadata.as_object().unwrap() {
        raw.extend(blob(
            3,
            &[
                blob(1, key.as_bytes()),
                blob(2, v.as_str().unwrap().as_bytes()),
            ]
            .concat(),
        ));
    }
    any("ErrorInfo", &raw)
}
fn envelope(fields: &[u8], extra: &[u8]) -> Vec<u8> {
    let error = [
        blob(1, b"Sample error"),
        blob(6, b"sample-35"),
        fields.to_vec(),
    ]
    .concat();
    blob(24, &[blob(3, &error), int(5, 1), extra.to_vec()].concat())
}
fn step(code: u64, reason: &str, more: Vec<u8>) -> Vec<u8> {
    let mut fields = int(7, code);
    if !reason.is_empty() {
        fields.extend(detail(reason, json!({})));
    }
    fields.extend(more);
    envelope(&fields, &[])
}
fn read(data: &[u8], index: u64, status: Value, cut: bool, model: Option<&str>) -> Classification {
    let row = ErrorRow {
        payload: Some(data),
        step_index: &json!(index),
        step_status: &status,
        summary_cut_off: cut,
        summary_refusal: None,
    };
    classify_error(Some(&row), model, true)
}
fn classify(data: &[u8]) -> Classification {
    read(data, 35, json!(3), false, Some("gemini-example"))
}

const RATE: &str = "RATE_LIMIT_EXCEEDED";
const BUSY: &str = "MODEL_CAPACITY_EXHAUSTED";
const LIMIT: &str = "QUOTA_EXHAUSTED";

#[test]
fn only_measured_codes_and_reasons_are_retried() {
    for (codes, reason, category, why) in [
        (
            &[13, 14, 500, 502, 503, 504, 599][..],
            "",
            Server5xx,
            "server_error",
        ),
        (&[429, 503], BUSY, Server5xx, "capacity_exhausted"),
        (
            &[503, 14],
            "PREFILL_QUEUE_OVERLOADED",
            Server5xx,
            "capacity_exhausted",
        ),
        (&[4], "", Timeout, "deadline_exceeded"),
        (&[8, 429], RATE, RateLimitTransient, "rate_limit_exceeded"),
        (&[8], "", RateLimitTransient, "resource_exhausted"),
        (&[16, 401], "", TerminalAuth, "unauthenticated"),
        (&[16], "SAMPLE_REASON", TerminalAuth, "unauthenticated"),
        (
            &[3, 9, 11, 12, 400, 413, 422],
            "",
            TerminalInvalid,
            "invalid_argument",
        ),
        (&[5, 404], "", TerminalInvalid, "not_found"),
        (&[5, 400], "MODEL_NOT_FOUND", TerminalInvalid, "not_found"),
        (&[7], "", TerminalPermission, "permission_denied"),
        (&[6, 10, 15], "", TerminalFailure, "terminal_error"),
        (
            &[429],
            "NON_RETRYABLE_QUOTA_EXCEEDED",
            TerminalFailure,
            "terminal_error",
        ),
        (
            &[400],
            "TURN_BUDGET_EXCEEDED",
            TerminalFailure,
            "terminal_error",
        ),
        (&[1], "", TerminalUser, "canceled"),
        (&[2, 99, 403], "", Unknown, "unknown_error_code"),
        (&[429], "", Unknown, "quota_reason_missing"),
        (
            &[429],
            "MODEL_QUOTA_EXHAUSTED",
            Unknown,
            "unknown_error_reason",
        ),
        (
            &[429],
            "GEMINI_ENTERPRISE_USER_QUOTA_EXHAUSTED",
            Unknown,
            "unknown_error_reason",
        ),
        (&[8, 503], LIMIT, Unknown, "unknown_error_reason"),
        (&[503], "SAMPLE_NEW_REASON", Unknown, "unknown_error_reason"),
        (&[503], RATE, Unknown, "unknown_error_reason"),
    ] {
        for &code in codes {
            let got = classify(&step(code, reason, vec![]));
            assert_eq!(
                (got.category, got.reason.as_str()),
                (Some(category), why),
                "{code} {reason}"
            );
            assert_eq!(
                got.recoverable,
                matches!(category, Server5xx | Timeout | RateLimitTransient)
            );
            if got.recoverable {
                assert_eq!(got.blocked_pool, Pool::Gemini);
                assert_eq!((got.retry_after, got.reset_at), (None, None));
            }
        }
    }
    assert_eq!(
        classify(&envelope(&[], &[])).reason.as_str(),
        "missing_error_code"
    );
}

fn delay(seconds: u64, nanos: u64) -> Vec<u8> {
    any(
        "RetryInfo",
        &blob(1, &[int(1, seconds), int(2, nanos)].concat()),
    )
}
fn rate_seconds(text: &str) -> Vec<u8> {
    blob(
        10,
        json!([
            {"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":RATE},
            {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":text}
        ])
        .to_string()
        .as_bytes(),
    )
}
fn seconds(text: &str) -> Vec<u8> {
    blob(
        10,
        json!([{"@type":"type.googleapis.com/google.rpc.RetryInfo",
        "retryDelay":text}])
        .to_string()
        .as_bytes(),
    )
}

#[test]
fn credits_verification_and_terms_override_retry_advice() {
    for reason in [
        "PREPAID_BALANCE_EXHAUSTED",
        "INSUFFICIENT_G1_CREDITS_BALANCE",
        "BILLING_ACCOUNT_SPEND_LIMIT_EXCEEDED",
        "PROJECT_SPEND_CAP_EXCEEDED",
        "USER_SPEND_CAP_EXCEEDED",
    ] {
        for code in [429, 403, 8, 503] {
            let got = classify(&step(code, reason, delay(30, 0)));
            assert_eq!(got.category, Some(TerminalPolicy));
            assert_eq!(got.reason.as_str(), "credits_or_spend");
            assert!(!got.recoverable);
        }
    }
    for (code, reason, metadata) in [
        (
            403,
            "VALIDATION_REQUIRED",
            json!({"validation_url":"sample"}),
        ),
        (403, "VALIDATION_REQUIRED", json!({})),
        (
            403,
            "TOS_VIOLATION",
            json!({"appeal_url":"sample","uiMessage":"true"}),
        ),
        (403, "WORKSPACE_TOS_VIOLATION_CONTACT_SUPPORT", json!({})),
        (403, "SAMPLE_ACTION", json!({"appeal_url":"sample"})),
        (429, RATE, json!({"appeal_url":"sample"})),
    ] {
        let got = classify(&step(code, "", detail(reason, metadata)));
        assert_eq!(got.category, Some(TerminalPermission));
        assert_eq!(got.reason.as_str(), "verification_required");
        assert!(!got.recoverable);
    }
}

#[test]
fn retry_info_rounds_up_and_never_authorizes_more_than_a_day() {
    for (code, reason, data, expected) in [
        (429, RATE, delay(90, 500_000_000), Some(91)),
        (429, RATE, delay(90, 0), Some(90)),
        (429, "", rate_seconds("90.5s"), Some(91)),
        (429, "", rate_seconds("7s"), Some(7)),
        (503, BUSY, delay(9, 0), Some(9)),
        (14, "", delay(30, 0), Some(30)),
        (4, "", seconds("86400s"), Some(86400)),
        (429, RATE, delay(0, 0), None),
    ] {
        let got = classify(&step(code, reason, data));
        assert!(got.recoverable, "{got:?}");
        assert_eq!(got.retry_after, expected);
    }
    for data in [
        step(429, RATE, delay(86401, 0)),
        step(503, "", seconds("86400.5s")),
    ] {
        let got = classify(&data);
        assert!(!got.recoverable);
        assert_eq!(got.category, Some(Unknown));
        assert_eq!(got.reason.as_str(), "retry_delay_beyond_a_day");
    }
}

#[test]
fn only_finished_matching_steps_without_a_retry_effect_are_eligible() {
    let fields = int(7, 503);
    let busy = envelope(&fields, &[]);
    for (effect, reason) in [
        (2, "effect_retry_feedback"),
        (3, "effect_retry_silent"),
        (4, "effect_retry_transient"),
        (5, "effect_inline"),
        (9, "effect_unknown"),
    ] {
        let got = classify(&envelope(&fields, &int(6, effect)));
        assert!(!got.recoverable);
        assert_eq!(got.reason.as_str(), reason);
    }
    for extra in [vec![], int(6, 0), int(6, 1)] {
        assert!(classify(&envelope(&fields, &extra)).recoverable);
    }
    for status in [1, 2, 6, 8, 9, 11, 12, 3, 7] {
        let data = [int(1, 17), int(4, status), busy.clone()].concat();
        for got in [classify(&data), read(&busy, 35, json!(status), false, None)] {
            match status {
                3 | 7 => assert!(got.recoverable),
                12 => assert_eq!(got.reason.as_str(), "interrupted_app_resumes"),
                _ => assert_eq!(got.reason.as_str(), "step_not_finished"),
            }
        }
    }
    assert!(read(&busy, 35, Value::Null, false, None).recoverable);
    assert_eq!(
        read(&busy, 35, json!(3), true, None).reason.as_str(),
        "interrupted_app_resumes"
    );
    assert_eq!(
        classify(&[int(1, 15), busy.clone()].concat())
            .reason
            .as_str(),
        "step_type_mismatch"
    );
    for data in [busy, step(429, RATE, vec![])] {
        assert_eq!(
            read(&data, 34, json!(3), false, None).reason.as_str(),
            "error_id_step_mismatch"
        );
    }
}

#[test]
fn fixed_fields_are_skipped_but_broken_messages_are_refused() {
    let mut good = step(503, "", vec![]);
    let mut fixed = vec![57];
    fixed.extend(12345_u64.to_le_bytes());
    fixed.push(77);
    fixed.extend(7_u32.to_le_bytes());
    fixed.extend(&good);
    assert!(classify(&fixed).recoverable);
    assert_eq!(
        read(&good, 35, json!("DONE"), false, None).reason.as_str(),
        "damaged_payload"
    );
    good.pop();
    for bad in [
        good,
        b"not protobuf".to_vec(),
        vec![128; 11],
        blob(24, &int(5, 1)),
        step(503, "", [delay(5, 0), delay(6, 0)].concat()),
        step(429, "", rate_seconds("soon")),
        step(429, "", rate_seconds("5m")),
        step(429, RATE, delay(u64::MAX - 4, 0)),
        step(429, RATE, delay(5, 1_000_000_000)),
        envelope(&blob(7, b"503"), &[]),
        envelope(&int(7, 503), &blob(6, b"1")),
    ] {
        let got = classify(&bad);
        assert!(!got.recoverable);
        assert_eq!(got.reason.as_str(), "damaged_payload");
    }
}

#[test]
fn the_shape_never_contains_message_text() {
    let data = step(400, "MODEL_NOT_FOUND", blob(2, b"private example"));
    let shape = error_shape(Some(&data), false);
    assert_eq!(shape.code.as_deref(), Some("ModelNotFound"));
    assert_eq!(shape.status, Some(400));
    assert_eq!(shape.form, Form::Tagged);
    assert!(shape.has_message);
    assert!(!format!("{shape:?}").contains("private example"));
}

const RESET: &str = "2026-12-14T11:41:40Z";

#[test]
fn the_limit_names_its_own_pool_and_reset_in_both_encodings() {
    let meta = json!({"model":"gemini-4-hydrogen-low","quotaResetTimeStamp":RESET,
        "quotaResetDelay":"40h21m54.626835658s"});
    let json = json!([
        {"@type":"type.googleapis.com/google.rpc.ErrorInfo","reason":LIMIT,"metadata":meta},
        {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"145314.626835658s"}
    ]);
    for info in [
        blob(10, json.to_string().as_bytes()),
        [detail(LIMIT, meta), delay(145314, 0)].concat(),
    ] {
        let fields = [blob(2, b"RESOURCE_EXHAUSTED"), info].concat();
        let data = step(429, "", fields);
        let got = read(&data, 35, json!(3), false, Some("claude-sample"));
        assert!(got.recoverable);
        assert_eq!(got.category, Some(UsageLimit));
        assert_eq!(got.reason.as_str(), "quota_exhausted");
        assert_eq!(got.conversation_pool, Pool::ClaudeGpt);
        assert_eq!(got.blocked_pool, Pool::Gemini);
        assert_eq!(got.uncertain, Some(false));
        assert_eq!(got.reset_at, Some(1797248500.0));
        assert!((got.stopped_at.unwrap() - (1797248500.0 - 145314.626835658)).abs() < 0.00001);
    }
    for (model, pool) in [
        ("future-model", Pool::Unknown),
        ("gemini-pro-orchestrator", Pool::Gemini),
    ] {
        let info = detail(LIMIT, json!({"model":model,"quotaResetTimeStamp":RESET}));
        let got = classify(&step(
            429,
            "",
            [blob(2, b"RESOURCE_EXHAUSTED"), info].concat(),
        ));
        assert!(got.recoverable);
        assert_eq!(got.blocked_pool, pool);
    }
    let named = step(503, "", detail(BUSY, json!({"model":"claude-example"})));
    assert_eq!(classify(&named).blocked_pool, Pool::ClaudeGpt);
    assert_eq!(
        read(&step(503, "", vec![]), 35, json!(3), false, None).blocked_pool,
        Pool::Unknown
    );
}

#[test]
fn a_limit_needs_the_nested_details_and_a_valid_reset() {
    let status = "RESOURCE_EXHAUSTED";
    for (word, reset, why) in [
        (status, None, "missing_reset_time"),
        (status, Some("tomorrow"), "invalid_reset_time"),
        (status, Some("2026-12-14T11:41:40"), "invalid_reset_time"),
        ("UNAVAILABLE", Some(RESET), "error_status_mismatch"),
    ] {
        let mut meta = json!({"model":"gemini-example"});
        if let Some(reset) = reset {
            meta["quotaResetTimeStamp"] = json!(reset);
        }
        let data = step(
            429,
            "",
            [blob(2, word.as_bytes()), detail(LIMIT, meta)].concat(),
        );
        let got = classify(&data);
        assert_eq!(got.reason.as_str(), why);
        assert_eq!((got.category, got.blocked_pool), (None, Pool::Unknown));
        assert!(!got.recoverable);
    }
    let info = detail(LIMIT, json!({"quotaResetTimeStamp":RESET}));
    let fields = [int(7, 429), blob(2, status.as_bytes()), info].concat();
    let mut good = envelope(&fields, &[]);
    assert!(classify(&good).recoverable);
    assert_eq!(
        read(&good, 34, json!(3), false, None).reason.as_str(),
        "error_id_step_mismatch"
    );
    let flat = blob(24, &[fields, blob(6, b"sample-35"), int(5, 1)].concat());
    let oversized = [good.clone(), blob(1, &vec![b'x'; 1024 * 1024])].concat();
    let nested = format!(
        r#"{{"reason":"{LIMIT}","extra":{}null{}}}"#,
        "[".repeat(50),
        "]".repeat(50)
    );
    let mut inner = blob(1, LIMIT.as_bytes());
    for _ in 0..50 {
        inner = [
            blob(1, b"type.googleapis.com/google.rpc.ErrorInfo"),
            blob(2, &inner),
        ]
        .concat();
    }
    good.pop();
    for bad in [
        flat,
        oversized,
        good,
        step(429, "", blob(10, nested.as_bytes())),
        step(429, "", blob(10, &inner)),
    ] {
        assert_eq!(classify(&bad).reason.as_str(), "damaged_payload");
    }
}
