//! Reads and writes through the live owners' original public entry points.

use car_adv::engine::goaltry::{self, TriesFile};
use car_adv::engine::localproof::{self, ProofFile};

const TRIES: &str = r#"{"engines":[{"did_not":0,"engine":"here","last":null,"last_at":null,"unknown":0,"worked":0}],"format":"car-goal-tries/1","pending":[]}"#;
const PROOFS: &str = r#"{"format":"car-local-proof/1","pending":[],"records":[{"contradicted":0,"engine":"here","last":null,"last_at":null,"route":"keep_going.full_count","streak":0,"unknown":0,"verified":0}]}"#;

#[test]
fn goal_results_keep_missing_damaged_and_empty_records_distinct() {
    let file = goaltry::MemoryFile::default();
    assert_eq!(goaltry::load(&file), Some(goaltry::Tries::default()));
    for raw in [
        "{".into(),
        TRIES.replace("\"last\":null", "\"last\":\"void\""),
        TRIES.replace("\"last_at\":null", "\"last_at\":false"),
    ] {
        *file.text.lock().unwrap() = Some(raw);
        assert_eq!(goaltry::load(&file), None);
    }
    *file.text.lock().unwrap() = Some(TRIES.into());
    let tries = goaltry::load(&file).unwrap();
    assert_eq!(tries.engines.len(), 1);
    assert_eq!(tries.engines[0].last, None);
    assert!(file.write(&tries.value()));
    assert_eq!(file.text.lock().unwrap().as_deref(), Some(TRIES));
}

#[test]
fn proof_records_keep_missing_damaged_and_empty_records_distinct() {
    let file = localproof::MemoryFile::default();
    assert_eq!(
        localproof::peek(&file),
        Some(car_adv_policy::proof::Proofs::default())
    );
    for raw in [
        "{".into(),
        PROOFS.replace("\"last\":null", "\"last\":false"),
        PROOFS.replace("\"last_at\":null", "\"last_at\":\"never\""),
    ] {
        *file.text.lock().unwrap() = Some(raw);
        assert_eq!(localproof::peek(&file), None);
    }
    *file.text.lock().unwrap() = Some(PROOFS.into());
    let proofs = localproof::peek(&file).unwrap();
    assert_eq!(proofs.records.len(), 1);
    assert_eq!(proofs.records[0].last, None);
    assert!(file.write(&proofs.value()));
    assert_eq!(file.text.lock().unwrap().as_deref(), Some(PROOFS));
}
