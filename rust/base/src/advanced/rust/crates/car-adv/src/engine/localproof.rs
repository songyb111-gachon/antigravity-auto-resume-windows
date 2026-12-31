//! The local evidence store (v0.6.27 beta; NO-UPKEEP-PLAN NU2, NARROW-TRY-DESIGN section 3, seat nu2): what this PC has
//! seen of each narrowed route on each Codex engine, kept in `localproof.json` beside `autocheck.json` and `goaltries.json`.
//!
//! No reference: v0.6.26 has no such file and narrows every part a measurement has not passed on the engine in force.
//! This module is the store and the maintainer's rules over it; it is wired into no capability (seats NT0-NT4 do that) beyond
//! the read API here and the statement's `local` field (`arming.rs`, through `seam::Edges::local_proofs`).
//!
//! The maintainer's rules (DECISIONS.md "The seven narrowed capabilities", 2026-12-02, Q-A and Q-B; "The product's goal"):
//!
//! * **Evidence may OPEN a wider route, never close one the tag opens.** A route gated by evidence ([`Gate::Evidence`])
//!   opens on an engine after `k` verified outcomes in a row there with none unknown ([`Record::streak`]); one
//!   contradiction or one unknown puts it back to the narrow route (the streak starts again from nought); a file that is
//!   there but cannot be read, or one write that failed, puts every evidence-gated route back for the process.
//! * **A tried route (maintainer 2026-12-04, Q-C revised: reset_credit's automatic spend, [`Gate::Tried`]) is wide on an engine
//!   with nothing recorded** - its first use there is the try, begun here before it acts and verified as it goes - and
//!   after one verified outcome in a row; a contradiction or an unknown narrows it until the next verified one. The
//!   unreadable file, a failed write and every FAIL here still narrow it, as every evidence-gated route.
//! * **Never a hidden capability.** [`ROUTES`] names capabilities of `registry::definitions()` only (a test holds it);
//!   nothing here is read by `registry::offered` - hidden ones are let out by the build's table alone, as v0.6.26.
//! * **Never over a FAIL on the engine in force.** [`standing`] reads the table (build + data in force) as `arming`'s
//!   `verdict` does; a FAIL made on the engine in force (or where that engine cannot be told) is [`Standing::FailHere`]
//!   and every [`decide`] answer for it is the narrow route.
//! * **Q-B: an older engine's FAIL no longer narrows a newer one where the capability checks itself.** A FAIL made on
//!   another engine is [`Standing::FailElsewhere`], which [`decide`] reads as unsettled: the route's own gate decides.
//! * A PASS on the engine in force is v0.6.26's wide route; the file is not consulted.
//!
//! Content-free: a record is (route, engine version, counts, the last outcome word and when); an attempt in flight is a
//! digest of a token the caller makes (never a conversation id, never words, never a path). Read and written outside
//! every launch guard and every SQLite transaction: the store holds only its own mutex, and touches no database (REVIEW-gf
//! GFR-N1's lesson - a caller wires it where it wires `goaltries.json`, after core lets the guard go).
//!
//! GF-R's file lessons, built in from the start (REVIEW-gf GFR-2, GFR-3, GFR-3n):
//!
//! * a file that is there but cannot be read or is damaged is REFUSED: read as empty, never overwritten, every
//!   evidence-gated route narrow until the process restarts (only a missing file is the empty one);
//! * caps never drop an attempt in flight: past [`IN_FLIGHT_LIMIT`] a new [`LocalProof::begin`] is refused (the caller
//!   takes the narrow route); the engines' cap drops whole engines, oldest moved first, which can only CLOSE their routes;
//! * an attempt still in the file when the process starts (its outcome never written: a restart, a lost write) is counted
//!   UNKNOWN for its route and engine - so a write lost after an attempt on a wide route closes that route at the next
//!   start instead of leaving a stale "open" behind (GFR-2's "file behind the process").

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use car_config::Paths;
use car_machine::json::Value;

#[cfg(test)]
use crate::measured::Table;
#[cfg(test)]
use crate::vocabulary::{Measurement, Verdict};

use crate::proof::*;

#[path = "localproof_file.rs"]
mod file;
#[cfg(test)]
use car_adv_policy::proof_view::{shows, statement_field};
pub use file::{MemoryFile, ProofFile, RealFile};

/// What a reader that never writes (the Dashboard's statement, Diagnostics) sees of the file: its records, or None where
/// it is there but cannot be read or is damaged. A missing file is the empty one. Attempts in flight are not judged here
/// (only the process that owns them ends them).
pub fn peek(file: &dyn ProofFile) -> Option<Proofs> {
    match file.read() {
        Some(value) => Proofs::parse(&value),
        None if file.present() => None,
        None => Some(Proofs::default()),
    }
}

/// The evidence of one installation, for the one process that writes it (the watcher): read once - the attempts an
/// earlier process left ending UNKNOWN - every change written whole at once. A file there but unreadable or damaged is
/// REFUSED (never overwritten; every evidence-gated route narrow); one failed write makes it unwritable until the process
/// restarts (the memory may be ahead of the file: nothing it opened may be trusted).
pub struct LocalProof {
    file: Box<dyn ProofFile>,
    pub(crate) held: Mutex<Option<Proofs>>,
    broken: AtomicBool,
    refused: AtomicBool,
}

impl LocalProof {
    pub fn new(file: Box<dyn ProofFile>) -> LocalProof {
        LocalProof {
            file,
            held: Mutex::new(None),
            broken: AtomicBool::new(false),
            refused: AtomicBool::new(false),
        }
    }

    /// The installation's own file.
    pub fn real(paths: &Paths) -> LocalProof {
        LocalProof::new(Box::new(RealFile {
            paths: paths.clone(),
        }))
    }

