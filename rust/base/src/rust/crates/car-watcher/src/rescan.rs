//! `rescan.py`: Rescan and reconcile (v0.6.16, issue #39) - every waiting recovery looked at again, on a person's
//! word, by the watcher's own rules and nothing copied from them.
//!
//! * RETIRED, only on proof that a person's newer work came after its failure;
//! * RECHECKED, where the history is exactly current and the record is still its conversation's latest failure;
//! * UNRESOLVED, for everything else, with why.
//!
//! `proofs`, `persons` and `judge` are here, over [`RescanEngine`]: the engine's own calls the reference makes of
//! `engine` and `engine.source` (car-engine's and car-codex's, each diffed on its own). `judge_for` - an engine of each
//! record's own Codex home, with no backend and no store - is here too (S6.2b4),
//! answering car-control's `Host::rescan_judge` through [`crate::checkhost::WatcherHost`].

use car_machine::domain::ids;
use car_machine::json::{Map, Value};

use crate::fail::{Fault, Res};

pub const SECONDS: f64 = 20.0;
pub const STALE: &str = "projection_stale";
pub const CHANGED_LATEST: &str = "latest_turn_changed";
pub const UNREADABLE: &str = "unreadable";
pub const TOO_LARGE: &str = "too_large";
pub const MARKER_FREE: &str = "marker_free";
pub const HOME_UNKNOWN: &str = "home_unknown";
pub const OUT_OF_TIME: &str = "out_of_time";
pub const ROLLED_BACK: &str = "rolled_back";
pub const UNPROJECTED: &str = "message_not_projected";
pub const LATER_TURN: &str = "later_turn_exists";
pub const RETIRED: &str = car_store::actions::RETIRED;
pub const RECHECKED: &str = car_store::actions::RECHECKED;
pub const UNRESOLVED: &str = "unresolved";

/// What `judge` asks of the engine of the record's home (`engine` and `engine.source`).
pub trait RescanEngine {
    /// `engine.proof(row)`.
    fn proof(&mut self, row: &Map) -> Res<Value>;
    /// `source.turn_observation(thread, turn_id, proof)`.
    fn turn_observation(&mut self, thread: &Value, turn_id: &Value, proof: &Value) -> Res<Value>;
    /// `source.later_turns(thread, ordinal, proof)`, with the id of the turn that ordinal belongs to.
    fn later_turns(
        &mut self,
        thread: &Value,
        ordinal: &Value,
        after_turn: Option<&str>,
        proof: &Value,
    ) -> Res<Value>;
    /// `engine.persons_turns(thread, turns)`.
    fn persons_turns(&mut self, thread: &Value, turns: &Value) -> Res<Vec<Value>>;
    /// `engine.foreign(row, turn)`.
    fn foreign(&mut self, row: &Map, turn: &Value) -> Res<bool>;
    /// `source.turn_markers(thread, turn_id, ours)`.
    fn turn_markers(&mut self, thread: &Value, turn_id: &Value, ours: &[String]) -> Res<bool>;
    /// `engine.clock()`.
    fn clock(&mut self) -> f64;
    /// `engine.fresh_throughout(thread, now)`.
    fn fresh_throughout(&mut self, thread: &Value, now: f64) -> Res<bool>;
    /// `engine.valid_interruption(row)`.
    fn valid_interruption(&mut self, row: &Map) -> Res<bool>;
    /// `engine.source.rescan_evidence(thread, turn_id)`: one of rollout's words.
    fn rescan_evidence(&mut self, thread: &Value, turn_id: &Value) -> Res<Value>;
}

fn get<'a>(map: &'a Map, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    map.get(key).unwrap_or(&NULL)
}

/// `proofs(kin)`: (every proof a continuation of this product's may carry in the conversation, sorted; whether one
/// went with no marker).
pub fn proofs(kin: &[Map]) -> (Vec<String>, bool) {
    let mut found: Vec<String> = Vec::new();
    let mut free = false;
    for row in kin {
        let key = car_machine::pytext::py_str(get(row, "interruption_id"));
        found.extend(ids::record_markers(&key));
        let marker = get(row, "marker");
        if car_machine::pyval::truthy(marker) {
            found.push(car_machine::pytext::py_str(marker));
        }
        let client = get(row, "recovery_client_id");
        if let Value::Str(client) = client
            && client.as_str() == Some(ids::continuation_client_id(&key).as_str())
        {
            found.push(crate::fail::lossy(client));
            free = true;
        }
    }
    let mut kept: Vec<String> = found
        .into_iter()
        .filter(|proof| ids::is_delivery_proof(&Value::from(proof.as_str())))
        .collect();
    kept.sort();
    kept.dedup();
    (kept, free)
}

