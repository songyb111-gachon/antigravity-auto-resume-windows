//! The statement and diagnostics views of local evidence. Neither opens the store.

use car_machine::json::Value;

use crate::jsonx::{int, maybe_text, object, text};
use crate::measured::Table;
use crate::proof::{
    Gate, Outcome, Proofs, RECORDING, ROUTES, Record, Route, RouteDef, decide, standing,
};

// ------------------------------------------------------------------------------------------------- the statement field

/// Whether [`statement_field`] has anything to show for `capability` on `engine`, asked before anything else is read: a
/// capability with a route here, and the evidence unreadable or holding a record of one of its routes on `engine`.
pub fn shows(capability: &str, engine: Option<&str>, proofs: Option<&Proofs>) -> bool {
    let routes = Route::of(capability);
    if routes.is_empty() {
        return false;
    }
    let Some(proofs) = proofs else {
        return true;
    };
    engine.is_some_and(|engine| {
        routes
            .iter()
            .any(|route| proofs.record(*route, engine).is_some())
    })
}

/// The statement's `local` field for `capability` (NARROW-TRY-DESIGN section 3: "a `local` block per capability under
/// the check line"): None where the capability has no route here, or the evidence holds no record of any of its routes on
/// `engine` and is readable - so a statement where nothing was ever seen is v0.6.26's, key for key. Otherwise
/// `{"engine", "readable", "routes": [{"route", "measurement", "standing", "wide", "because", "needed", "verified",
/// "contradicted", "unknown", "streak", "last", "last_at"}]}`. `proofs` None: the file is there but unreadable.
/// Content-free: an engine's version, route names, counts, words and a time.
pub fn statement_field(
    capability: &str,
    engine: Option<&str>,
    table: &Table,
    proofs: Option<&Proofs>,
) -> Option<Value> {
    if !shows(capability, engine, proofs) {
        return None;
    }
    let routes = Route::of(capability);
    let readable = proofs.is_some();
    let record_of = |route: Route| {
        engine.and_then(|engine| proofs.and_then(|proofs| proofs.record(route, engine)))
    };
    let shown: Vec<Value> = routes
        .iter()
        .map(|route| {
            let def = route.def();
            let standing = standing(def.measurement, engine, table);
            let record = record_of(*route);
            let decision = decide(*route, standing, engine, record, readable);
            let needed = match def.gate {
                Gate::Evidence { k } => int(i64::from(k)),
                Gate::Tried => int(1),
                Gate::SelfChecked => Value::Null,
            };
            let count = |pick: fn(&Record) -> i64| int(record.map_or(0, pick));
            object([
                ("route", text(def.name)),
                ("measurement", text(def.measurement.as_str())),
                ("standing", text(standing.as_str())),
                ("wide", Value::Bool(decision.wide)),
                ("because", text(decision.because.as_str())),
                ("needed", needed),
                ("verified", count(|record| record.verified)),
                ("contradicted", count(|record| record.contradicted)),
                ("unknown", count(|record| record.unknown)),
                ("streak", count(|record| record.streak)),
                (
                    "last",
                    maybe_text(record.and_then(|record| record.last.map(Outcome::as_str))),
                ),
                (
                    "last_at",
                    record
                        .and_then(|record| record.last_at)
                        .map_or(Value::Null, Value::Float),
                ),
            ])
        })
        .collect();
    Some(object([
        ("engine", maybe_text(engine)),
        ("readable", Value::Bool(readable)),
        ("routes", Value::Array(shown)),
    ]))
}

/// Diagnostics' `local_proof` (v0.6.27 beta.6, seat localproof; NARROW-TRY-DESIGN section 3: "Diagnostics: one
/// `local_proof` row per capability; the export carries the counts"): what this PC proved of each narrowed capability on
/// the Codex in force, as the status carries it to the Dashboard's Diagnostics page and the export carries it to a
/// report - `{"engine", "readable", "capabilities": [{"capability", "route", "measurement", "standing", "wide", "because",
/// "verified", "contradicted", "unknown", "last", "last_at"}]}`, one entry per recording capability in [`ROUTES`]' order.
///
/// * None where nothing was ever seen - a readable file with no record on any engine - so the status and the export
///   of an installation that never took one of these routes are v0.6.26's key for key (and every reference world,
///   which keeps no evidence, never asks).
/// * `proofs` None (the file is there but cannot be read): `readable` false and no entries - nothing it holds can be
///   told, and every evidence-gated route is narrow.
/// * A capability `offered` does not let out (hidden in this build) has no entry: Diagnostics never names a capability
///   the Advanced page does not list.
/// * Goal continuation's Goal channel keeps its tries in `goaltries.json`, which has a card of its own on Diagnostics
///   (`goal_tries`); it has an entry here only if this file ever holds a record of it on the engine in force.
/// * A route nothing records ([`RECORDING`] does not name it: the account switch, parallel workers) has no entry: its
///   counts would say "none yet" however often it worked (seat b6fix, "hide what cannot work").
/// * Every recording capability has its entry whether or not it was used on this engine: its counts nought and `last`
///   null are "none yet", which a live check reads as plainly as a count.
///
/// Content-free, as the statement's field: an engine's version, capability and route names, counts, words and a time.
pub fn diagnostics_field(
    engine: Option<&str>,
    table: &Table,
    proofs: Option<&Proofs>,
    offered: &dyn Fn(&str) -> bool,
) -> Option<Value> {
    if proofs.is_some_and(|proofs| proofs.records.is_empty()) {
        return None;
    }
    let shown_routes: Vec<&RouteDef> = ROUTES
        .iter()
        .filter(|def| {
            offered(def.capability)
                && (RECORDING.contains(&def.route) || def.route == Route::GoalChannel)
        })
        .collect();
    if shown_routes.is_empty() {
        return None;
    }
    let record_of = |route: Route| {
        engine.and_then(|engine| proofs.and_then(|proofs| proofs.record(route, engine)))
    };
    let entries: Vec<Value> = match proofs {
        None => Vec::new(),
        Some(_) => shown_routes
            .iter()
            .filter(|def| def.route != Route::GoalChannel || record_of(def.route).is_some())
            .map(|def| {
                let standing = standing(def.measurement, engine, table);
                let record = record_of(def.route);
                let decision = decide(def.route, standing, engine, record, true);
                let count = |pick: fn(&Record) -> i64| int(record.map_or(0, pick));
                object([
                    ("capability", text(def.capability)),
                    ("route", text(def.name)),
                    ("measurement", text(def.measurement.as_str())),
                    ("standing", text(standing.as_str())),
                    ("wide", Value::Bool(decision.wide)),
                    ("because", text(decision.because.as_str())),
                    ("verified", count(|record| record.verified)),
                    ("contradicted", count(|record| record.contradicted)),
                    ("unknown", count(|record| record.unknown)),
                    (
                        "last",
                        maybe_text(record.and_then(|record| record.last.map(Outcome::as_str))),
                    ),
                    (
                        "last_at",
                        record
                            .and_then(|record| record.last_at)
                            .map_or(Value::Null, Value::Float),
                    ),
                ])
            })
            .collect(),
    };
    Some(object([
        ("engine", maybe_text(engine)),
        ("readable", Value::Bool(proofs.is_some())),
        ("capabilities", Value::Array(entries)),
    ]))
}
