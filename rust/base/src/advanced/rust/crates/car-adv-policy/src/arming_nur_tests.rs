//! Seat nur (a reproducing review of nu-a, nu-b and nu-c before beta.2): what NU9 (seat nu-b, `standing_beta` with
//! `Reacknowledge::Checked`) does with a capability on and NOT kept on when Codex is updated and the automatic check of
//! the new version did NOT come back clean for what that capability rests on.
//!
//! The maintainer's Q7 (DECISIONS.md "The no-upkeep plan's questions"): it stays on "when the automatic check finds nothing
//! tripping"; the main session's picks (DECISIONS.md "REVIEW-nu's findings", 2026-12-03): a check that FAILS on the new
//! version turns it off exactly as without the old confirmation (NUR-1, fixed); a check that cannot tell keeps it on with
//! the ENGINE_CHANGED notice and its UNMEASURED warning, and the words say so (NUR-4); a record with no readable word
//! could not tell (NUR-N3). Seat nufix turned nur's reproductions into these regression tests.

use super::*;
use crate::vocabulary::{AutoResult, Measurement};
use car_machine::json::Map;

const OLD: &str = "codex-cli 0.170.0";
const NEW: &str = "codex-cli 0.171.0";

fn object(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    )
}

fn definition() -> CapabilityDef {
    crate::registry::definitions()
        .into_iter()
        .find(|each| each.compat.is_some() && !rests_on_beta(each, false, false).is_empty())
        .expect("a capability with a compat id and measurements")
}

fn view(state: &str, reason: &str, definition: &CapabilityDef) -> Value {
    let mut capabilities = Map::new();
    if let Some(compat) = &definition.compat {
        capabilities.insert(
            compat.as_str().into(),
            object(&[
                ("state", Value::from(state)),
                ("reason", Value::from(reason)),
            ]),
        );
    }
    object(&[
        ("status", Value::from("ok")),
        (
            "engine",
            object(&[("found", Value::Bool(true)), ("version", Value::from(NEW))]),
        ),
        ("capabilities", Value::Object(capabilities)),
    ])
}

/// On, not kept on, acknowledged for the OLD version, with the warnings the person confirmed when turning it on there.
fn row(definition: &CapabilityDef, confirmed: Vec<ArmingWarning>) -> ArmRow {
    ArmRow {
        state: ArmingState::Armed,
        since: Some(1_790_000_000.0 - 3600.0),
        actor: Some(Actor::Dashboard),
        reason: None,
        statement_revision: Some(definition.revision),
        engine_version: Some(OLD.to_owned()),
        warnings: confirmed,
        keep_on: false,
        send_again: false,
    }
}

fn checked(
    definition: &CapabilityDef,
    view: &Value,
    table: &Table,
    results: &Results,
    row: &ArmRow,
) -> Standing {
    standing_beta(
        definition,
        Some(row),
        &crate::policy::none(),
        view,
        table,
        results,
        Reacknowledge::Checked,
    )
}

