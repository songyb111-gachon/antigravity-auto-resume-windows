//! Diagnostics' `local_proof` (v0.6.27 beta.6, seat localproof; NARROW-TRY-DESIGN section 3: "Diagnostics: one
//! `local_proof` row per capability; the export carries the counts"): the rows the status carries to the Dashboard's
//! Diagnostics page (src/advanced/gui/AdvancedLocalProof.cs) and the export carries to a report, made from the local evidence
//! store (the engine's `localproof`) without adding to it. Kept apart from the store and from `surfaces.rs`, whose lengths
//! may only shrink (I15).

use car_machine::json::{Map, Str};

use crate::control::context::Context;

/// What Diagnostics adds to the status and the export in the v0.6.27 betas, in this order: goal continuation's tries
/// (`goal_tries`, `Arming::goal_tries_view`: only where a try was ever made, or the record is refused) and what this PC
/// proved of each narrowed capability (`local_proof`, `Arming::local_proof_view`: only where something was ever seen, or
/// the record cannot be read). Every other world's status and export stay v0.6.26's.
pub fn beta_rows(runtime: &dyn Context) -> Map {
    let mut shown = Map::new();
    if let Some(tries) = runtime.arming().goal_tries_view() {
        shown.insert(Str::new("goal_tries"), tries);
    }
    if let Some(proved) = runtime.arming().local_proof_view() {
        shown.insert(Str::new("local_proof"), proved);
    }
    shown
}