/// `persons(engine, row, ours)`: the turns after the record's exact failed turn that a person started, and whether
/// one such turn's user message is not in the history yet.
pub fn persons(
    engine: &mut dyn RescanEngine,
    row: &Map,
    ours: &[String],
) -> Res<(Vec<Value>, bool)> {
    let key = |name: &str| {
        row.get(name)
            .cloned()
            .ok_or_else(|| Fault::named("KeyError", name))
    };
    let thread = key("thread_id")?;
    let proof = engine.proof(row)?;
    let failed = key("turn_id")?;
    let seen = engine.turn_observation(&thread, &failed, &proof)?;
    let Value::Object(seen) = &seen else {
        return Err(Fault::named("AttributeError", "get"));
    };
    let ordinal = key("ordinal")?;
    if !car_machine::pyval::truthy(get(seen, "found"))
        || !car_machine::pyval::eq(get(seen, "ordinal"), &ordinal)
    {
        return Ok((Vec::new(), false));
    }
    let later = engine.later_turns(&thread, &ordinal, car_machine::pyval::text(&failed), &proof)?;
    let (mut found, mut unprojected) = (Vec::new(), false);
    for turn in engine.persons_turns(&thread, &later)? {
        let Value::Object(fields) = &turn else {
            return Err(Fault::named("TypeError", "turn"));
        };
        let turn_id = fields
            .get("turn_id")
            .cloned()
            .ok_or_else(|| Fault::named("KeyError", "turn_id"))?;
        if matches!(turn_id, Value::Null)
            || !car_machine::pyval::is(get(fields, "reason"), LATER_TURN)
            || !engine.foreign(row, &turn)?
        {
            continue;
        }
        if engine.turn_markers(&thread, &turn_id, ours)? {
            continue;
        }
        let observed = engine.turn_observation(&thread, &turn_id, &proof)?;
        let Value::Object(observed) = &observed else {
            return Err(Fault::named("AttributeError", "get"));
        };
        // `observed.get("branded_user_messages", 1)`.
        let branded = observed
            .get("branded_user_messages")
            .cloned()
            .unwrap_or(Value::from(1));
        if car_machine::pyval::truthy(&branded) {
            continue;
        }
        if !car_machine::pyval::truthy(get(observed, "foreign_user_messages")) {
            unprojected = true;
            continue;
        }
        found.push(turn);
    }
    Ok((found, unprojected))
}

/// `judge(engine, row, kin, deadline)`: (outcome, reason) for one waiting record. What it raises is what the
/// reference lets out of it: the record's own `thread_id` missing, and rollout's word unhashable (a dict lookup).
pub fn judge(
    engine: &mut dyn RescanEngine,
    row: &Map,
    kin: &[Map],
    deadline: Option<f64>,
    monotonic: f64,
) -> Res<(&'static str, Option<String>)> {
    judged(engine, row, kin, deadline, monotonic)
}

fn judged(
    engine: &mut dyn RescanEngine,
    row: &Map,
    kin: &[Map],
    deadline: Option<f64>,
    monotonic: f64,
) -> Res<(&'static str, Option<String>)> {
    if deadline.is_some_and(|deadline| monotonic > deadline) {
        return Ok((UNRESOLVED, Some(OUT_OF_TIME.into())));
    }
    let thread = row
        .get("thread_id")
        .cloned()
        .ok_or_else(|| Fault::named("KeyError", "thread_id"))?;
    let (ours, free) = proofs(kin);
    let (found, unprojected) = match crate::fail::guarded(|| persons(engine, row, &ours)) {
        Ok(found) => found,
        Err(_) => return Ok((UNRESOLVED, Some(UNREADABLE.into()))),
    };
    if !found.is_empty() {
        return Ok((RETIRED, Some(LATER_TURN.into())));
    }
    if unprojected {
        return Ok((UNRESOLVED, Some(UNPROJECTED.into())));
    }
    let now = engine.clock();
    let current = crate::fail::guarded(|| engine.fresh_throughout(&thread, now)).unwrap_or(false);
    if current {
        return Ok(
            match crate::fail::guarded(|| engine.valid_interruption(row)) {
                Ok(true) => (RECHECKED, None),
                Ok(false) => (UNRESOLVED, Some(CHANGED_LATEST.into())),
                Err(_) => (UNRESOLVED, Some(UNREADABLE.into())),
            },
        );
    }
    if free {
        return Ok((UNRESOLVED, Some(MARKER_FREE.into())));
    }
    let found = crate::fail::guarded(|| engine.rescan_evidence(&thread, get(row, "turn_id")))
        .unwrap_or_else(|_| Value::from(evidence::UNREADABLE));
    if car_machine::pyval::is(&found, evidence::LATER_MESSAGE) {
        return Ok((RETIRED, Some(LATER_TURN.into())));
    }
    if matches!(found, Value::Array(_) | Value::Object(_)) {
        return Err(Fault::named("TypeError", "unhashable type"));
    }
    let word = car_machine::pyval::text(&found).unwrap_or_default();
    let reason = match word {
        w if w == evidence::TOO_LARGE => TOO_LARGE,
        w if w == evidence::UNREADABLE => UNREADABLE,
        w if w == evidence::ROLLED_BACK => ROLLED_BACK,
        _ => STALE,
    };
    Ok((UNRESOLVED, Some(reason.into())))
}

