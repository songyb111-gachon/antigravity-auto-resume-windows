//! v0.6.27 beta.2, seat nu-b (NO-UPKEEP-PLAN NU9; DECISIONS.md "The no-upkeep plan's questions" Q7): a capability on and
//! not kept on stays on across a Codex update, with the ENGINE_CHANGED notice, when the automatic check ran on the new
//! version and nothing that trips holds; it is held (nothing written) while that check is still to come, and turns off as
//! in v0.6.26 where the check could not be made. `Reacknowledge::Off` is v0.6.26's `standing` exactly. (Seat nufix:
//! a record of this version with no readable word is `CouldNotTell` - on with the notice, as REVIEW-nu NUR-N3 decided.)

use super::*;
use crate::vocabulary::{AutoResult, Measurement};
use car_machine::json::Map;

const OLD: &str = "codex-cli 0.170.0";
const NEW: &str = "codex-cli 0.171.0";
const NOW: f64 = 1_790_000_000.0;
const REACKS: [Reacknowledge; 4] = [
    Reacknowledge::Off,
    Reacknowledge::Pending,
    Reacknowledge::Checked,
    Reacknowledge::CouldNotTell,
];

fn object(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).into(), value.clone()))
            .collect(),
    )
}

/// A shipped capability with a compatibility id and measurements its route rests on.
fn definition() -> CapabilityDef {
    crate::registry::definitions()
        .into_iter()
        .find(|each| each.compat.is_some() && !rests_on_beta(each, false, false).is_empty())
        .expect("a capability with a compat id and measurements")
}

fn view(engine: Option<&str>, compat_state: &str, definition: &CapabilityDef) -> Value {
    let engine = match engine {
        Some(version) => object(&[
            ("found", Value::Bool(true)),
            ("version", Value::from(version)),
        ]),
        None => object(&[("found", Value::Bool(false))]),
    };
    let mut capabilities = Map::new();
    if let Some(compat) = &definition.compat {
        capabilities.insert(
            compat.as_str().into(),
            object(&[
                ("state", Value::from(compat_state)),
                ("reason", Value::from("local_checks_passed")),
            ]),
        );
    }
    object(&[
        ("status", Value::from("ok")),
        ("engine", engine),
        ("capabilities", Value::Object(capabilities)),
    ])
}

/// Every measurement the route rests on passed on `on`.
fn passed(definition: &CapabilityDef, on: &str) -> Table {
    rests_on_beta(definition, false, false)
        .into_iter()
        .map(|measurement| (measurement, (Verdict::Pass, on.to_owned())))
        .collect()
}

fn row(definition: &CapabilityDef, keep_on: bool, acknowledged: Option<&str>) -> ArmRow {
    ArmRow {
        state: ArmingState::Armed,
        since: Some(NOW - 3600.0),
        actor: Some(Actor::Dashboard),
        reason: None,
        statement_revision: Some(definition.revision),
        engine_version: acknowledged.map(str::to_owned),
        warnings: Vec::new(),
        keep_on,
        send_again: false,
    }
}

fn record(engine: Value, results: &[(&str, &str)], tried_at: f64, revision: i64) -> Value {
    object(&[
        ("format", Value::from(crate::assessment::FORMAT)),
        ("revision", Value::from(revision)),
        ("key", Value::Array(vec![Value::from("digest")])),
        ("tries", Value::from(1_i64)),
        ("tried_at", Value::Float(tried_at)),
        ("engine", engine),
        ("checked_at", Value::Null),
        (
            "results",
            object(
                &results
                    .iter()
                    .map(|(name, word)| (*name, Value::from(*word)))
                    .collect::<Vec<_>>(),
            ),
        ),
        ("gone", Value::Object(Map::new())),
    ])
}

