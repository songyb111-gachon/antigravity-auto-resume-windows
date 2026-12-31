//! v0.6.27 beta.2 (seat nt-b; NARROW-TRY-DESIGN 2.1 and 2.2, DECISIONS.md "The seven narrowed capabilities"): what a
//! capability whose part rests on a measurement reads, in the product's world alone, to tell whether that part takes its
//! wider route on the Codex in force - how the measurement stands there under Q-B ([`crate::proof::standing`]), and the
//! local evidence ([`LocalProof`]) where the route is evidence-gated.
//!
//! A world with no [`Narrowing`] - v0.6.26's, every reference diff's stand-in - narrows exactly as the tag does: the
//! capabilities read it only where their own measurement did not pass (`Scoped::passed`), and answer the tag's narrow
//! route where it is absent. Everything here is read outside every launch guard and SQLite transaction (seat nu2's note).

use std::sync::Arc;

use car_config::Paths;

use super::localproof::LocalProof;
use crate::measured::Table;
use crate::proof::{Decision, Route, Standing};
use crate::vocabulary::Measurement;

/// The Codex in force (the view's engine version), None where the view names none or cannot be read.
pub type EngineOf = Arc<dyn Fn() -> Option<String> + Send + Sync>;
/// The table in force for an engine (this build's, the advanced data laid over it), None where it cannot be read.
pub type TableOf = Arc<dyn Fn(Option<&str>) -> Option<Table> + Send + Sync>;

/// What the narrowing reads: the engine, the table, and the installation's evidence.
#[derive(Clone)]
pub struct Narrowing {
    pub engine: EngineOf,
    pub table: TableOf,
    pub proof: Arc<LocalProof>,
}

/// How a route stands now: the decision, the measurement's standing and the engine it was made for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stand {
    pub decision: Decision,
    pub standing: Standing,
    pub engine: Option<String>,
}

impl Narrowing {
    /// The product's: the view and the table through the installation's edges, the process's one [`LocalProof`].
    pub fn product(paths: &Paths, edges: Arc<dyn crate::seam::Edges + Send + Sync>) -> Narrowing {
        let viewing = Arc::clone(&edges);
        Narrowing {
            engine: Arc::new(move || {
                viewing
                    .default_view()
                    .ok()
                    .as_ref()
                    .and_then(crate::arming::engine_version)
            }),
            table: Arc::new(move |engine: Option<&str>| edges.table_for(engine).ok()),
            proof: shared(paths),
        }
    }

    /// How `measurement` stands for the Codex in force, and that engine; None where the table cannot be read (the
    /// caller then answers the tag's narrow route).
    pub fn standing(&self, measurement: Measurement) -> Option<(Standing, Option<String>)> {
        let engine = (self.engine)();
        let table = (self.table)(engine.as_deref())?;
        Some((
            crate::proof::standing(measurement, engine.as_deref(), &table),
            engine,
        ))
    }

    /// Whether `route` takes its wider route now ([`LocalProof::decide`]); None where the table cannot be read.
    pub fn stand(&self, route: Route, now: f64) -> Option<Stand> {
        let (standing, engine) = self.standing(route.def().measurement)?;
        let decision = self.proof.decide(route, standing, engine.as_deref(), now);
        Some(Stand {
            decision,
            standing,
            engine,
        })
    }
}

/// The process's one evidence writer for an advanced folder (seat nu2: "one `LocalProof::real(paths)` per process ...
/// shared by `Arc`"): every capability of the product that records asks for it here - `product::worlds::local_proof`
/// answers this same instance (REVIEW-nt NTR-1) - so two never hold two copies of one file. The one static is
/// `LocalProof::shared`'s (seat nt-c's, keyed by the file in the advanced folder, which two homes never share): the
/// beta.2 integration found nt-b's own static here beside it, two stores over one localproof.json (b2int_one_store).
pub fn shared(paths: &Paths) -> Arc<LocalProof> {
    LocalProof::shared(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::localproof::MemoryFile;
    use crate::proof::{Because, Outcome};
    use crate::vocabulary::Verdict;

    pub fn narrowing(engine: Option<&str>, table: Option<Table>) -> Narrowing {
        let engine = engine.map(str::to_owned);
        Narrowing {
            engine: Arc::new(move || engine.clone()),
            table: Arc::new(move |_| table.clone()),
            proof: Arc::new(LocalProof::new(Box::new(MemoryFile::default()))),
        }
    }

    fn table(entries: &[(Measurement, Verdict, &str)]) -> Table {
        entries
            .iter()
            .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
            .collect()
    }

    #[test]
    fn standing_reads_the_engine_and_the_table() {
        let here = narrowing(
            Some("0.170.0"),
            Some(table(&[(Measurement::Mr, Verdict::Fail, "0.170.0")])),
        );
        assert_eq!(
            here.standing(Measurement::Mr),
            Some((Standing::FailHere, Some("0.170.0".into())))
        );
        let elsewhere = narrowing(
            Some("0.170.0"),
            Some(table(&[(Measurement::Mr, Verdict::Fail, "0.160.0")])),
        );
        assert_eq!(
            elsewhere.standing(Measurement::Mr).map(|found| found.0),
            Some(Standing::FailElsewhere)
        );
        assert_eq!(
            narrowing(Some("0.170.0"), None).standing(Measurement::Mr),
            None
        );
    }

    #[test]
    fn an_evidence_route_opens_on_one_verified_spend_and_closes_on_a_contradiction() {
        let narrow = narrowing(Some("0.170.0"), Some(Table::new()));
        // Seat rcnow (Q-C revised 2026-12-04): nothing recorded is UNTRIED - wide, the spend itself is the try.
        let stand = narrow.stand(Route::ResetCreditAutoSpend, 1.0).unwrap();
        assert!(stand.decision.wide);
        assert_eq!(stand.decision.because, Because::Untried);
        assert!(narrow.proof.record_outcome(
            Route::ResetCreditAutoSpend,
            "0.170.0",
            Outcome::Verified,
            2.0
        ));
        assert!(
            narrow
                .stand(Route::ResetCreditAutoSpend, 3.0)
                .unwrap()
                .decision
                .wide
        );
        narrow.proof.record_outcome(
            Route::ResetCreditAutoSpend,
            "0.170.0",
            Outcome::Contradicted,
            4.0,
        );
        assert!(
            !narrow
                .stand(Route::ResetCreditAutoSpend, 5.0)
                .unwrap()
                .decision
                .wide
        );
    }

    #[derive(Debug)]
    struct NoLinks;

    impl car_config::Links for NoLinks {
        fn is_symlink(&self, _path: &std::path::Path) -> bool {
            false
        }
    }

    fn paths_at(home: &str) -> Paths {
        Paths::new(
            Some(home),
            home,
            &|_| None,
            car_config::Os::here(false, Arc::new(NoLinks)),
        )
        .unwrap()
    }

    #[test]
    fn the_shared_proof_is_one_per_home() {
        // Nothing is read or written: a LocalProof touches its file at its first question only.
        let paths = paths_at(r"C:\scratch-nt-b-home-one");
        let other = paths_at(r"C:\scratch-nt-b-home-two");
        assert!(Arc::ptr_eq(&shared(&paths), &shared(&paths)));
        assert!(!Arc::ptr_eq(&shared(&paths), &shared(&other)));
    }
}
