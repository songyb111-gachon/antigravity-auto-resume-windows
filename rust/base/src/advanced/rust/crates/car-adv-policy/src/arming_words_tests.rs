//! O1's words (seat auditleft): a statement's "measurement failed" warning says when only expired data keeps the fail.
use super::*;

fn locales() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
}

fn statement_of(definition: &CapabilityDef, catalogs: &Catalogs) -> car_machine::json::Map {
    match catalogs
        .statement(definition, Some("ko"), &[ArmingWarning::MeasurementFailed])
        .unwrap()
        .into_object()
    {
        Ok(map) => map,
        Err(other) => panic!("{other:?}"),
    }
}

fn item_text(statement: &car_machine::json::Map) -> Value {
    let Some(Value::Object(warnings)) = statement.get("warnings") else {
        panic!("no warnings");
    };
    let Some(Value::Array(items)) = warnings.get("items") else {
        panic!("no items");
    };
    match &items[0] {
        Value::Object(item) => item.get("text").cloned().unwrap_or(Value::Null),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_fail_only_expired_data_keeps_is_said_in_its_own_words_and_any_other_fail_as_before() {
    let catalogs = Catalogs::new(locales(), Box::new(|| "ko".to_owned()));
    let definition = crate::registry::definitions()
        .into_iter()
        .find(|definition| rests_on(definition, true).len() >= 2)
        .expect("a capability resting on two measurements");
    let rests = rests_on(&definition, true);
    let said = catalogs
        .text(EXPIRED_FAIL_KEY, Some("ko"), &[])
        .unwrap()
        .expect("the Korean words");
    let plain = catalogs
        .text("warning.measurement_failed", Some("ko"), &[])
        .unwrap()
        .unwrap();
    assert_ne!(said, plain);
    assert!(said.contains("기한이 지났"), "{said}");
    let mut failing = Table::new();
    for measurement in &rests {
        failing.insert(*measurement, (Verdict::Fail, "codex-cli 0.1.0".to_owned()));
    }
    // Every fail only the expired data keeps: its words.
    let mut statement = statement_of(&definition, &catalogs);
    assert_eq!(item_text(&statement), text(&plain));
    assert!(say_expired_fails(
        &mut statement,
        &definition,
        &failing,
        &rests,
        &said
    ));
    assert_eq!(item_text(&statement), text(&said));
    // One fail the data in force (or this build) says: as before.
    let mut statement = statement_of(&definition, &catalogs);
    assert!(!say_expired_fails(
        &mut statement,
        &definition,
        &failing,
        &rests[1..],
        &said
    ));
    assert_eq!(item_text(&statement), text(&plain));
    // Nothing lapsed, or nothing failing: as before.
    let mut statement = statement_of(&definition, &catalogs);
    assert!(!say_expired_fails(
        &mut statement,
        &definition,
        &failing,
        &[],
        &said
    ));
    assert!(!say_expired_fails(
        &mut statement,
        &definition,
        &Table::new(),
        &rests,
        &said
    ));
    assert_eq!(item_text(&statement), text(&plain));
}
