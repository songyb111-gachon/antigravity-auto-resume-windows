//! `localproof_diag`'s own tests (seat localproof): Diagnostics' rows over every input the store can hold.

use car_machine::json::Value;

use crate::engine::localproof::{LocalProof, MemoryFile};
use crate::measured::Table;
use crate::proof::key_of;
use crate::proof::{Outcome, Proofs, RECORDING, ROUTES, Route};
use crate::vocabulary::{Measurement, Verdict};
use car_adv_machine::jsonx::int;
use car_adv_policy::proof_view::diagnostics_field;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const OLDER: &str = "codex-cli 0.167.0-alpha.3.2";

fn memory() -> LocalProof {
    LocalProof::new(Box::new(MemoryFile::default()))
}

fn table(rows: &[(Measurement, Verdict, &str)]) -> Table {
    rows.iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

fn field_of(value: &Value, name: &str) -> Value {
    match value {
        Value::Object(map) => map.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn entries_of(value: &Value) -> Vec<Value> {
    match field_of(value, "capabilities").into_array() {
        Ok(entries) => entries,
        Err(other) => panic!("{other:?}"),
    }
}

fn every(_: &str) -> bool {
    true
}

/// keep_going: two verified, one unknown, one more verified on the engine in force; reset_credit: one contradicted on an
/// older engine only.
fn seen() -> Proofs {
    let proof = memory();
    for (at, outcome) in [
        Outcome::Verified,
        Outcome::Verified,
        Outcome::Unknown,
        Outcome::Verified,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(proof.record_outcome(Route::KeepGoingFullCount, ENGINE, outcome, T0 + at as f64));
    }
    assert!(proof.record_outcome(
        Route::ResetCreditAutoSpend,
        OLDER,
        Outcome::Contradicted,
        T0 + 10.0
    ));
    proof.proofs(T0 + 20.0)
}

#[test]
fn diagnostics_say_nothing_where_nothing_was_ever_seen() {
    assert_eq!(
        diagnostics_field(
            Some(ENGINE),
            &Table::new(),
            Some(&Proofs::default()),
            &every
        ),
        None
    );
    assert_eq!(
        diagnostics_field(None, &Table::new(), Some(&Proofs::default()), &every),
        None
    );
    // A capability set that offers none of the narrowed ones: nothing to name, even with records or no file to read.
    assert_eq!(
        diagnostics_field(Some(ENGINE), &Table::new(), Some(&seen()), &|_| false),
        None
    );
    assert_eq!(
        diagnostics_field(Some(ENGINE), &Table::new(), None, &|_| false),
        None
    );
}

#[test]
fn diagnostics_carry_one_entry_a_capability_with_the_engine_in_force_s_counts_alone() {
    let shown = diagnostics_field(Some(ENGINE), &Table::new(), Some(&seen()), &every).unwrap();
    assert_eq!(field_of(&shown, "engine"), Value::from(ENGINE));
    assert_eq!(field_of(&shown, "readable"), Value::Bool(true));
    let entries = entries_of(&shown);
    let capabilities: Vec<Value> = entries
        .iter()
        .map(|entry| field_of(entry, "capability"))
        .collect();
    // Every recording capability once, in ROUTES' order: not goal continuation (its tries are goaltries.json's card), not
    // the account switch or parallel workers (nothing records them).
    let wanted: Vec<Value> = ROUTES
        .iter()
        .filter(|def| RECORDING.contains(&def.route))
        .map(|def| Value::from(def.capability))
        .collect();
    assert_eq!(capabilities, wanted);
    let keep = entries
        .iter()
        .find(|entry| field_of(entry, "capability") == Value::from("keep_going"))
        .unwrap();
    assert_eq!(
        field_of(keep, "route"),
        Value::from("keep_going.full_count")
    );
    assert_eq!(field_of(keep, "measurement"), Value::from("mk"));
    assert_eq!(field_of(keep, "verified"), int(3));
    assert_eq!(field_of(keep, "contradicted"), int(0));
    assert_eq!(field_of(keep, "unknown"), int(1));
    assert_eq!(field_of(keep, "last"), Value::from("verified"));
    assert_eq!(field_of(keep, "last_at"), Value::Float(T0 + 3.0));
    assert_eq!(field_of(keep, "standing"), Value::from("unsettled"));
    // One verified since the unknown: K is three, so the full count is not yet open.
    assert_eq!(field_of(keep, "wide"), Value::Bool(false));
    assert_eq!(field_of(keep, "because"), Value::from("not_yet"));
    // reset_credit was contradicted on another engine only: none yet on this one, and its first spend here is the try.
    let credit = entries
        .iter()
        .find(|entry| field_of(entry, "capability") == Value::from("reset_credit"))
        .unwrap();
    for name in ["verified", "contradicted", "unknown"] {
        assert_eq!(field_of(credit, name), int(0), "{name}");
    }
    assert_eq!(field_of(credit, "last"), Value::Null);
    assert_eq!(field_of(credit, "last_at"), Value::Null);
    assert_eq!(field_of(credit, "because"), Value::from("untried"));
    // A self-checked capability says so whatever its counts.
    let queue = entries
        .iter()
        .find(|entry| field_of(entry, "capability") == Value::from("prompt_queue"))
        .unwrap();
    assert_eq!(field_of(queue, "because"), Value::from("self_checked"));
}

#[test]
fn diagnostics_read_the_table_as_the_statement_does() {
    let here = diagnostics_field(
        Some(ENGINE),
        &table(&[(Measurement::Mk, Verdict::Fail, ENGINE)]),
        Some(&seen()),
        &every,
    )
    .unwrap();
    let keep = entries_of(&here)
        .into_iter()
        .find(|entry| field_of(entry, "capability") == Value::from("keep_going"))
        .unwrap();
    assert_eq!(field_of(&keep, "standing"), Value::from("fail_here"));
    assert_eq!(field_of(&keep, "wide"), Value::Bool(false));
    assert_eq!(field_of(&keep, "because"), Value::from("failed_here"));
    assert_eq!(
        field_of(&keep, "verified"),
        int(3),
        "the counts are shown all the same"
    );
    let passed = diagnostics_field(
        Some(ENGINE),
        &table(&[(Measurement::Mk, Verdict::Pass, ENGINE)]),
        Some(&seen()),
        &every,
    )
    .unwrap();
    let keep = entries_of(&passed)
        .into_iter()
        .find(|entry| field_of(entry, "capability") == Value::from("keep_going"))
        .unwrap();
    assert_eq!(field_of(&keep, "because"), Value::from("measured"));
    assert_eq!(field_of(&keep, "wide"), Value::Bool(true));
}

#[test]
fn diagnostics_name_no_capability_the_registry_hides_and_no_goal_channel_without_its_record() {
    let shown = diagnostics_field(Some(ENGINE), &Table::new(), Some(&seen()), &|id| {
        id != "prompt_queue"
    })
    .unwrap();
    let names: Vec<Value> = entries_of(&shown)
        .iter()
        .map(|entry| field_of(entry, "capability"))
        .collect();
    assert!(!names.contains(&Value::from("prompt_queue")), "{names:?}");
    assert!(names.contains(&Value::from("keep_going")));
    assert!(!names.contains(&Value::from("goal_continuation")));
    // A record of the Goal channel on the engine in force (none is written today): then it has its entry.
    let proof = memory();
    proof.record_outcome(Route::GoalChannel, ENGINE, Outcome::Verified, T0);
    let shown =
        diagnostics_field(Some(ENGINE), &Table::new(), Some(&proof.proofs(T0)), &every).unwrap();
    assert!(
        entries_of(&shown)
            .iter()
            .any(|entry| field_of(entry, "capability") == Value::from("goal_continuation"))
    );
}

#[test]
fn diagnostics_say_an_unreadable_record_with_no_entries_and_an_unknown_engine_with_none_yet() {
    let shown = diagnostics_field(Some(ENGINE), &Table::new(), None, &every).unwrap();
    assert_eq!(field_of(&shown, "readable"), Value::Bool(false));
    assert!(entries_of(&shown).is_empty());
    let unknown = diagnostics_field(None, &Table::new(), Some(&seen()), &every).unwrap();
    assert_eq!(field_of(&unknown, "engine"), Value::Null);
    for entry in entries_of(&unknown) {
        assert_eq!(field_of(&entry, "verified"), int(0), "{entry:?}");
        assert_eq!(field_of(&entry, "last"), Value::Null, "{entry:?}");
    }
}

#[test]
fn diagnostics_keep_no_token_and_no_attempt() {
    let proof = memory();
    proof.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, T0);
    assert!(proof.begin(
        "conversation-0123 secret words",
        Route::ResetCreditAutoSpend,
        ENGINE,
        T0
    ));
    let shown =
        diagnostics_field(Some(ENGINE), &Table::new(), Some(&proof.proofs(T0)), &every).unwrap();
    let said = car_machine::json::to_string(&shown, &car_machine::json::Options::wire()).unwrap();
    assert!(!said.contains("conversation-0123"), "{said}");
    assert!(
        !said.contains(&key_of("conversation-0123 secret words")),
        "{said}"
    );
    assert!(!said.contains("pending"), "{said}");
}

/// Seat b6fix ("hide what cannot work"): the account switch (the Dashboard runs it; the watcher is the file's only writer)
/// and parallel workers (a self-checked stand) never write the file, so "none yet" of them would be false however often
/// they worked. Even where the file somehow holds a record of every route, only a recording route has an entry - and
/// the Goal channel, whose record is there.
#[test]
fn diagnostics_have_no_entry_for_a_route_nothing_records() {
    assert_eq!(
        RECORDING,
        &[
            Route::ResetCreditAutoSpend,
            Route::KeepGoingFullCount,
            Route::PromptQueueAfterTurn,
            Route::SubagentFollowUp,
            Route::AnalyticsPerDay,
        ]
    );
    for absent in [Route::AccountSwitchButton, Route::ParallelWorkers] {
        assert!(!RECORDING.contains(&absent), "{absent:?}");
    }
    let proof = memory();
    for def in ROUTES {
        assert!(proof.record_outcome(def.route, ENGINE, Outcome::Verified, T0));
    }
    let shown =
        diagnostics_field(Some(ENGINE), &Table::new(), Some(&proof.proofs(T0)), &every).unwrap();
    let routes: Vec<Value> = entries_of(&shown)
        .iter()
        .map(|entry| field_of(entry, "route"))
        .collect();
    let wanted: Vec<Value> = ROUTES
        .iter()
        .filter(|def| RECORDING.contains(&def.route) || def.route == Route::GoalChannel)
        .map(|def| Value::from(def.name))
        .collect();
    assert_eq!(routes, wanted);
    for capability in ["account_switch", "parallel_dispatch"] {
        assert!(
            !entries_of(&shown)
                .iter()
                .any(|entry| field_of(entry, "capability") == Value::from(capability)),
            "{capability}"
        );
    }
    // Where only non-recording capabilities are offered there is nothing to name: no card at all.
    let only = |id: &str| id == "account_switch" || id == "parallel_dispatch";
    assert_eq!(
        diagnostics_field(Some(ENGINE), &Table::new(), Some(&proof.proofs(T0)), &only),
        None
    );
}
