use car_engine::impossible::{Judge, usage_reason};
use car_machine::domain::public;
use car_machine::json::{Map, Value, from_str};
use std::collections::BTreeMap;

#[test]
fn product_contract_probe_uses_its_own_failure_names() {
    if include!("../../car-brand/src/product.in").id != "antigravity" {
        return;
    }
    let foreign = from_str(r#"{"account/rateLimits/read":["protocol_timeout",1]}"#).unwrap();
    for (reason, word) in [
        ("agy_output_unreadable", "usage_probe_broken_answer"),
        ("pool_absent", "usage_probe_broken_answer"),
        ("no_binding_bucket", "usage_probe_broken_answer"),
        ("agy_timeout", "usage_probe_broken_start"),
        ("agy_missing", "usage_unknown"),
        ("agy_failed", "usage_unknown"),
        ("agy_reading_pending", "usage_unknown"),
        ("usage_snapshot_unknown", "usage_unknown"),
        ("usage_probe_unavailable", "usage_unknown"),
    ] {
        let limits = Value::Object(Map::from([("reason".into(), Value::from(reason))]));
        assert_eq!(usage_reason(&limits, &foreign), word, "{reason}");
    }
}

#[test]
fn product_contract_relay_evidence_survives_the_judge_and_note() {
    let product = include!("../../car-brand/src/product.in");
    let mut judge = Judge::new();
    let facts = BTreeMap::from([("relay_refuses", Some(true))]);
    for minute in 0..=10 {
        judge.look(60. * minute as f64, true, &facts);
    }
    assert_eq!(judge.word(599.), None);
    let word = Value::from("recovery_blocked:relay_refuses");
    let null = &Value::Null;
    let note = public::self_check_note(&Value::from(1), &word, null, null, null).unwrap();
    let view = Value::Object(Map::from([("self_check".into(), note.clone())]));
    for read in [
        car_policy::settings::selfcheck::self_check,
        car_policy::classify::selfcheck::self_check,
    ] {
        let parsed = read(&note, &Value::from(1)).unwrap();
        let read_back = Value::Object(Map::from([("self_check".into(), parsed)]));
        assert_eq!(public::blocked(&read_back), public::blocked(&view));
    }
    if product.id == "antigravity" {
        assert_eq!(
            judge.word(600.).as_deref(),
            Some("recovery_blocked:relay_refuses")
        );
        assert_eq!(public::blocked(&view), word);
    } else {
        assert_eq!(judge.word(600.), None);
        assert_eq!(public::blocked(&view), Value::Null);
    }
    judge.look(660., true, &BTreeMap::new());
    assert_eq!(judge.word(660.), None);
}

#[test]
fn product_contract_refusal_needs_a_wait_and_the_current_generation() {
    use car_engine::impossible::relay_facts;
    use std::collections::BTreeSet;
    if include!("../../car-brand/src/product.in").id != "antigravity" {
        return;
    }
    for wait in ["queue_process_not_started", "thread_submission_cooldown"] {
        let reasons = BTreeSet::from([wait.to_owned(), "usage_probe_broken_start".into()]);
        let facts = |outcome, matches| relay_facts(&reasons, outcome, matches);
        let broken = Some("refused:format");
        assert_eq!(facts(broken, Some(true))["relay_refuses"], Some(true));
        assert_eq!(facts(broken, Some(false))["relay_refuses"], Some(false));
        assert_eq!(facts(broken, None)["relay_refuses"], None);
        assert_eq!(facts(None, Some(true))["relay_refuses"], None);
        assert_eq!(
            facts(Some("refused:consent"), Some(true))["relay_refuses"],
            Some(false)
        );
        assert_eq!(facts(None, None)["usage_protocol"], Some(true));
    }
    assert_eq!(
        relay_facts(&BTreeSet::new(), Some("refused:format"), Some(true))["relay_refuses"],
        Some(false)
    );
}