// ------------------------------------------------------------------------------------------- judge_for (S6.2b4)

use std::collections::HashMap;

use car_control::Control;
use car_control::host::Raised;
use car_control::parts::{evidence, shared::reader_clock};

use crate::parts::{AppParts, HomeReader};

/// One of the app's homes: the keys its records carry, and its reader.
type Keyed = (Vec<String>, Box<dyn HomeReader>);

/// `sources_for(control)`: {home_key: reader} for the primary home and each one
/// Settings add, by the key its records carry (`homes.key`), the first reader of a key kept; in the dict's order.
fn sources_for(control: &Control, parts: &dyn AppParts) -> Result<Vec<Keyed>, Raised> {
    let chains = control.paths.split_chains_file.clone();
    let host = &control.host;
    let primary = parts.home_reader(host, &chains, &host.codex_home())?;
    let mut found = vec![(parts.primary_record_keys(primary.home()), primary)];
    let named = control
        .get_settings()
        .ok()
        .and_then(|values| values.get(car_policy::settings::homes::FIELD).cloned())
        .unwrap_or(Value::Null);
    let Value::Array(entries) = &named else {
        return Ok(found);
    };
    let os = host.os();
    for entry in entries {
        let Value::Object(entry) = entry else {
            continue;
        };
        let Some(Value::Str(path)) = entry.get("path") else {
            continue;
        };
        let mut keys = path
            .as_str()
            .and_then(|home| parts.record_keys(home, false))
            .unwrap_or_else(|| {
                car_policy::settings::homes::key(&*os, path)
                    .into_iter()
                    .collect()
            });
        keys.retain(|key| !found.iter().any(|(prior, _)| prior.contains(key)));
        if keys.is_empty() {
            continue;
        }
        let Ok(reader) = parts.home_reader(host, &chains, &crate::fail::lossy(path)) else {
            continue;
        };
        found.push((keys, reader));
    }
    Ok(found)
}

/// `judge_for(control, sources=None, *, now=None, seconds=SECONDS)`'s `judged(row, kin)`: each record judged by an
/// engine of its own Codex home's - one with no backend and no store, so it can read and nothing else - within
/// `seconds` from the first record.
pub struct Judged {
    host: std::sync::Arc<dyn car_control::host::Host>,
    chains: String,
    parts: std::sync::Arc<dyn AppParts>,
    sources: Vec<Keyed>,
    engines: HashMap<String, crate::reading::Reading>,
    now: f64,
    deadline: f64,
}

/// `judge_for(control, now=now)`.
pub fn judge_for(
    control: &Control,
    now: f64,
    seconds: f64,
    parts: std::sync::Arc<dyn AppParts>,
) -> Result<Judged, Raised> {
    let sources = sources_for(control, &*parts)?;
    Ok(Judged {
        host: std::sync::Arc::clone(&control.host),
        chains: control.paths.split_chains_file.clone(),
        parts,
        sources,
        engines: HashMap::new(),
        now,
        deadline: reader_clock() + seconds,
    })
}

impl car_control::host::Judge for Judged {
    fn judge(&mut self, row: &Map, kin: &[Map]) -> Result<(Value, Value), Raised> {
        let key = match row.get("home_key") {
            Some(value) if car_machine::pyval::truthy(value) => match value {
                Value::Str(text) => Some(crate::fail::lossy(text)),
                _ => None,
            },
            _ => Some(String::new()),
        };
        let Some((key, source)) = key.and_then(|key| {
            self.sources
                .iter()
                .find(|(keys, _)| keys.contains(&key))
                .map(|(_, source)| (key, source))
        }) else {
            return Ok((Value::from(UNRESOLVED), Value::from(HOME_UNKNOWN)));
        };
        if !self.engines.contains_key(&key) {
            let reader = self.parts.source(&self.host, &self.chains, source.home())?;
            let evidence = self
                .parts
                .home_reader(&self.host, &self.chains, source.home())?;
            let engine = crate::reading::engine(&self.host, None, reader, self.now, &key);
            self.engines
                .insert(key.clone(), crate::reading::Reading { engine, evidence });
        }
        let Some(engine) = self.engines.get_mut(&key) else {
            return Ok((Value::from(UNRESOLVED), Value::from(HOME_UNKNOWN)));
        };
        let (outcome, reason) = judge(engine, row, kin, Some(self.deadline), reader_clock())?;
        Ok((
            Value::from(outcome),
            reason.map_or(Value::Null, |reason| Value::from(reason.as_str())),
        ))
    }
}
