//! The look-family's narrowed routes on an unsettled Codex (v0.6.27 beta.2, seat nt-a; NARROW-TRY-DESIGN 2.4 SP and 2.5
//! KG): what keep_going and subagent_parent read, beside their own state, to take their wider route where the measurement
//! that narrows it (MK, MS) has no verdict for the Codex in force - or only a FAIL made on another Codex (Q-B).
//!
//! No reference: v0.6.26 narrows both until the measurement passes on the engine in force (`engine/keepgoing.py`'s
//! `allowed`, `engine/subagent.py`'s `tick`). A code made without a [`Narrowing`] (`make`, `make_with`: every world but
//! the product's - the tag's, the proxy's, the reference diffs' plain ones) reads nothing more and answers exactly that.
//!
//! The maintainer's rules (DECISIONS.md "The seven narrowed capabilities", 2026-12-02, Q-A and Q-B), as seat nu2's
//! `engine::localproof` holds them: a PASS on the engine in force is v0.6.26's wide route (the caller's own
//! `Scoped::passed`, asked first, so nothing here is read); a FAIL on the engine in force narrows as v0.6.26 does; only
//! an unsettled engine reaches the route's own check. Read OUTSIDE the capability's `Scoped` (before the look takes its
//! state, the outcomes kept after it lets go), as `goaltries.json` is kept (REVIEW-gf GFR-N1).

use std::sync::Arc;

use super::localproof::LocalProof;
use crate::measured::Table;
use crate::proof::{Decision, Outcome, Route, Standing};

/// The Codex in force, as the view names it (None: it cannot be told).
pub type EngineNow = Arc<dyn Fn() -> Option<String> + Send + Sync>;
/// The build's measured table with the advanced data in force laid over it, for an engine (None: it could not be read).
pub type TableFor = Arc<dyn Fn(Option<&str>) -> Option<Table> + Send + Sync>;

/// What the product hands a look-family code that may take its wider route on an unsettled Codex.
#[derive(Clone)]
pub struct Narrowing {
    /// The installation's local evidence (one per process, shared: `product::worlds::local_proof`).
    pub proof: Arc<LocalProof>,
    pub engine: EngineNow,
    pub table: TableFor,
}

/// A route on an unsettled Codex, as a look sees it before it reads its own state.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsettled {
    pub route: Route,
    /// The Codex in force (None: it cannot be told - no evidence is kept then).
    pub engine: Option<String>,
    pub standing: Standing,
    /// The store's answer: for a self-checked route always wide; for an evidence-gated one wide only after its `k`.
    pub decision: Decision,
}

impl Narrowing {
    /// `route` on the Codex in force, where its measurement is unsettled there (no verdict, a PASS elsewhere, or a FAIL
    /// elsewhere - Q-B); None where it is not (a PASS or a FAIL on the engine in force: v0.6.26's answer stands) or the
    /// table cannot be read (nothing is widened on a reading that failed). The store is read only for an unsettled
    /// evidence-gated route.
    pub fn unsettled(&self, route: Route, now: f64) -> Option<Unsettled> {
        let engine = (self.engine)();
        let table = (self.table)(engine.as_deref())?;
        let standing = crate::proof::standing(route.def().measurement, engine.as_deref(), &table);
        if !matches!(standing, Standing::Unsettled | Standing::FailElsewhere) {
            return None;
        }
        let decision = self.proof.decide(route, standing, engine.as_deref(), now);
        Some(Unsettled {
            route,
            engine,
            standing,
            decision,
        })
    }

