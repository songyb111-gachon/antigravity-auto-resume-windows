use car_machine::json::{Map, Value};
use car_policy::classify::failures::{
    CATEGORIES, CodexFailure, FailureCategory, classify, classify_typed,
};

#[test]
fn typed_categories_are_the_vocabulary() {
    // The generated enum is in domain order; the legacy classifier exposes alphabetical order.
    let mut names: Vec<_> = FailureCategory::ALL
        .iter()
        .map(|category| category.as_str())
        .collect();
    names.sort_unstable();
    assert_eq!(names, CATEGORIES);
    for &category in FailureCategory::ALL {
        assert_eq!(FailureCategory::parse(category.as_str()), Some(category));
    }
}

#[test]
fn five_thousand_classifications_preserve_status_and_message_precedence() {
    for n in 0..5000 {
        let status = 350 + n % 300;
        let expected = match status {
            408 | 425 => FailureCategory::Timeout,
            429 => FailureCategory::RateLimitTransient,
            500..=599 => FailureCategory::Server5xx,
            401 | 403 => FailureCategory::TerminalAuth,
            400..=499 => FailureCategory::TerminalInvalid,
            _ => FailureCategory::Unknown,
        };
        let mut tagged = Map::new();
        tagged.insert("type".into(), Value::from("novelCodexError"));
        tagged.insert("httpStatusCode".into(), Value::from(status));
        let (info, expected) = match n % 5 {
            0 => (Value::Object(tagged), expected),
            1 => (Value::Null, FailureCategory::Timeout),
            2 => (
                Value::from("usageLimitExceeded"),
                FailureCategory::UsageLimit,
            ),
            3 => (
                Value::Array(vec![Value::from(status)]),
                FailureCategory::Unknown,
            ),
            _ => {
                let mut payload = Map::new();
                payload.insert("status".into(), Value::from(status));
                let mut info = Map::new();
                info.insert(
                    "responseTooManyFailedAttempts".into(),
                    Value::Object(payload),
                );
                (
                    Value::Object(info),
                    if status == 429 {
                        FailureCategory::RateLimitTransient
                    } else {
                        FailureCategory::TerminalFailure
                    },
                )
            }
        };
        let message = Value::from("deadline exceeded");
        let typed = classify_typed(&CodexFailure::decode(&info, &message));
        assert_eq!(typed, expected, "case {n}");
        assert_eq!(typed.as_str(), classify(&info, &message), "case {n}");
    }
}
