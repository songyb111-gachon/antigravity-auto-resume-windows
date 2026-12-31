//! Rust twin of two tests the core proxy cannot carry from tests/test_plug_points.py (docs/rust/LEDGER-DIFFS-REVIEW.md B6,
//! B7): LedgerTests `test_the_standard_editions_claim_runs_no_statement_it_did_not_run` traces the reference store's
//! connection for the claim's SAVEPOINT, and TickTests `test_the_standard_edition_reads_no_consent_for_an_outcome_it_
//! asks_nobody_about` counts its consent reads; car-store's statements run on its own connection, which neither trace
//! sees. Held here through dispatch and the consent-read source rule:
//!
//! - every claim the engine makes is `plugged` only where its plug is not NULL's, so the standard edition's claim never
//!   reaches the ledger and its `SAVEPOINT claim_ledger` (car-store/tests/twin_crash_injection.rs holds that a claim
//!   not plugged asks no ledger);
//! - P6 (`outcome`) is asked from one place, `Engine::transition` (announce.rs), and the NULL check comes before the
//!   consent read (`self.allowed(row)`) in the same `&&` chain, so NULL's outcome costs no read of consent - the
//!   reference's short-circuit order (engine/announce.py:59-61).

use car_policy::plug::Guarded;

fn sources() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(folder) = stack.pop() {
        for entry in std::fs::read_dir(&folder).expect("car-engine's sources") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|each| each == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source file");
                found.push((path.display().to_string(), text));
            }
        }
    }
    found
}

mod common;

#[test]
fn every_claim_is_plugged_only_where_the_plug_is_not_null() {
    for unloaded in [false, true] {
        let (_, claims) = common::dispatch(std::sync::Arc::new(Guarded::null()), unloaded);
        assert_eq!(*claims.borrow(), vec![false], "unloaded route: {unloaded}");
    }
}

#[test]
fn null_reads_no_consent_for_an_outcome() {
    let all = sources();
    let asked: Vec<&(String, String)> = all
        .iter()
        .filter(|(_, text)| text.contains("self.plug.outcome("))
        .collect();
    assert_eq!(asked.len(), 1, "P6 is asked from one place");
    let (path, text) = asked[0];
    assert!(path.ends_with("announce.rs"), "{path}");
    assert_eq!(text.matches("self.plug.outcome(").count(), 1);
    let at = text.find("self.plug.outcome(").unwrap();
    let chain = &text[..at];
    let chain = &chain[chain.rfind("if changed").expect("the P6 condition")..];
    let null = chain
        .find("&& !self.plug.is_null()")
        .unwrap_or_else(|| panic!("asked only where the plug is not NULL: {chain}"));
    let consent = chain
        .find("&& self.allowed(row)?")
        .unwrap_or_else(|| panic!("asked only with consent: {chain}"));
    assert!(
        null < consent,
        "the NULL check comes before the consent read, so NULL reads none: {chain}"
    );
}
