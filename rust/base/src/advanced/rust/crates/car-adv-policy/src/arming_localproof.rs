//! What `Arming` reads of the local evidence store (`engine::localproof`) for a surface: whether this world keeps it at
//! all, and Diagnostics' `local_proof` rows (seat localproof). A child of `arming.rs`, whose length may only shrink (I15).

use car_machine::json::Value;

use super::{Arming, engine_version};

impl Arming<'_> {
    /// v0.6.27 beta.2 (seat nt-b): whether this world keeps local evidence (`Edges::local_proofs` answers) - the switch
    /// of the narrowed routes a surface decides (account_switch's button). v0.6.26's world, and every reference diff's
    /// stand-in, never does, so nothing else is read there.
    pub fn keeps_local_proof(&self) -> bool {
        self.edges.local_proofs().is_some()
    }

    /// Diagnostics' `local_proof` (v0.6.27 beta.6, seat localproof; NARROW-TRY-DESIGN section 3): what this PC proved of
    /// each narrowed capability the registry offers, on the Codex in force (`localproof_diag::diagnostics_field` over
    /// `Edges::local_proofs`, the table `verdict` reads and the view's engine). `None` in a world that keeps no local
    /// evidence (every v0.6.26 world) and where nothing was ever seen, so the status and the export say nothing they did
    /// not before; the view and the table are read only past that.
    pub fn local_proof_view(&self) -> Option<Value> {
        let seen = self.edges.local_proofs()?;
        if seen
            .as_ref()
            .is_some_and(|proofs| proofs.records.is_empty())
        {
            return None;
        }
        let view = self.view();
        let table = self.table(&view);
        let engine = engine_version(&view);
        crate::proof_view::diagnostics_field(
            engine.as_deref(),
            &table,
            seen.as_ref(),
            &|capability| self.registry.get(capability).is_some(),
        )
    }
}
