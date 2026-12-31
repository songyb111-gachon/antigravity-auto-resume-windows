use car_machine::json::{Map, Str, Value};
use car_policy::classify::{failures, ladder};

#[test]
fn words_that_cannot_be_one_process_argument_are_refused_before_claim() {
    use car_policy::classify::continuation::validate_custom;
    assert!(validate_custom(&Value::from("a\0b")).is_err());
    assert_eq!(validate_custom(&Value::from("a\nb")).unwrap(), "a\nb");
}

#[test]
fn a_transport_word_does_not_overrule_an_explicit_refusal() {
    for message in [
        "Permission denied: timeout",
        "approval required (connection closed)",
        "User cancelled: deadline exceeded",
        "User  cancelled: timeout",
        "Permission\r\n denied: connection closed",
        "stream disconnected: canceled by user",
        "content policy violation: timed out",
        "invalid request: timeout",
        "context length exceeded: connection reset",
    ] {
        assert_eq!(
            failures::classify(&Value::Null, &Value::from(message)),
            "unknown",
            "{message}"
        );
    }
    assert_eq!(
        failures::classify(&Value::Null, &Value::from("connection refused")),
        "network_transient"
    );
    assert_eq!(
        failures::classify(
            &Value::from("usageLimitExceeded"),
            &Value::from("permission denied")
        ),
        "usage_limit"
    );
}

#[test]
fn an_http_auth_refusal_is_never_a_retryable_connection_failure() {
    // GUIDE 868-872 and STANDARDS A14. Codex can carry the HTTP status inside its variant.
    let mut retryable = Vec::new();
    for status in [401_i64, 403] {
        let mut payload = Map::new();
        payload.insert(Str::from("httpStatusCode"), Value::from(status));
        let mut info = Map::new();
        info.insert(Str::from("httpConnectionFailed"), Value::Object(payload));
        let category = failures::classify(&Value::Object(info), &Value::Null);
        if failures::is_recoverable(category) {
            retryable.push((status, category));
        }
    }
    assert!(retryable.is_empty(), "{retryable:?}");
}

/// PROM-4: standard A22 as the maintainer amended it on 2026-12-22: Custom's waits may be typed, within a fixed range.
#[test]
fn a_typed_custom_wait_is_taken_only_within_its_range() {
    let wait = |field: &str, attempt: i64, word: &str| {
        let mut settings = Map::new();
        settings.insert(Str::from("retry_timing"), Value::from("custom"));
        settings.insert(Str::from(field), Value::from(word));
        ladder::wait_before(
            &Value::Object(settings),
            &Value::from(attempt),
            &Value::from("timeout"),
        )
        .unwrap()
    };
    for (field, attempt, within, outside) in [
        (
            "retry_wait_1",
            1,
            [("s5", 5), ("s17", 17), ("h2", 7200)],
            [("s4", 4), ("s7201", 7201)],
        ),
        (
            "retry_wait_2",
            2,
            [("m15", 900), ("m17", 1020), ("h6", 21600)],
            [("m14", 840), ("m361", 21660)],
        ),
    ] {
        for (word, seconds) in within {
            assert_eq!(wait(field, attempt, word), seconds, "{field} {word}");
        }
        for (word, seconds) in outside {
            assert_ne!(wait(field, attempt, word), seconds, "{field} {word}");
        }
    }
}

#[test]
fn a_structured_retry_after_longer_than_a_day_still_sets_a_floor() {
    let mut payload = Map::new();
    payload.insert(Str::from("retryAfterSeconds"), Value::from(86401_i64));
    let mut info = Map::new();
    info.insert(Str::from("rateLimitExceeded"), Value::Object(payload));
    let info = Value::Object(info);
    let category = failures::classify(&info, &Value::Null);
    assert_eq!(category, "rate_limit_transient");
    assert_eq!(failures::retry_after(&info), Some(86401));
}

/// PROM-6: v0.6.26 took a number of either width, and docs/GUIDE.md says so now.
#[test]
fn a_policy_number_is_taken_in_either_width() {
    use car_policy::settings::managed;

    let mut place = Map::new();
    for name in ["DisableAutoResume", "MaxRecoveryAttempts"] {
        place.insert(
            Str::from(name),
            Value::Array(vec![Value::from(1_i64), Value::from(managed::REG_QWORD)]),
        );
    }
    let policy = managed::parse(&Value::Array(vec![Value::Object(place)]));
    assert_eq!(
        (policy.disable_auto_resume, policy.max_recovery_attempts),
        (true, Some(1))
    );
}