/// FINDING (BLOCKER for beta.2): a warning the person confirmed for the OLD Codex masks the same warning raised by the
/// NEW one. `standing_beta` trips only on `unconfirmed` warnings (`arming.rs` `standing_beta`, the `confirmed` filter
/// before TRIPPING), which was harmless in v0.6.26 because every version change turned a not-kept-on capability off;
/// with `Reacknowledge::Checked` it reaches the engine-change branch and stays ARMED although the automatic check of the
/// new version FAILED (or the new version's data says FAIL, or it failed here, or it is incompatible).
#[test]
fn a_warning_confirmed_for_the_old_codex_does_not_keep_it_on_when_the_new_one_trips_it() {
    let definition = definition();
    let measurement = rests_on_beta(&definition, false, false)[0];
    let gone: Results = [(measurement, AutoResult::Fail)].into_iter().collect();
    let failed: Table = [(measurement, (Verdict::Fail, NEW.to_owned()))]
        .into_iter()
        .collect();
    let compatible = view("COMPATIBLE", "local_checks_passed", &definition);
    type Case<'a> = (
        &'a str,
        Value,
        Table,
        Results,
        Vec<ArmingWarning>,
        OffReason,
    );
    let cases: Vec<Case> = vec![
        (
            "the automatic check of the new version found a call gone",
            compatible.clone(),
            Table::new(),
            gone,
            vec![ArmingWarning::AutoCheckFailed],
            OffReason::AutoCheckFailed,
        ),
        (
            "the new version's measurement failed",
            compatible.clone(),
            failed,
            Results::new(),
            vec![ArmingWarning::MeasurementFailed],
            OffReason::MeasurementFailed,
        ),
        (
            "it failed here on the new version",
            view("FAILED_HERE", "x", &definition),
            Table::new(),
            Results::new(),
            vec![ArmingWarning::FailedHere],
            OffReason::FailedHere,
        ),
        (
            "the new version is incompatible",
            view("INCOMPATIBLE", "x", &definition),
            Table::new(),
            Results::new(),
            vec![ArmingWarning::Incompatible],
            OffReason::Incompatible,
        ),
    ];
    let mut wrong = Vec::new();
    for (name, found, table, results, confirmed, reason) in cases {
        let row = row(&definition, confirmed.clone());
        let stood = checked(&definition, &found, &table, &results, &row);
        if stood.state == ArmingState::Armed {
            wrong.push(format!("{name}: {stood:?}"));
        }
        // Off exactly as with nothing confirmed: the same change, whatever the check's word (but v0.6.26's own).
        let mut unconfirmed = row.clone();
        unconfirmed.warnings = Vec::new();
        let none_confirmed = checked(&definition, &found, &table, &results, &unconfirmed);
        let off = Standing {
            state: ArmingState::Off,
            change: Some(reason),
            held: None,
            notice: None,
        };
        assert_eq!(none_confirmed, off, "{name}: nothing confirmed");
        for reack in [
            Reacknowledge::Pending,
            Reacknowledge::Checked,
            Reacknowledge::CouldNotTell,
        ] {
            let graded = if reack == Reacknowledge::CouldNotTell {
                Results::new()
            } else {
                results.clone()
            };
            if reack == Reacknowledge::CouldNotTell && confirmed == [ArmingWarning::AutoCheckFailed]
            {
                // A record that could not tell holds no FAIL: nothing of the new version trips; on, with the notice.
                continue;
            }
            assert_eq!(
                standing_beta(
                    &definition,
                    Some(&row),
                    &crate::policy::none(),
                    &found,
                    &table,
                    &graded,
                    reack,
                ),
                off,
                "{name} {reack:?}"
            );
        }
        // The tag's answer is untouched: v0.6.26 turns it off as a changed version.
        assert_eq!(
            standing(
                &definition,
                Some(&row),
                &crate::policy::none(),
                &found,
                &table,
                &results
            )
            .change,
            Some(OffReason::EngineChanged),
            "{name}: v0.6.26"
        );
    }
    assert!(
        wrong.is_empty(),
        "stays ON on the new Codex although what it rests on tripped there:\n{}",
        wrong.join("\n")
    );
}

