//! usage_analytics' runtime check (v0.6.27 beta.2, seat nt-c; NARROW-TRY-DESIGN 2.6 "UA"): what one read of a rollout
//! tells of MTOK's automatic half ([`tokens::Check`]), what a pass's checks come to ([`pass_outcome`]) and the card's
//! route ([`route_here`]) - the F-cases clean, keys missing, totals down, no rollout, two failed passes in a row, a clean
//! pass after, the engine changed and evidence that cannot be read.

use super::*;
use crate::control::analytics::rules::route_here;
use crate::engine::localproof::{LocalProof, MemoryFile};
use crate::proof::{Outcome, Record, Standing};

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const NEWER: &str = "codex-cli 0.172.0";
const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn first() -> String {
    format!(
        r#"{{"timestamp":"2026-11-20T00:00:00Z","type":"session_meta","payload":{{"id":"{THREAD}","cwd":"C:\\Work\\Example"}}}}"#
    )
}

fn count(input: i64, total: Option<i64>, keys: &[&str]) -> String {
    let mut fields: Vec<String> = keys
        .iter()
        .map(|key| format!("\"{key}\":{input}"))
        .collect();
    if let Some(total) = total {
        fields.push(format!("\"total_tokens\":{total}"));
    }
    format!(
        r#"{{"timestamp":"2026-11-20T01:00:00Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{{}}}}}}}}}"#,
        fields.join(",")
    )
}

const FOUR: [&str; 4] = [
    "input_tokens",
    "cached_input_tokens",
    "output_tokens",
    "reasoning_output_tokens",
];

/// One rollout's bytes read from the start, as a pass reads a new file.
fn checked(name: &str, lines: &[String]) -> tokens::Check {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-nt-c-ua-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let path = folder.join("rollout.jsonl");
    let mut data = std::iter::once(first())
        .chain(lines.iter().cloned())
        .collect::<Vec<_>>()
        .join("\n");
    data.push('\n');
    std::fs::write(&path, data.as_bytes()).expect("rollout");
    let rollout = tokens::Rollout {
        home: folder.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        key: "k".into(),
        size: data.len() as i64,
        changed_ns: 1,
    };
    let read = tokens::read(
        &rollout,
        None,
        tokens::PASS_BYTES,
        &car_platform::localclock::Crt,
    )
    .expect("read");
    let _ = std::fs::remove_dir_all(&folder);
    read.check
}

fn record(last: Option<Outcome>) -> Record {
    Record {
        route: ROUTE,
        engine: ENGINE.into(),
        verified: 0,
        contradicted: 0,
        unknown: 0,
        streak: 0,
        last,
        last_at: Some(T0),
    }
}