#[test]
fn the_automatic_checks_record_says_pending_checked_or_off() {
    let rev = crate::assessment::REVISION;
    let at = |seconds: f64| NOW - seconds;
    let cases: Vec<(&str, Option<Value>, Option<&str>, Reacknowledge)> = vec![
        ("no record yet", None, Some(NEW), Reacknowledge::Pending),
        (
            "not an object",
            Some(Value::from("x")),
            Some(NEW),
            Reacknowledge::Pending,
        ),
        (
            "another revision",
            Some(record(
                Value::from(NEW),
                &[("m1", "pass")],
                at(9.0),
                rev + 1,
            )),
            Some(NEW),
            Reacknowledge::Pending,
        ),
        (
            "the last check was of the old version",
            Some(record(
                Value::from(OLD),
                &[("m1", "pass")],
                at(9_999.0),
                rev,
            )),
            Some(NEW),
            Reacknowledge::Pending,
        ),
        (
            "checked on this version",
            Some(record(
                Value::from(NEW),
                &[("m1", "pass")],
                at(9_999.0),
                rev,
            )),
            Some(NEW),
            Reacknowledge::Checked,
        ),
        (
            "checked on this version, a fail recorded (warnings decide)",
            Some(record(
                Value::from(NEW),
                &[("m1", "fail")],
                at(9_999.0),
                rev,
            )),
            Some(NEW),
            Reacknowledge::Checked,
        ),
        (
            "this version graded nothing (seat nufix: could not tell)",
            Some(record(Value::from(NEW), &[], at(9_999.0), rev)),
            Some(NEW),
            Reacknowledge::CouldNotTell,
        ),
        (
            "an attempt running",
            Some(record(Value::Null, &[], at(30.0), rev)),
            Some(NEW),
            Reacknowledge::Pending,
        ),
        (
            "an attempt at the edge",
            Some(record(
                Value::Null,
                &[],
                at(crate::assessment::AT_MOST_EVERY),
                rev,
            )),
            Some(NEW),
            Reacknowledge::Off,
        ),
        (
            "an attempt that failed long ago",
            Some(record(Value::Null, &[], at(7_200.0), rev)),
            Some(NEW),
            Reacknowledge::Off,
        ),
        (
            "an attempt from the future",
            Some(record(Value::Null, &[], NOW + 60.0, rev)),
            Some(NEW),
            Reacknowledge::Off,
        ),
        (
            "Codex unknown",
            Some(record(Value::from(NEW), &[("m1", "pass")], at(9.0), rev)),
            None,
            Reacknowledge::Off,
        ),
    ];
    for (name, found, engine, wanted) in cases {
        assert_eq!(
            reacknowledgement(found.as_ref(), engine, NOW),
            wanted,
            "{name}"
        );
    }
}

#[test]
fn off_is_v0626s_standing_for_every_input_here() {
    let definition = definition();
    let policies = [policy_none(), shadow_policy()];
    for keep_on in [false, true] {
        for acknowledged in [Some(OLD), Some(NEW), None] {
            for engine in [Some(NEW), None] {
                for state in ["COMPATIBLE", "INCOMPATIBLE", "UNKNOWN"] {
                    for policy in &policies {
                        let found = view(engine, state, &definition);
                        let row = row(&definition, keep_on, acknowledged);
                        let checked = Results::new();
                        let table = passed(&definition, NEW);
                        assert_eq!(
                            standing_beta(
                                &definition,
                                Some(&row),
                                policy,
                                &found,
                                &table,
                                &checked,
                                Reacknowledge::Off
                            ),
                            standing(&definition, Some(&row), policy, &found, &table, &checked)
                        );
                    }
                }
            }
        }
    }
}

fn policy_none() -> Policy {
    crate::policy::none()
}

fn shadow_policy() -> Policy {
    Policy {
        forbid: false,
        force_shadow: true,
        allowed: None,
    }
}

fn stand(
    reack: Reacknowledge,
    row: &ArmRow,
    view: &Value,
    table: &Table,
    checked: &Results,
) -> Standing {
    standing_beta(
        &definition(),
        Some(row),
        &policy_none(),
        view,
        table,
        checked,
        reack,
    )
}

