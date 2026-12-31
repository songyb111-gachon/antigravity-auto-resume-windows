//! The capabilities proved by the two read-only methods, independent of the dependency table.
use car_codex::{compat::standing::*, documented};
use car_machine::{
    json::{Map, Value},
    vocab_gen::compat_model::CHECKS,
};

#[test]
fn only_recorded_recovery_reads_can_replace_file_checks() {
    documented::set_on(true);
    for (history, queue, detection, reset, withdrawal) in [
        (PASS, PASS, COMPATIBLE, COMPATIBLE, COMPATIBLE),
        (FAIL, PASS, INCOMPATIBLE, INCOMPATIBLE, COMPATIBLE),
        (PASS, FAIL, COMPATIBLE, COMPATIBLE, INCOMPATIBLE),
        (FAIL, FAIL, INCOMPATIBLE, INCOMPATIBLE, INCOMPATIBLE),
        (UNAVAILABLE, UNAVAILABLE, UNKNOWN, UNKNOWN, UNKNOWN),
    ] {
        let mut checks: Map = CHECKS
            .iter()
            .map(|&k| (k.into(), Value::from(PASS)))
            .collect();
        for (key, value) in [
            ("history_schema", history),
            ("projection_table", history),
            ("queue_schema", queue),
            ("documented_history_read", PASS),
            ("documented_queue_read", PASS),
        ] {
            checks.insert(key.into(), Value::from(value));
        }
        let result = evaluate(&checks, &Value::Null, &[]);
        for (name, expected) in [
            ("usage_limit_detection", detection),
            ("usage_reset_hint", reset),
            ("queue_withdraw", withdrawal),
            ("recovery_turn_tracking", COMPATIBLE),
            ("projection_freshness", COMPATIBLE),
            ("outcome_observation", COMPATIBLE),
            ("transient_classification", COMPATIBLE),
        ] {
            let Value::Object(row) = &result[name] else {
                panic!("{name}")
            };
            assert_eq!(
                row["state"],
                Value::from(expected),
                "{name}: {history} {queue}"
            );
        }
    }
}