#[test]
fn a_read_tells_what_mtoks_automatic_half_would_see() {
    let clean = checked(
        "clean",
        &[count(5, Some(10), &FOUR), count(7, Some(14), &FOUR)],
    );
    assert_eq!(
        clean,
        tokens::Check {
            events: 2,
            keyed: true,
            monotone: true,
            last: Some(14),
            ..tokens::Check::NONE
        }
    );
    assert!(clean.clean());
    // A count without total_tokens lacks one of MTOK's five keys.
    let unkeyed = checked("unkeyed", &[count(5, None, &FOUR)]);
    assert!(!unkeyed.keyed && unkeyed.events == 1 && !unkeyed.clean());
    // One of the four kinds missing.
    let missing = checked("missing", &[count(5, Some(5), &FOUR[..3])]);
    assert!(!missing.keyed && !missing.clean());
    // Totals that go down.
    let down = checked(
        "down",
        &[count(5, Some(20), &FOUR), count(6, Some(19), &FOUR)],
    );
    assert!(down.keyed && !down.monotone && !down.clean());
    // A repeat of the same total is not a decrease (a rate-limit update).
    let same = checked(
        "same",
        &[count(5, Some(20), &FOUR), count(5, Some(20), &FOUR)],
    );
    assert!(same.clean());
    // No token count at all: nothing to tell.
    let none = checked(
        "none",
        &[r#"{"timestamp":"2026-11-20T01:00:00Z","type":"event_msg","payload":{"type":"task_started"}}"#.into()],
    );
    assert_eq!(none, tokens::Check::NONE);
    assert!(!none.clean());
    // A count whose info carries no total_token_usage object is not one MTOK counts.
    let bare = checked(
        "bare",
        &[r#"{"timestamp":"2026-11-20T01:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":1}}}}"#.into()],
    );
    assert_eq!(bare.events, 0);
}

#[test]
fn the_check_changes_nothing_the_reader_keeps() {
    // The numbers by day of a read with and without total_tokens are the same: the check is read beside them.
    let folder = std::env::temp_dir().join(format!("car-v0627-nt-c-days-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("scratch folder");
    let read = |name: &str, lines: &[String]| {
        let path = folder.join(name);
        let mut data = std::iter::once(first())
            .chain(lines.iter().cloned())
            .collect::<Vec<_>>()
            .join("\n");
        data.push('\n');
        std::fs::write(&path, data.as_bytes()).expect("rollout");
        let rollout = tokens::Rollout {
            home: folder.to_string_lossy().into_owned(),
            path: path.to_string_lossy().into_owned(),
            key: "k".into(),
            size: data.len() as i64,
            changed_ns: 1,
        };
        tokens::read(
            &rollout,
            None,
            tokens::PASS_BYTES,
            &car_platform::localclock::Crt,
        )
        .expect("read")
    };
    let with = read(
        "a.jsonl",
        &[count(5, Some(20), &FOUR), count(9, Some(36), &FOUR)],
    );
    let without = read("b.jsonl", &[count(5, None, &FOUR), count(9, None, &FOUR)]);
    assert_eq!(with.days, without.days);
    assert!(!with.days.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_pass_comes_to_verified_unknown_then_contradicted() {
    let clean = tokens::Check {
        events: 2,
        keyed: true,
        monotone: true,
        ..tokens::Check::NONE
    };
    let bad = tokens::Check {
        events: 1,
        keyed: false,
        monotone: true,
        ..tokens::Check::NONE
    };
    // No file held a count: nothing kept (a turn still running, only task_started lines).
    assert_eq!(pass_outcome(&[], None), Outcome::Void);
    assert_eq!(pass_outcome(&[tokens::Check::NONE], None), Outcome::Void);
    // Any clean file: verified, whatever the others say.
    assert_eq!(pass_outcome(&[bad, clean], None), Outcome::Verified);
    assert_eq!(
        pass_outcome(&[clean], Some(&record(Some(Outcome::Contradicted)))),
        Outcome::Verified
    );
    // The first failed pass is unknown; the second in a row contradicted, and so on.
    assert_eq!(pass_outcome(&[bad], None), Outcome::Unknown);
    assert_eq!(
        pass_outcome(&[bad], Some(&record(Some(Outcome::Verified)))),
        Outcome::Unknown
    );
    assert_eq!(
        pass_outcome(
            &[bad, tokens::Check::NONE],
            Some(&record(Some(Outcome::Unknown)))
        ),
        Outcome::Contradicted
    );
    assert_eq!(
        pass_outcome(&[bad], Some(&record(Some(Outcome::Contradicted)))),
        Outcome::Contradicted
    );
}

#[test]
fn the_cards_route_follows_the_standing_and_the_last_pass() {
    let last = |outcome| record(Some(outcome));
    // v0.6.26's answers where the measurement settled it, whatever was seen here.
    for seen in [
        None,
        Some(last(Outcome::Contradicted)),
        Some(last(Outcome::Verified)),
    ] {
        assert_eq!(
            route_here(Standing::FailHere, seen.as_ref(), true),
            "lifetime"
        );
        assert_eq!(route_here(Standing::Pass, seen.as_ref(), true), "per_day");
        assert_eq!(
            route_here(Standing::FailHere, seen.as_ref(), false),
            "lifetime"
        );
        assert_eq!(route_here(Standing::Pass, seen.as_ref(), false), "per_day");
    }
    for standing in [Standing::FailElsewhere, Standing::Unsettled] {
        assert_eq!(route_here(standing, None, true), "per_day");
        assert_eq!(
            route_here(standing, Some(&last(Outcome::Verified)), true),
            "per_day"
        );
        assert_eq!(
            route_here(standing, Some(&last(Outcome::Unknown)), true),
            "per_day"
        );
        assert_eq!(
            route_here(standing, Some(&last(Outcome::Contradicted)), true),
            "lifetime"
        );
    }
    // Evidence that cannot be read: v0.6.26's route (a FAIL made anywhere narrows; none read per day).
    assert_eq!(route_here(Standing::FailElsewhere, None, false), "lifetime");
    assert_eq!(route_here(Standing::Unsettled, None, false), "per_day");
}

#[test]
fn two_failed_passes_narrow_one_engine_and_a_clean_one_widens_it_again() {
    let proof = LocalProof::new(Box::new(MemoryFile::default()));
    let bad = [tokens::Check {
        events: 3,
        keyed: true,
        monotone: false,
        ..tokens::Check::NONE
    }];
    let clean = [tokens::Check {
        events: 1,
        keyed: true,
        monotone: true,
        ..tokens::Check::NONE
    }];
    let pass = |engine: &str, checks: &[tokens::Check], at: f64| {
        let record = proof.record(ROUTE, engine, at);
        let outcome = pass_outcome(checks, record.as_ref());
        proof.record_outcome(ROUTE, engine, outcome, at);
        route_here(
            Standing::FailElsewhere,
            proof.record(ROUTE, engine, at).as_ref(),
            proof.readable(),
        )
    };
    assert_eq!(pass(ENGINE, &bad, T0), "per_day");
    assert_eq!(pass(ENGINE, &bad, T0 + 600.0), "lifetime");
    assert_eq!(pass(ENGINE, &bad, T0 + 1200.0), "lifetime");
    // A newer engine starts afresh.
    assert_eq!(
        route_here(
            Standing::FailElsewhere,
            proof.record(ROUTE, NEWER, T0).as_ref(),
            true
        ),
        "per_day"
    );
    assert_eq!(pass(NEWER, &bad, T0 + 1300.0), "per_day");
    // A clean pass widens the first again; a pass with nothing to tell changes nothing.
    assert_eq!(pass(ENGINE, &clean, T0 + 1800.0), "per_day");
    assert_eq!(pass(ENGINE, &[tokens::Check::NONE], T0 + 2400.0), "per_day");
    let kept = proof.record(ROUTE, ENGINE, T0).expect("record");
    assert_eq!((kept.verified, kept.contradicted, kept.unknown), (1, 2, 1));
    assert_eq!(kept.last, Some(Outcome::Verified));
}