#[test]
fn a_new_version_checked_clean_keeps_it_on_with_the_notice() {
    let definition = definition();
    let found = view(Some(NEW), "COMPATIBLE", &definition);
    let table = passed(&definition, NEW);
    let row = row(&definition, false, Some(OLD));
    let checked = Results::new();
    assert_eq!(
        stand(Reacknowledge::Off, &row, &found, &table, &checked),
        Standing {
            state: ArmingState::Off,
            change: Some(OffReason::EngineChanged),
            held: None,
            notice: None
        },
        "v0.6.26"
    );
    assert_eq!(
        stand(Reacknowledge::Pending, &row, &found, &table, &checked),
        Standing {
            state: ArmingState::Off,
            change: None,
            held: Some(ArmingWarning::CompatUnknown),
            notice: None
        },
        "held while the check is to come, nothing written"
    );
    assert_eq!(
        stand(Reacknowledge::Checked, &row, &found, &table, &checked),
        Standing {
            state: ArmingState::Armed,
            change: None,
            held: None,
            notice: Some(OffReason::EngineChanged)
        },
        "on, with the kept-on notice"
    );
}

#[test]
fn a_tripping_warning_still_turns_it_off_whatever_the_check_says() {
    let definition = definition();
    let table = passed(&definition, NEW);
    let row = row(&definition, false, Some(OLD));
    let measurement = rests_on_beta(&definition, false, false)[0];
    let gone: Results = [(measurement, AutoResult::Fail)].into_iter().collect();
    let failed: Table = [(measurement, (Verdict::Fail, OLD.to_owned()))]
        .into_iter()
        .collect();
    let mut changed = row.clone();
    changed.statement_revision = Some(definition.revision - 1);
    let cases: Vec<(&str, Value, Table, Results, ArmRow, OffReason)> = vec![
        (
            "incompatible data",
            view(Some(NEW), "INCOMPATIBLE", &definition),
            table.clone(),
            Results::new(),
            row.clone(),
            OffReason::Incompatible,
        ),
        (
            "failed here",
            view(Some(NEW), "FAILED_HERE", &definition),
            table.clone(),
            Results::new(),
            row.clone(),
            OffReason::FailedHere,
        ),
        (
            "the automatic check found a call gone",
            view(Some(NEW), "COMPATIBLE", &definition),
            Table::new(),
            gone,
            row.clone(),
            OffReason::AutoCheckFailed,
        ),
        (
            "a failed measurement",
            view(Some(NEW), "COMPATIBLE", &definition),
            failed,
            Results::new(),
            row.clone(),
            OffReason::MeasurementFailed,
        ),
        (
            "a changed statement",
            view(Some(NEW), "COMPATIBLE", &definition),
            table.clone(),
            Results::new(),
            changed,
            OffReason::StatementChanged,
        ),
    ];
    for (name, found, table, checked, row, reason) in cases {
        for reack in REACKS {
            assert_eq!(
                stand(reack, &row, &found, &table, &checked),
                Standing {
                    state: ArmingState::Off,
                    change: Some(reason),
                    held: None,
                    notice: None
                },
                "{name} {reack:?}"
            );
        }
    }
    // Unknown compatibility of an armed one still holds it back, as v0.6.26.
    let unknown = view(Some(NEW), "UNKNOWN", &definition);
    assert_eq!(
        stand(
            Reacknowledge::Checked,
            &row,
            &unknown,
            &table,
            &Results::new()
        )
        .held,
        Some(ArmingWarning::CompatUnknown)
    );
}

#[test]
fn kept_on_the_same_version_an_unknown_version_and_a_watched_one_are_untouched() {
    let definition = definition();
    let table = passed(&definition, NEW);
    let found = view(Some(NEW), "COMPATIBLE", &definition);
    let mut watched = row(&definition, false, Some(OLD));
    watched.state = ArmingState::Shadow;
    let rows = [
        row(&definition, true, Some(OLD)),
        row(&definition, false, Some(NEW)),
        watched,
    ];
    for row in &rows {
        let tag = stand(Reacknowledge::Off, row, &found, &table, &Results::new());
        for reack in REACKS {
            assert_eq!(
                stand(reack, row, &found, &table, &Results::new()),
                tag,
                "{reack:?}"
            );
        }
    }
    let unknown = view(None, "COMPATIBLE", &definition);
    let row = row(&definition, false, Some(OLD));
    for reack in REACKS {
        assert_eq!(
            stand(reack, &row, &unknown, &table, &Results::new()).held,
            Some(ArmingWarning::EngineUnknown)
        );
    }
    // The measurement words the tests lean on exist.
    assert!(!rests_on_beta(&definition, false, false).contains(&Measurement::Mauto));
}