/// NUR-4 (decided: the rule stays, the words change): `reacknowledgement` answers `Checked` for the whole installation
/// once the record of the new version holds a readable result, and a capability whose own measurements the check could
/// not grade (`AutoResult::Unknown`) or did not grade at all STAYS ON, with the ENGINE_CHANGED notice and its UNMEASURED
/// warning - and `page.confirm.version` says so in every language (`nub_upkeep`'s words test).
#[test]
fn a_check_that_could_not_tell_for_what_it_rests_on_keeps_it_on_with_the_notice_and_unmeasured() {
    let definition = definition();
    let rests = rests_on_beta(&definition, false, false);
    let compatible = view("COMPATIBLE", "local_checks_passed", &definition);
    let unknown: Results = rests
        .iter()
        .map(|each| (*each, AutoResult::Unknown))
        .collect();
    // A result for some other measurement only: the record is "this version with results" (Checked).
    let other = Measurement::ALL
        .iter()
        .copied()
        .find(|each| !rests.contains(each))
        .expect("a measurement the capability does not rest on");
    let elsewhere: Results = [(other, AutoResult::Pass)].into_iter().collect();
    let row = row(&definition, Vec::new());
    for (name, results) in [
        ("graded unknown (could not tell)", unknown),
        ("not graded at all", elsewhere),
    ] {
        assert_eq!(
            checked(&definition, &compatible, &Table::new(), &results, &row),
            Standing {
                state: ArmingState::Armed,
                change: None,
                held: None,
                notice: Some(OffReason::EngineChanged),
            },
            "{name}"
        );
        assert!(
            warnings_for(&definition, &compatible, &Table::new(), false, &results)
                .contains(&ArmingWarning::Unmeasured),
            "{name}: the page shows UNMEASURED beside the notice"
        );
    }
}

/// NUR-N3 (decided): a record of the new version whose results hold no word the product reads (a damaged or a newer
/// file, or none at all) could not tell - never `Checked`; it keeps a capability on as a check that could not tell does,
/// with every measurement counted unchecked (UNMEASURED), never as a pass.
#[test]
fn a_record_whose_results_say_nothing_readable_is_not_a_check() {
    let record = object(&[
        ("format", Value::from(crate::assessment::FORMAT)),
        ("revision", Value::from(crate::assessment::REVISION)),
        ("key", Value::Array(vec![Value::from("digest")])),
        ("tries", Value::from(1_i64)),
        ("tried_at", Value::Float(1_790_000_000.0 - 60.0)),
        ("engine", Value::from(NEW)),
        ("checked_at", Value::Float(1_790_000_000.0 - 30.0)),
        (
            "results",
            object(&[("no-such-measurement", Value::from("garbled"))]),
        ),
        ("gone", Value::Object(Map::new())),
    ]);
    let reack = reacknowledgement(Some(&record), Some(NEW), 1_790_000_000.0);
    assert_ne!(reack, Reacknowledge::Checked);
    assert_eq!(reack, Reacknowledge::CouldNotTell);
    let mut empty = record.clone();
    if let Value::Object(fields) = &mut empty {
        fields.insert("results".into(), Value::Object(Map::new()));
    }
    assert_eq!(
        reacknowledgement(Some(&empty), Some(NEW), 1_790_000_000.0),
        Reacknowledge::CouldNotTell,
        "graded nothing"
    );
    // It trips as any check would where the data in force says FAIL (the person's old confirmation aside), and otherwise
    // stays on with the notice and nothing graded: UNMEASURED.
    let definition = definition();
    let rests = rests_on_beta(&definition, false, false);
    let compatible = view("COMPATIBLE", "local_checks_passed", &definition);
    let failed: Table = [(rests[0], (Verdict::Fail, NEW.to_owned()))]
        .into_iter()
        .collect();
    let confirmed = row(&definition, vec![ArmingWarning::MeasurementFailed]);
    let found = standing_beta(
        &definition,
        Some(&confirmed),
        &crate::policy::none(),
        &compatible,
        &failed,
        &Results::new(),
        reack,
    );
    assert_eq!(
        found.change,
        Some(OffReason::MeasurementFailed),
        "{found:?}"
    );
    let on = standing_beta(
        &definition,
        Some(&row(&definition, Vec::new())),
        &crate::policy::none(),
        &compatible,
        &Table::new(),
        &Results::new(),
        reack,
    );
    assert_eq!(
        on,
        Standing {
            state: ArmingState::Armed,
            change: None,
            held: None,
            notice: Some(OffReason::EngineChanged),
        }
    );
    assert!(
        warnings_for(
            &definition,
            &compatible,
            &Table::new(),
            false,
            &Results::new()
        )
        .contains(&ArmingWarning::Unmeasured)
    );
}