    /// Every outcome a look saw on `unsettled`'s route, kept in order (nothing where the engine cannot be told; VOID keeps
    /// nothing). Answers how many were kept.
    pub fn keep(&self, unsettled: &Unsettled, outcomes: &[Outcome], now: f64) -> usize {
        let Some(engine) = unsettled.engine.as_deref() else {
            return 0;
        };
        outcomes
            .iter()
            .filter(|outcome| **outcome != Outcome::Void)
            .filter(|outcome| {
                self.proof
                    .record_outcome(unsettled.route, engine, **outcome, now)
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::localproof::MemoryFile;
    use crate::proof::Because;
    use crate::vocabulary::{Measurement, Verdict};

    fn narrowing(engine: Option<&str>, table: Table) -> (Narrowing, Arc<LocalProof>) {
        let proof = Arc::new(LocalProof::new(Box::new(MemoryFile::default())));
        let engine = engine.map(str::to_owned);
        (
            Narrowing {
                proof: Arc::clone(&proof),
                engine: Arc::new(move || engine.clone()),
                table: Arc::new(move |_| Some(table.clone())),
            },
            proof,
        )
    }

    fn table(measurement: Measurement, verdict: Verdict, on: &str) -> Table {
        Table::from([(measurement, (verdict, on.to_owned()))])
    }

    #[test]
    fn a_pass_or_a_fail_here_is_not_unsettled_and_reads_nothing() {
        for verdict in [Verdict::Pass, Verdict::Fail] {
            let (narrowing, proof) =
                narrowing(Some("0.155.0"), table(Measurement::Mk, verdict, "0.155.0"));
            assert_eq!(narrowing.unsettled(Route::KeepGoingFullCount, 1.0), None);
            assert_eq!(proof.in_flight(1.0), 0);
        }
        // A FAIL where the engine cannot be told is a FAIL here.
        let (narrowing, _) = narrowing(None, table(Measurement::Ms, Verdict::Fail, "0.155.0"));
        assert_eq!(narrowing.unsettled(Route::SubagentFollowUp, 1.0), None);
    }

    #[test]
    fn no_verdict_and_a_fail_elsewhere_are_unsettled() {
        let (plain, _) = narrowing(Some("0.155.0"), Table::new());
        let found = plain
            .unsettled(Route::SubagentFollowUp, 1.0)
            .expect("unsettled");
        assert_eq!(
            (found.standing, found.decision.wide, found.decision.because),
            (Standing::Unsettled, true, Because::SelfChecked)
        );
        let (elsewhere, _) = narrowing(
            Some("0.155.0"),
            table(Measurement::Mk, Verdict::Fail, "0.154.0"),
        );
        let found = elsewhere
            .unsettled(Route::KeepGoingFullCount, 1.0)
            .expect("unsettled");
        assert_eq!(
            (found.standing, found.decision.wide, found.decision.because),
            (Standing::FailElsewhere, false, Because::NotYet)
        );
    }

    #[test]
    fn an_unreadable_table_widens_nothing() {
        let proof = Arc::new(LocalProof::new(Box::new(MemoryFile::default())));
        let narrowing = Narrowing {
            proof,
            engine: Arc::new(|| Some("0.155.0".to_owned())),
            table: Arc::new(|_| None),
        };
        assert_eq!(narrowing.unsettled(Route::KeepGoingFullCount, 1.0), None);
    }

    #[test]
    fn outcomes_are_kept_per_engine_and_none_without_one() {
        let (narrowing, proof) = narrowing(Some("0.155.0"), Table::new());
        let found = narrowing
            .unsettled(Route::KeepGoingFullCount, 1.0)
            .expect("unsettled");
        let kept = narrowing.keep(
            &found,
            &[
                Outcome::Verified,
                Outcome::Void,
                Outcome::Verified,
                Outcome::Verified,
            ],
            2.0,
        );
        assert_eq!(kept, 3);
        assert_eq!(
            proof
                .record(Route::KeepGoingFullCount, "0.155.0", 2.0)
                .map(|record| record.streak),
            Some(3)
        );
        let wide = narrowing
            .unsettled(Route::KeepGoingFullCount, 3.0)
            .expect("unsettled");
        assert_eq!(
            (wide.decision.wide, wide.decision.because),
            (true, Because::Verified)
        );
        let blind = Unsettled {
            engine: None,
            ..found
        };
        assert_eq!(narrowing.keep(&blind, &[Outcome::Verified], 4.0), 0);
    }
}