    /// The ONE store of this process for the installation's file (seat nt-c, for every NT seat's capability): made at the
    /// first ask, the same `Arc` after. Two stores over one file in one process would each take the other's attempts in
    /// flight for an earlier process's (ending them UNKNOWN at their first read) and write over each other's records.
    pub fn shared(paths: &Paths) -> std::sync::Arc<LocalProof> {
        use std::collections::HashMap;
        use std::sync::{Arc, OnceLock};
        static STORES: OnceLock<Mutex<HashMap<PathBuf, Arc<LocalProof>>>> = OnceLock::new();
        let mut stores = STORES
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = Path::new(&paths.advanced_dir).join(FILE);
        Arc::clone(
            stores
                .entry(path)
                .or_insert_with(|| Arc::new(LocalProof::real(paths))),
        )
    }

    /// `f(proofs)` over the evidence read (once; the earlier process's attempts and the expired ones ended), and the file
    /// written when anything changed. Returns `f`'s answer and whether the change (if any) reached the file.
    fn with<R>(&self, now: f64, f: impl FnOnce(&mut Proofs) -> (R, bool)) -> (R, bool) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let mut first = false;
        let proofs = held.get_or_insert_with(|| {
            first = true;
            peek(self.file.as_ref()).unwrap_or_else(|| {
                self.refused.store(true, Ordering::SeqCst);
                Proofs::default()
            })
        });
        let mut moved = first && proofs.orphans(now);
        moved |= proofs.expire(now);
        let (answer, changed) = f(proofs);
        let written = if self.refused.load(Ordering::SeqCst) {
            !(changed || moved)
        } else if changed || moved {
            let written = self.file.write(&proofs.value());
            if !written {
                self.broken.store(true, Ordering::SeqCst);
            }
            written
        } else {
            true
        };
        (answer, written)
    }

    /// Whether the evidence can be trusted: the file not refused as unreadable, no write failed in this process (asked
    /// after a read: [`LocalProof::proofs`] first, or any other call).
    pub fn readable(&self) -> bool {
        !self.broken.load(Ordering::SeqCst) && !self.refused.load(Ordering::SeqCst)
    }

    /// Every record and attempt, as held now.
    pub fn proofs(&self, now: f64) -> Proofs {
        self.with(now, |proofs| (proofs.clone(), false)).0
    }

    /// The record of `route` on `engine`.
    pub fn record(&self, route: Route, engine: &str, now: f64) -> Option<Record> {
        self.with(now, |proofs| (proofs.record(route, engine).cloned(), false))
            .0
    }

    /// The maintainer's rules over the store ([`decide`]): whether `route` takes its wider route on `engine` now.
    pub fn decide(
        &self,
        route: Route,
        standing: Standing,
        engine: Option<&str>,
        now: f64,
    ) -> Decision {
        if matches!(standing, Standing::Pass | Standing::FailHere)
            || route.def().gate == Gate::SelfChecked
        {
            // Nothing to read: the file is not consulted (a PASS is v0.6.26's; a FAIL here is never overridden).
            return decide(route, standing, engine, None, true);
        }
        let record = engine.and_then(|engine| self.record(route, engine, now));
        decide(route, standing, engine, record.as_ref(), self.readable())
    }

    /// An outcome seen on `route` on `engine` that awaited nothing (a reading, a look). False where it could not be kept
    /// (refused, a write failed, the engine not a version line); VOID keeps nothing and answers true.
    pub fn record_outcome(&self, route: Route, engine: &str, outcome: Outcome, now: f64) -> bool {
        if !engine_text(engine) {
            return false;
        }
        self.with(now, |proofs| {
            ((), proofs.count(route, engine, outcome, now))
        })
        .1
    }

    /// An attempt on `route` on `engine` begun, its outcome awaited, written BEFORE the caller acts: false where it
    /// could not be written (refused, a write failed, [`IN_FLIGHT_LIMIT`] attempts already in flight, the token's key in
    /// flight already, the engine not a version line) - the caller then takes the narrow route. `token` is the caller's
    /// (an interruption id, a rule id); only its digest is kept.
    pub fn begin(&self, token: &str, route: Route, engine: &str, now: f64) -> bool {
        if !engine_text(engine) || !self.readable() {
            return false;
        }
        let key = key_of(token);
        let (began, written) = self.with(now, |proofs| {
            // Read first (the file may be refused at this very read): nothing is held for a file never written.
            if self.refused.load(Ordering::SeqCst)
                || proofs.pending.len() >= IN_FLIGHT_LIMIT
                || proofs.pending.iter().any(|attempt| attempt.key == key)
            {
                return (false, false);
            }
            proofs.pending.push(Attempt {
                key,
                route,
                engine: engine.to_owned(),
                at: now,
            });
            (true, true)
        });
        began && written && self.readable()
    }

    /// The attempt `token` began came to `outcome` (VOID: nothing counted); the attempt dropped. False where no such
    /// attempt is in flight or the change could not be written.
    pub fn settle(&self, token: &str, outcome: Outcome, now: f64) -> bool {
        let key = key_of(token);
        let (found, written) = self.with(now, |proofs| {
            let Some(at) = proofs.pending.iter().position(|attempt| attempt.key == key) else {
                return (false, false);
            };
            let attempt = proofs.pending.remove(at);
            proofs.count(attempt.route, &attempt.engine, outcome, now);
            (true, true)
        });
        found && written
    }

    /// How many attempts are in flight.
    pub fn in_flight(&self, now: f64) -> usize {
        self.with(now, |proofs| (proofs.pending.len(), false)).0
    }
}

#[cfg(test)]
#[path = "localproof_tests.rs"]
mod tests;
