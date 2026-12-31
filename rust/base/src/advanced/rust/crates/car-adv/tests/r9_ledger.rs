//! Exercise the composition paths and the store paths with the same inputs.

use car_adv_machine::vocabulary::{HookOutcome, OverrideKind};
use car_adv_store::state::seam::hooks;
use car_machine::json::Value;
use rusqlite::Connection;

#[test]
fn one_freshness_rule_for_a_request_and_a_claim() {
    let kind = Value::from(OverrideKind::ForceOnce.as_str());
    let null = Value::Null;
    let check = |made: Value, used: Value, since: Value, now: f64, expected| {
        let row = car_adv_machine::jsonx::object([
            ("kind", kind.clone()),
            ("created_at", made.clone()),
            ("used_at", used.clone()),
        ]);
        assert_eq!(
            car_adv_store::state::freshness::fresh(&row, &since, now),
            expected
        );
        assert_eq!(
            car_adv_store::state::freshness::fresh_columns(&kind, &made, &used, &since, now),
            expected
        );
    };
    check(1_i64.into(), null.clone(), 1_i64.into(), 900.999, true);
    check(1_i64.into(), null.clone(), 1_i64.into(), 901.0, false);
    check(2_i64.into(), null.clone(), 1_i64.into(), 1.0, false);
    check(1_i64.into(), null.clone(), 2_i64.into(), 2.0, false);
    check(1_i64.into(), 0_i64.into(), 1_i64.into(), 1.0, false);
    check(Value::Bool(true), null.clone(), 1_i64.into(), 1.0, false);
    check(1_i64.into(), null, Value::Bool(true), 1.0, false);
}

#[test]
fn attached_claims_keep_their_bind_order_time_edges_and_faults() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "ATTACH ':memory:' AS proof;
        CREATE TABLE proof.hook_claims(interruption_id, outcome, at);
        CREATE TABLE proof.spend(capability, thread_id, at);",
    )
    .unwrap();
    let id = Value::from("item");
    let held = |now| car_adv_store::state::seam::hooks::held(&db, "proof", &id, now);
    assert!(!held(1.0).unwrap());
    db.execute(
        "INSERT INTO proof.hook_claims VALUES('item', ?, 1)",
        [HookOutcome::Blocked.as_str()],
    )
    .unwrap();
    assert!(!held(0.0).unwrap());
    assert!(held(900.999).unwrap());
    assert!(!held(901.0).unwrap());
    assert!(hooks::held(&db, "proof", &id, 1.0).unwrap());
    for (value, why) in [
        (
            "NULL",
            "unsupported operand type(s) for -: 'float' and 'NoneType'",
        ),
        ("'bad'", "unsupported operand type(s) for -"),
    ] {
        db.execute(&format!("UPDATE proof.hook_claims SET at={value}"), [])
            .unwrap();
        let error = held(1.0).unwrap_err();
        assert_eq!(error.class(), "TypeError");
        assert_eq!(error.message(), why);
        let shared = hooks::held(&db, "proof", &id, 1.0).unwrap_err();
        assert_eq!(shared.class(), error.class());
        assert_eq!(shared.message(), error.message());
    }
    db.execute(
        "INSERT INTO proof.spend VALUES(?, 'item', 1), (?, 'item', 2),
        (?, 'other', 3), ('other', 'item', 4)",
        [hooks::HOOK_CAPABILITY; 3],
    )
    .unwrap();
    assert_eq!(
        hooks::spent_on(&db, "proof", &id, 86401.0).unwrap(),
        (1, Value::from(2_i64))
    );
    assert_eq!(
        car_adv_store::state::seam::hooks::spent_on(&db, "proof", &id, 86401.0).unwrap(),
        (1, Value::from(2_i64))
    );
    assert_eq!(
        hooks::spent_on(&db, "proof", &id, 86402.0).unwrap(),
        (0, Value::Null)
    );
}

#[test]
fn a_borrowed_fault_set_can_change_its_own_replacement() {
    use car_adv_store::state::faults::{Faults, install_replaced};
    use std::sync::Arc;
    let faults = Arc::new(Faults::default());
    let owner = Arc::downgrade(&faults);
    install_replaced(Box::new(move |method, _| {
        owner.upgrade().unwrap().replace_call(method, false);
        Ok(Value::Null)
    }));
    let loan = &*faults;
    assert!(loan.replacement("move_to").is_none());
    faults.replace_call("move_to", true);
    assert!(loan.replacement("arming").is_none());
    let callback = loan.replacement("move_to").unwrap();
    assert_eq!(callback("move_to", vec![]).unwrap(), Value::Null);
    assert!(faults.replacement("move_to").is_none());
}
