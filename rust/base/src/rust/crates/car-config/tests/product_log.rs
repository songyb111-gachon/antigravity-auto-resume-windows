use car_config::logbook::{Clock, render, skipped};
use car_machine::json::Value;

struct Utc;
impl Clock for Utc {
    fn now(&self) -> f64 {
        0.0
    }
    fn utc_offset(&self, _: i64) -> Option<i32> {
        Some(0)
    }
}

#[test]
fn product_log_words() {
    let table = car_config::names::THIS
        .entries()
        .find(|(k, _)| *k == "log_words")
        .map(|(_, path)| car_machine::json::from_slice(&std::fs::read(path).unwrap()).unwrap());
    let expected = |key: &str, default: &str| match &table {
        Some(Value::Object(map)) => map
            .get(key)
            .and_then(car_machine::pyval::text)
            .unwrap_or(default)
            .to_owned(),
        _ => default.to_owned(),
    };
    let null = Value::Null;
    for (code, reason, default) in [
        (
            "detection_unavailable_no_submission",
            None,
            "Codex local state unavailable; detection skipped, no submission",
        ),
        (
            "detection_unavailable_recorded_only",
            None,
            "New interruptions could not be detected. Recorded recoveries are still checked.",
        ),
        (
            "waiting_for_app",
            Some("desktop_app_unavailable"),
            "ChatGPT app or its Codex server not running; waiting",
        ),
        (
            "queue_receipt_exit_nonzero",
            None,
            "Codex queue exited without a confirmed receipt (exit code {detail}); delivery unknown, held for reconciliation",
        ),
        ("queued", None, "queued; awaiting delivery receipt"),
    ] {
        let key = reason.map_or_else(|| code.to_owned(), |why| format!("{code}/{why}"));
        let actual = render(
            &null,
            &Value::from(code),
            &reason.map_or(Value::Null, Value::from),
            &Value::from(7),
            &Utc,
        )
        .unwrap();
        assert_eq!(actual, expected(&key, default).replace("{detail}", "7"));
    }
    let words = expected(
        "not_taken_up/unknown_conversation",
        "Codex knows no conversation by its id",
    );
    assert_eq!(
        skipped(&null, &null, &null, &null).unwrap(),
        format!("failed turn ? not taken up (unknown_conversation): {words}")
    );
    // The reasons only this product gives.
    for reason in car_machine::domain::skips::extra() {
        let words = expected(&format!("not_taken_up/{reason}"), "unspecified");
        assert_eq!(
            skipped(&null, &null, &Value::from(reason), &null).unwrap(),
            format!("failed turn ? not taken up ({reason}): {words}")
        );
    }
}
