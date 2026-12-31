//! The beta.2 integration (seat b2int): ONE local evidence store per advanced folder in a process. Seats nt-a / nt-b
//! (`product::worlds::local_proof`, `engine::narrowed::shared`) and nt-c (`LocalProof::shared`, prompt_queue's After this
//! turn and usage_analytics' check) each made "the one store"; a `LocalProof` reads its file once and writes it whole,
//! so two of them over one `localproof.json` overwrite each other's records (REVIEW-nt NTR-1). After the merge all
//! three helpers answer the same instance, and records written by two capabilities through two helpers both survive a
//! restart (a fresh store over the file is all the next process has).

use std::sync::Arc;

use car_adv::engine::localproof::LocalProof;
use car_adv::engine::narrowed;
use car_adv_policy::proof::{Outcome, Route};
use car_config::Paths;

const NOW: f64 = 1_764_000_000.0;
const ENGINE: &str = "0.170.0";

#[derive(Debug)]
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, _path: &std::path::Path) -> bool {
        false
    }
}

fn scratch_paths(name: &str) -> Paths {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-b2int-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch home");
    let text = folder.to_string_lossy().into_owned();
    Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths")
}

#[test]
fn every_helper_answers_the_one_store_of_the_advanced_folder() {
    let paths = scratch_paths("helpers");
    let looks = car_adv::product::worlds::local_proof(&paths);
    let credits = narrowed::shared(&paths);
    let queue = LocalProof::shared(&paths);
    assert!(
        Arc::ptr_eq(&looks, &credits),
        "worlds::local_proof and narrowed::shared"
    );
    assert!(
        Arc::ptr_eq(&credits, &queue),
        "narrowed::shared (keep_going, subagent_parent, reset_credit, parallel_dispatch) and LocalProof::shared \
         (prompt_queue, usage_analytics) hold two stores over one localproof.json"
    );
    let other = scratch_paths("helpers-other");
    assert!(
        !Arc::ptr_eq(&queue, &LocalProof::shared(&other)),
        "two homes never share a store"
    );
}

#[test]
fn two_capabilities_writes_through_two_helpers_both_survive_a_restart() {
    let paths = scratch_paths("restart");
    // Each helper's first ask reads the (missing) file, before either writes.
    let looks = car_adv::product::worlds::local_proof(&paths);
    let queue = LocalProof::shared(&paths);
    // keep_going's plan reading, then prompt_queue's After this turn result, then reset_credit's verified spend.
    assert!(looks.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, NOW));
    assert!(queue.record_outcome(
        Route::PromptQueueAfterTurn,
        ENGINE,
        Outcome::Verified,
        NOW + 60.0
    ));
    assert!(narrowed::shared(&paths).record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW + 120.0
    ));
    // The watcher restarts: the file is all a new process has.
    let after_restart = LocalProof::real(&paths);
    for route in [
        Route::KeepGoingFullCount,
        Route::PromptQueueAfterTurn,
        Route::ResetCreditAutoSpend,
    ] {
        let record = after_restart.record(route, ENGINE, NOW + 180.0);
        assert!(
            record.as_ref().is_some_and(|record| record.streak >= 1),
            "{route:?}'s record was lost to the other store's write: {record:?}"
        );
    }
}
