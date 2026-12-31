//! v0.6.27 beta.2, seat nu-b (NO-UPKEEP-PLAN NU7; DECISIONS.md "The no-upkeep plan's questions" Q4): the advanced data's
//! expiry is a label. Where the caller keeps old documents (the product), a valid, newer download that has already expired
//! is adopted as an old document while the adopted one is not fresh; its FAILs stand for the engine in force (O1), its
//! PASSes lapse and this PC's own evidence decides the route; Diagnostics labels it `old`. With `keep_old` false every
//! answer is v0.6.26's (the reference worlds').

use super::*;
use crate::proof::{self, Because, Outcome, Record, Route, Standing};

const ENGINE: &str = "codex-cli 0.165.0-alpha.9";
const DAY: f64 = 86_400.0;
const NOW: f64 = 1_790_000_000.0;
const PRODUCT: Option<Product> = Some((0, 6, 27));

fn iso(seconds: f64) -> String {
    let days = (seconds / DAY).floor() as i64;
    let rest = seconds as i64 - days * 86_400;
    // Civil from days (Howard Hinnant's algorithm), as o1_tests.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn document(sequence: i64, published: f64, expires: f64, verdicts: &[(&str, &str)]) -> String {
    let measurements: Vec<String> = verdicts
        .iter()
        .map(|(name, verdict)| {
            format!(
                "\"{name}\": {{\"verdict\": \"{verdict}\", \"recorded_at\": \"{}\", \"evidence\": \"{}\"}}",
                format_args!("{}Z", &iso(published - 7200.0)[..16]),
                evidence_path(ENGINE, name)
            )
        })
        .collect();
    format!(
        "{{\"format\": \"{FORMAT}\", \"sequence\": {sequence}, \"published_at\": \"{}\", \"expires_at\": \"{}\", \
         \"min_product\": \"0.6.20\", \"engines\": [{{\"version\": \"{ENGINE}\", \"measurements\": {{{}}}}}]}}",
        iso(published),
        iso(expires),
        measurements.join(", ")
    )
}

fn expired(sequence: i64, verdicts: &[(&str, &str)]) -> String {
    document(sequence, NOW - 100.0 * DAY, NOW - DAY, verdicts)
}

fn fresh_one(sequence: i64, verdicts: &[(&str, &str)]) -> String {
    document(sequence, NOW - 3600.0, NOW + 80.0 * DAY, verdicts)
}

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-adv-nu7-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn verdict(table: &Table, name: &str) -> Option<Verdict> {
    let measurement = crate::vocabulary::parse::<Measurement>(name).unwrap();
    table.get(&measurement).map(|(verdict, _)| *verdict)
}

fn sequence_of(path: &Path) -> Option<i64> {
    read(path, PRODUCT).map(|document| document.sequence)
}

#[test]
fn an_expired_newer_download_is_kept_as_old_only_where_the_caller_keeps_old() {
    let raw = expired(5, &[("mimg", "fail"), ("mopen", "pass")]);
    assert!(validate(raw.as_bytes(), PRODUCT).is_ok(), "{raw}");
    // v0.6.26 (keep_old false): refused and removed; nothing adopted, nothing kept.
    let state = folder("tag");
    std::fs::write(state.join(DOWNLOAD), &raw).unwrap();
    adopt(&state, None, NOW, PRODUCT);
    assert!(!state.join(DOWNLOAD).exists());
    assert!(!state.join(ADOPTED).exists());
    assert_eq!(
        verdict(
            &table_for(Some(&state), Some(ENGINE), &Table::new(), NOW, PRODUCT),
            "mimg"
        ),
        None
    );
    // The beta's product: adopted as an old document, its FAIL kept for the engine in force, its PASS lapsed.
    let state = folder("beta");
    std::fs::write(state.join(DOWNLOAD), &raw).unwrap();
    let found = table_for_beta(
        Some(&state),
        Some(ENGINE),
        &Table::new(),
        NOW,
        PRODUCT,
        true,
    );
    assert!(!state.join(DOWNLOAD).exists());
    assert_eq!(sequence_of(&state.join(ADOPTED)), Some(5));
    assert_eq!(verdict(&found, "mimg"), Some(Verdict::Fail));
    assert_eq!(verdict(&found, "mopen"), None);
    // Nothing of it is in force: it is old, not current.
    assert!(in_force_beta(Some(&state), None, NOW, PRODUCT, true).is_none());
    for state in [folder("tag"), state] {
        let _ = std::fs::remove_dir_all(&state);
    }
}