/// PROM-1's neighbours: every connection word and every spelling of the status; another status leaves the word's own
/// category, and a usage limit is not a retry: it waits for its reset.
#[test]
fn a_refused_sign_in_wins_over_any_retryable_word() {
    let says = |word: &str, key: &str, status: i64| {
        let mut payload = Map::new();
        payload.insert(Str::from(key), Value::from(status));
        let mut info = Map::new();
        info.insert(Str::from(word), Value::Object(payload));
        failures::classify(&Value::Object(info), &Value::Null).to_owned()
    };
    for word in [
        "httpConnectionFailed",
        "responseStreamConnectionFailed",
        "responseStreamDisconnected",
        "serverOverloaded",
        "internalServerError",
        "rateLimitExceeded",
    ] {
        for key in ["httpStatusCode", "http_status_code", "status"] {
            for status in [401, 403] {
                assert_eq!(
                    says(word, key, status),
                    "terminal_auth",
                    "{word} {key} {status}"
                );
            }
        }
    }
    // A bad request is never retried either (standard A14; the second bug hunt's H9 11).
    for status in [400, 422] {
        assert_eq!(
            says("httpConnectionFailed", "httpStatusCode", status),
            "terminal_invalid"
        );
    }
    for status in [404, 407, 500, 502, 503] {
        assert_eq!(
            says("httpConnectionFailed", "httpStatusCode", status),
            "network_transient"
        );
    }
    assert_eq!(
        says("usageLimitExceeded", "httpStatusCode", 403),
        "usage_limit"
    );
    assert_eq!(
        says("cyberPolicy", "httpStatusCode", 403),
        "terminal_policy"
    );
}

/// PROM-5's neighbours: the longest wait taken, and the numbers that are no wait.
#[test]
fn a_named_wait_is_taken_up_to_a_week_and_no_further() {
    let wait = |seconds: i64| failures::wait_seconds(&Value::from(seconds));
    for seconds in [1, 86400, 172_800, 604_800] {
        assert_eq!(wait(seconds), Some(seconds));
    }
    for seconds in [i64::MIN, -1, 0, 604_801, 86_400_000, i64::MAX] {
        assert_eq!(wait(seconds), None, "{seconds}");
    }
}

/// PROM-10's neighbours: a wait of the spacing says that a continuation went, and a wait of the day that five did, only
/// where they did, inside it; a launch that did not start, or was taken back, went nowhere.
#[test]
fn a_wait_says_a_continuation_went_only_where_one_did() {
    use car_policy::classify::gates::paced;

    let claimed = |submitted: Value, claimed: f64| {
        let mut row = Map::new();
        for (name, value) in [
            ("submitted_at", submitted),
            ("last_claim_at", Value::Float(claimed)),
        ] {
            row.insert(Str::from(name), value);
        }
        row
    };
    let (cooldown, cap) = ("thread_submission_cooldown", "daily_submission_cap");
    let went = claimed(Value::Float(1000.0), 1000.0);
    let stayed = claimed(Value::Null, 2000.0);
    let later = claimed(Value::Float(3000.0), 3000.0);
    for (rows, since, said, reason, words) in [
        (vec![went.clone()], 500.0, 1.0, cooldown, cooldown),
        (vec![went.clone()], 1000.0, 1.0, cooldown, "not_due"),
        (vec![stayed.clone()], 500.0, 1.0, cooldown, "not_due"),
        // One went and the launch after it did not start: inside the spacing the first is still what went.
        (
            vec![went.clone(), stayed.clone()],
            500.0,
            1.0,
            cooldown,
            cooldown,
        ),
        (
            vec![went.clone(), stayed.clone()],
            1500.0,
            1.0,
            cooldown,
            "not_due",
        ),
        (vec![went.clone(), later.clone()], 0.0, 2.0, cap, cap),
        (
            vec![stayed.clone(), later.clone()],
            0.0,
            2.0,
            cap,
            "not_due",
        ),
        (vec![went.clone(), later.clone()], 0.0, 3.0, cap, "not_due"),
        (vec![went, stayed, later], 0.0, 2.0, cap, cap),
    ] {
        assert_eq!(
            paced(&rows, since, said, reason),
            words,
            "{rows:?} {since} {said} {reason}"
        );
    }
}
