//! Seat rcnow (v0.6.27 beta.2; the maintainer's word of 2026-12-04, "다시 확인받기", DECISIONS.md "The narrowed-capability
//! questions asked again" Q-D): reset_credit's statement revision is 2 - its statement now says that on a Codex MR was not
//! measured on the app tries the automatic spend itself and verifies it - so a person who turned it on under revision 1 is
//! asked again: a stored row of revision 1 comes back `statement_changed` (off until the person says yes to the changed
//! card), one of revision 2 does not. Every other capability keeps the tag's revision. Only the product's registry
//! (`registry::product`, the one `product::options` runs) holds it: `definitions` and `shipped` stay the tag's, so every
//! world but the product's - the reference diffs' stand-ins - is v0.6.26's.
//!
//! Pure: no home, no state, no Codex. Run: `cargo test --locked -p car-adv --test rcnow_revision` (in src/advanced/rust).

use car_adv_codex::autocheck::Results;
use car_adv_machine::vocabulary::{Actor, ArmingState, OffReason};
use car_adv_policy::arming::{Standing, standing};
use car_adv_policy::measured::Table;
use car_adv_policy::registry;
use car_adv_policy::registry::BETA_REVISIONS;
use car_adv_policy::seam::ArmRow;
use car_machine::json::{Map, Value};

const ENGINE: &str = "0.170.0";

fn object(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    )
}

fn view(compat: &str) -> Value {
    let mut capabilities = Map::new();
    capabilities.insert(
        compat.into(),
        object(&[
            ("state", Value::from("COMPATIBLE")),
            ("reason", Value::from("local_checks_passed")),
        ]),
    );
    object(&[
        ("status", Value::from("ok")),
        (
            "engine",
            object(&[
                ("found", Value::Bool(true)),
                ("version", Value::from(ENGINE)),
            ]),
        ),
        ("capabilities", Value::Object(capabilities)),
    ])
}

fn row(revision: i64) -> ArmRow {
    ArmRow {
        state: ArmingState::Armed,
        since: Some(1_764_000_000.0),
        actor: Some(Actor::Dashboard),
        reason: None,
        statement_revision: Some(revision),
        engine_version: Some(ENGINE.to_owned()),
        warnings: Vec::new(),
        keep_on: false,
        send_again: false,
    }
}

#[test]
fn reset_credits_statement_is_revision_two_in_the_products_registry_only() {
    assert_eq!(BETA_REVISIONS, &[("reset_credit", 2)]);
    for installed in [false, true] {
        let product = registry::product(installed).expect("the product's registry");
        let shipped = registry::shipped(installed).expect("the shipped registry");
        assert_eq!(
            product.get("reset_credit").map(|each| each.revision),
            Some(2)
        );
        assert_eq!(
            shipped.get("reset_credit").map(|each| each.revision),
            Some(1),
            "the tag's"
        );
        for definition in &shipped {
            if definition.id != "reset_credit" {
                assert_eq!(
                    product.get(&definition.id).map(|each| each.revision),
                    Some(definition.revision),
                    "{} keeps the tag's revision",
                    definition.id
                );
            }
        }
        assert_eq!(product.len(), shipped.len());
    }
    let tag = registry::definitions()
        .into_iter()
        .find(|each| each.id == "reset_credit")
        .expect("reset_credit");
    assert_eq!(tag.revision, 1, "registry_gen stays the tag's");
}

#[test]
fn a_stored_row_of_revision_one_comes_back_statement_changed() {
    let product = registry::product(false).expect("the product's registry");
    let definition = product.get("reset_credit").expect("reset_credit").clone();
    let compat = definition.compat.clone().expect("usage_probe");
    let measured: Table = Table::new();
    let checked = Results::new();
    let policy = car_adv_policy::policy::none();
    let old: Standing = standing(
        &definition,
        Some(&row(1)),
        &policy,
        &view(&compat),
        &measured,
        &checked,
    );
    assert_eq!(old.change, Some(OffReason::StatementChanged), "{old:?}");
    assert_eq!(
        old.state,
        ArmingState::Off,
        "off until the person says yes again: {old:?}"
    );
    let new = standing(
        &definition,
        Some(&row(2)),
        &policy,
        &view(&compat),
        &measured,
        &checked,
    );
    assert_ne!(new.change, Some(OffReason::StatementChanged), "{new:?}");
}