#[test]
fn a_fresh_adopted_document_is_never_replaced_by_an_expired_one() {
    let state = folder("fresh-held");
    std::fs::write(state.join(ADOPTED), fresh_one(4, &[("mopen", "pass")])).unwrap();
    std::fs::write(state.join(DOWNLOAD), expired(5, &[("mopen", "fail")])).unwrap();
    adopt_beta(&state, None, NOW, PRODUCT, true);
    assert!(
        !state.join(DOWNLOAD).exists(),
        "what is not adopted is removed"
    );
    assert_eq!(sequence_of(&state.join(ADOPTED)), Some(4));
    let found = table_for_beta(
        Some(&state),
        Some(ENGINE),
        &Table::new(),
        NOW,
        PRODUCT,
        true,
    );
    assert_eq!(verdict(&found, "mopen"), Some(Verdict::Pass));
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn an_expired_newer_download_replaces_an_older_expired_one() {
    let state = folder("old-over-old");
    std::fs::write(state.join(ADOPTED), expired(4, &[("mopen", "pass")])).unwrap();
    std::fs::write(state.join(DOWNLOAD), expired(5, &[("mopen", "fail")])).unwrap();
    let found = table_for_beta(
        Some(&state),
        Some(ENGINE),
        &Table::new(),
        NOW,
        PRODUCT,
        true,
    );
    assert_eq!(sequence_of(&state.join(ADOPTED)), Some(5));
    assert_eq!(verdict(&found, "mopen"), Some(Verdict::Fail));
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn an_older_a_future_dated_or_a_damaged_download_is_never_kept() {
    let kinds = [
        // Not newer than what is adopted.
        expired(3, &[("mopen", "fail")]),
        expired(4, &[("mopen", "fail")]),
        // Published more than a day ahead: neither fresh nor expired.
        document(6, NOW + 2.0 * DAY, NOW + 90.0 * DAY, &[("mopen", "fail")]),
        // Not a document.
        "{".to_owned(),
        // A product it is not meant for.
        expired(7, &[("mopen", "fail")]).replace("0.6.20", "9.0.0"),
    ];
    for (index, download) in kinds.iter().enumerate() {
        let state = folder(&format!("refused-{index}"));
        std::fs::write(state.join(ADOPTED), expired(4, &[("mimg", "fail")])).unwrap();
        std::fs::write(state.join(DOWNLOAD), download).unwrap();
        adopt_beta(&state, None, NOW, PRODUCT, true);
        assert!(!state.join(DOWNLOAD).exists(), "case {index}");
        assert_eq!(sequence_of(&state.join(ADOPTED)), Some(4), "case {index}");
        let _ = std::fs::remove_dir_all(&state);
    }
}

#[test]
fn a_bundled_document_counts_toward_the_floor() {
    let state = folder("bundled-floor");
    let bundled = state.join("bundled.json");
    std::fs::write(&bundled, expired(6, &[])).unwrap();
    std::fs::write(state.join(DOWNLOAD), expired(5, &[("mopen", "fail")])).unwrap();
    adopt_beta(&state, Some(&bundled), NOW, PRODUCT, true);
    assert!(!state.join(ADOPTED).exists());
    assert!(!state.join(DOWNLOAD).exists());
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn diagnostics_labels_the_old_document_and_reads_only() {
    // No document, a fresh one: no row.
    let state = folder("label");
    assert_eq!(old_label(Some(&state), NOW, PRODUCT), None);
    assert_eq!(old_label(None, NOW, PRODUCT), None);
    std::fs::write(state.join(ADOPTED), fresh_one(4, &[("mopen", "pass")])).unwrap();
    assert_eq!(old_label(Some(&state), NOW, PRODUCT), None);
    // An old one: labelled, with what summary says of it.
    let old = expired(5, &[("mimg", "fail")]);
    std::fs::write(state.join(ADOPTED), &old).unwrap();
    // A download waiting is never adopted by a reader.
    std::fs::write(state.join(DOWNLOAD), fresh_one(9, &[])).unwrap();
    let shown = old_label(Some(&state), NOW, PRODUCT).expect("an old document is labelled");
    let Value::Object(shown) = &shown else {
        panic!("an object")
    };
    let keys: Vec<&str> = shown.keys().filter_map(|key| key.as_str()).collect();
    assert_eq!(
        keys,
        ["label", "sequence", "published_at", "expires_at", "engines"]
    );
    assert_eq!(shown["label"], Value::from("old"));
    assert_eq!(shown["sequence"], Value::from(5_i64));
    assert_eq!(shown["engines"], Value::from(1_i64));
    assert!(state.join(DOWNLOAD).exists(), "the reader adopted nothing");
    assert_eq!(sequence_of(&state.join(ADOPTED)), Some(5));
    // Before it expired it was current, not old.
    assert_eq!(old_label(Some(&state), NOW - 2.0 * DAY, PRODUCT), None);
    let _ = std::fs::remove_dir_all(&state);
}

#[test]
fn local_evidence_carries_the_engine_in_force_past_a_lapsed_pass_never_past_a_kept_fail() {
    // An old document says MK passed and MR failed on the engine in force.
    let state = folder("evidence");
    std::fs::write(
        state.join(ADOPTED),
        expired(5, &[("mk", "pass"), ("mr", "fail")]),
    )
    .unwrap();
    let table = table_for_beta(
        Some(&state),
        Some(ENGINE),
        &Table::new(),
        NOW,
        PRODUCT,
        true,
    );
    let record = |route: Route, streak: i64| Record {
        route,
        engine: ENGINE.to_owned(),
        verified: streak,
        contradicted: 0,
        unknown: 0,
        streak,
        last: Some(Outcome::Verified),
        last_at: Some(NOW - 60.0),
    };
    // The lapsed PASS is unsettled: the route waits for this PC's evidence, and opens on it.
    let mk = proof::standing(Measurement::Mk, Some(ENGINE), &table);
    assert_eq!(mk, Standing::Unsettled);
    let not_yet = proof::decide(
        Route::KeepGoingFullCount,
        mk,
        Some(ENGINE),
        Some(&record(Route::KeepGoingFullCount, 2)),
        true,
    );
    assert!(!not_yet.wide);
    let verified = proof::decide(
        Route::KeepGoingFullCount,
        mk,
        Some(ENGINE),
        Some(&record(Route::KeepGoingFullCount, i64::from(proof::K))),
        true,
    );
    assert!(verified.wide);
    assert_eq!(verified.because, Because::Verified);
    // The kept FAIL is this engine's: never overridden, whatever the evidence.
    let mr = proof::standing(Measurement::Mr, Some(ENGINE), &table);
    assert_eq!(mr, Standing::FailHere);
    let failed = proof::decide(
        Route::ResetCreditAutoSpend,
        mr,
        Some(ENGINE),
        Some(&record(Route::ResetCreditAutoSpend, 9)),
        true,
    );
    assert!(!failed.wide);
    assert_eq!(failed.because, Because::FailedHere);
    let _ = std::fs::remove_dir_all(&state);
}
