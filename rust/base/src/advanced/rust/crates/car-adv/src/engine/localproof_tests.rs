//! `localproof`'s own tests (seat nu2): the maintainer's rules over every input, the file's lessons (REVIEW-gf GFR-2, GFR-3,
//! GFR-3n), the caps and the statement field.

use super::*;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const OLDER: &str = "codex-cli 0.167.0-alpha.3.2";

fn memory() -> LocalProof {
    LocalProof::new(Box::new(MemoryFile::default()))
}

fn shared() -> (std::sync::Arc<MemoryFile>, LocalProof) {
    let file = std::sync::Arc::new(MemoryFile::default());
    let proof = LocalProof::new(Box::new(Shared(std::sync::Arc::clone(&file))));
    (file, proof)
}

/// A file two processes (two `LocalProof`s, one after the other) see: a restart.
struct Shared(std::sync::Arc<MemoryFile>);

impl ProofFile for Shared {
    fn read(&self) -> Option<Value> {
        self.0.read()
    }
    fn present(&self) -> bool {
        self.0.present()
    }
    fn write(&self, value: &Value) -> bool {
        self.0.write(value)
    }
}

fn table(rows: &[(Measurement, Verdict, &str)]) -> Table {
    rows.iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

fn record(route: Route, streak: i64) -> Record {
    Record {
        route,
        engine: ENGINE.into(),
        verified: streak + 2,
        contradicted: 1,
        unknown: 1,
        streak,
        last: Some(Outcome::Verified),
        last_at: Some(T0),
    }
}

fn text_of_file(file: &MemoryFile) -> String {
    file.text.lock().unwrap().clone().unwrap_or_default()
}

#[test]
fn the_routes_are_shipped_capabilities_never_hidden_ones_each_with_its_narrowing() {
    let shipped = crate::registry::definitions();
    let hidden: Vec<String> = crate::registry::waiting()
        .into_iter()
        .map(|(definition, _)| definition.id)
        .collect();
    let mut names = std::collections::BTreeSet::new();
    for def in ROUTES {
        assert!(names.insert(def.name), "{} twice", def.name);
        assert_eq!(Route::parse(def.name), Some(def.route));
        assert_eq!(def.route.def(), def);
        assert!(
            !hidden.iter().any(|id| id == def.capability),
            "{} is hidden",
            def.capability
        );
        let definition = shipped
            .iter()
            .find(|each| each.id == def.capability)
            .unwrap_or_else(|| panic!("{} is not shipped", def.capability));
        // Its measurement narrows it: the registry's part, or #70's Goal try (M2b, the beta's part of goal_continuation).
        assert!(
            definition.narrowed_by.contains(&def.measurement)
                || (def.capability == "goal_continuation" && def.measurement == Measurement::M2b),
            "{}",
            def.name
        );
    }
    // Every registry part is a route here (the seven of NARROW-TRY-DESIGN), and nothing else but the Goal try.
    let parts: usize = shipped.iter().map(|each| each.narrowed_by.len()).sum();
    assert_eq!(ROUTES.len(), parts + 1);
    assert_eq!(Route::of("keep_going"), vec![Route::KeepGoingFullCount]);
    assert!(Route::of("codex_retry_settings").is_empty());
    assert!(Route::of("no_such").is_empty());
    assert_eq!(Route::parse("keep_going"), None);
    // The gates the maintainer chose: Q-C revised 2026-12-04 (tried at once, verified), K elsewhere evidence decides, Q-E/Q-B
    // self-checked.
    assert_eq!(Route::ResetCreditAutoSpend.def().gate, Gate::Tried);
    assert_eq!(
        Route::KeepGoingFullCount.def().gate,
        Gate::Evidence { k: K }
    );
    assert_eq!(K, 3);
    for route in [
        Route::ParallelWorkers,
        Route::PromptQueueAfterTurn,
        Route::SubagentFollowUp,
        Route::AnalyticsPerDay,
        Route::AccountSwitchButton,
        Route::GoalChannel,
    ] {
        assert_eq!(route.def().gate, Gate::SelfChecked, "{route:?}");
    }
}

#[test]
fn standing_reads_the_table_as_the_tags_verdict_with_q_b_naming_a_fail_elsewhere() {
    let m = Measurement::Mk;
    let empty = Table::new();
    assert_eq!(standing(m, Some(ENGINE), &empty), Standing::Unsettled);
    assert_eq!(standing(m, None, &empty), Standing::Unsettled);
    let pass_here = table(&[(m, Verdict::Pass, ENGINE)]);
    assert_eq!(standing(m, Some(ENGINE), &pass_here), Standing::Pass);
    assert_eq!(standing(m, Some(OLDER), &pass_here), Standing::Unsettled);
    assert_eq!(standing(m, None, &pass_here), Standing::Unsettled);
    let fail_here = table(&[(m, Verdict::Fail, ENGINE)]);
    assert_eq!(standing(m, Some(ENGINE), &fail_here), Standing::FailHere);
    let fail_older = table(&[(m, Verdict::Fail, OLDER)]);
    assert_eq!(
        standing(m, Some(ENGINE), &fail_older),
        Standing::FailElsewhere
    );
    // Where the engine in force cannot be told, a FAIL cannot be called another engine's: it narrows.
    assert_eq!(standing(m, None, &fail_older), Standing::FailHere);
    let blocked = table(&[(m, Verdict::Blocked, ENGINE)]);
    assert_eq!(standing(m, Some(ENGINE), &blocked), Standing::Unsettled);
    // Another measurement's row says nothing of this one.
    assert_eq!(
        standing(
            m,
            Some(ENGINE),
            &table(&[(Measurement::Mq, Verdict::Fail, ENGINE)])
        ),
        Standing::Unsettled
    );
    // What v0.6.26's `arming.verdict` answers for each: "fail" on whichever Codex, "pass" on the engine in force only.
    for (table, engine) in [
        (&empty, Some(ENGINE)),
        (&pass_here, Some(ENGINE)),
        (&pass_here, Some(OLDER)),
        (&fail_here, Some(ENGINE)),
        (&fail_older, Some(ENGINE)),
        (&fail_older, None),
        (&blocked, Some(ENGINE)),
    ] {
        let tag = match table.get(&m) {
            Some((Verdict::Fail, _)) => Some("fail"),
            Some((Verdict::Pass, on)) if engine == Some(on.as_str()) => Some("pass"),
            _ => None,
        };
        assert_eq!(standing(m, engine, table).tag_verdict(), tag);
    }
}

#[test]
fn decide_keeps_the_owners_rules_over_every_input() {
    let route = Route::KeepGoingFullCount;
    let open = record(route, 3);
    let short = record(route, 2);
    // A PASS here is v0.6.26's wide route whatever the file says; a FAIL here is narrow whatever it says (never overridden).
    for (record, readable) in [(None, true), (Some(&open), true), (Some(&open), false)] {
        assert_eq!(
            decide(route, Standing::Pass, Some(ENGINE), record, readable),
            Decision {
                wide: true,
                because: Because::Measured
            }
        );
        assert_eq!(
            decide(route, Standing::FailHere, Some(ENGINE), record, readable),
            Decision {
                wide: false,
                because: Because::FailedHere
            }
        );
    }
    for standing in [Standing::Unsettled, Standing::FailElsewhere] {
        // K in a row opens it (Q-A; Q-B for a FAIL made on an older engine).
        assert_eq!(
            decide(route, standing, Some(ENGINE), Some(&open), true),
            Decision {
                wide: true,
                because: Because::Verified
            }
        );
        // One short of K, or none at all: the narrow route.
        for record in [Some(&short), None] {
            assert_eq!(
                decide(route, standing, Some(ENGINE), record, true),
                Decision {
                    wide: false,
                    because: Because::NotYet
                }
            );
        }
        // An unreadable file closes it, whatever it held.
        assert_eq!(
            decide(route, standing, Some(ENGINE), Some(&open), false),
            Decision {
                wide: false,
                because: Because::Unreadable
            }
        );
        // No engine: nothing can be keyed to it.
        assert_eq!(
            decide(route, standing, None, Some(&open), true).because,
            Because::NoEngine
        );
        // Another engine's or another route's record never opens this one.
        let mut elsewhere = open.clone();
        elsewhere.engine = OLDER.into();
        assert!(!decide(route, standing, Some(ENGINE), Some(&elsewhere), true).wide);
        let mut other = open.clone();
        other.route = Route::ResetCreditAutoSpend;
        assert!(!decide(route, standing, Some(ENGINE), Some(&other), true).wide);
        // A self-checked route needs no evidence: wide at once, even with the file unreadable and no engine.
        for engine in [Some(ENGINE), None] {
            assert_eq!(
                decide(Route::ParallelWorkers, standing, engine, None, false),
                Decision {
                    wide: true,
                    because: Because::SelfChecked
                }
            );
        }
    }
    // reset_credit opens on one verified spend (Q-C).
    assert!(
        decide(
            Route::ResetCreditAutoSpend,
            Standing::Unsettled,
            Some(ENGINE),
            Some(&record(Route::ResetCreditAutoSpend, 1)),
            true
        )
        .wide
    );
    assert!(
        !decide(
            Route::ResetCreditAutoSpend,
            Standing::Unsettled,
            Some(ENGINE),
            Some(&record(Route::ResetCreditAutoSpend, 0)),
            true
        )
        .wide
    );
}

#[test]
fn k_verified_outcomes_open_a_route_one_contradiction_or_unknown_closes_it_and_k_more_reopen_it() {
    let proof = memory();
    let route = Route::KeepGoingFullCount;
    let wide = |proof: &LocalProof, at: f64| {
        proof
            .decide(route, Standing::Unsettled, Some(ENGINE), at)
            .wide
    };
    assert!(!wide(&proof, T0));
    for (step, at) in [(1, T0 + 1.0), (2, T0 + 2.0)] {
        assert!(proof.record_outcome(route, ENGINE, Outcome::Verified, at));
        assert!(!wide(&proof, at), "{step}");
    }
    assert!(proof.record_outcome(route, ENGINE, Outcome::Verified, T0 + 3.0));
    assert!(wide(&proof, T0 + 3.0));
    // Void counts nothing and changes nothing.
    assert!(proof.record_outcome(route, ENGINE, Outcome::Void, T0 + 4.0));
    assert_eq!(
        proof.record(route, ENGINE, T0 + 4.0).unwrap().last_at,
        Some(T0 + 3.0)
    );
    for closing in [Outcome::Contradicted, Outcome::Unknown] {
        assert!(proof.record_outcome(route, ENGINE, closing, T0 + 5.0));
        assert!(!wide(&proof, T0 + 5.0), "{closing:?}");
        for _ in 0..2 {
            proof.record_outcome(route, ENGINE, Outcome::Verified, T0 + 6.0);
            assert!(!wide(&proof, T0 + 6.0));
        }
        proof.record_outcome(route, ENGINE, Outcome::Verified, T0 + 7.0);
        assert!(wide(&proof, T0 + 7.0), "{closing:?} then K");
    }
    let kept = proof.record(route, ENGINE, T0 + 8.0).unwrap();
    assert_eq!(
        (kept.verified, kept.contradicted, kept.unknown, kept.streak),
        (9, 1, 1, 3)
    );
    assert_eq!(kept.last, Some(Outcome::Verified));
    // The engine in force alone: a newer engine starts narrow; the older one's record is kept apart.
    assert!(
        !proof
            .decide(route, Standing::Unsettled, Some("codex-cli 0.172.0"), T0)
            .wide
    );
    // A FAIL here, or the engine unknown, is never opened by the record; a PASS needs none.
    assert!(
        !proof
            .decide(route, Standing::FailHere, Some(ENGINE), T0)
            .wide
    );
    assert!(!proof.decide(route, Standing::Unsettled, None, T0).wide);
    assert!(
        proof
            .decide(route, Standing::FailElsewhere, Some(ENGINE), T0)
            .wide
    );
}

#[test]
fn the_file_round_trips_and_keeps_no_token() {
    let (file, proof) = shared();
    let said = "019a-conversation-0001 continue with the plan";
    assert!(proof.begin(said, Route::ResetCreditAutoSpend, ENGINE, T0));
    assert_eq!(proof.in_flight(T0), 1);
    // The same token twice is refused (one attempt per token): `said` is the token, a conversation and its words.
    assert!(!proof.begin(said, Route::ResetCreditAutoSpend, ENGINE, T0));
    let text = text_of_file(&file);
    assert!(!text.contains("019a") && !text.contains("plan"), "{text}");
    assert!(text.contains(&key_of(said)));
    assert!(proof.settle(said, Outcome::Verified, T0 + 30.0));
    assert!(
        !proof.settle(said, Outcome::Verified, T0 + 31.0),
        "settled once"
    );
    assert_eq!(proof.in_flight(T0 + 31.0), 0);
    let read = Proofs::parse(&file.read().unwrap()).unwrap();
    assert_eq!(read.records.len(), 1);
    assert_eq!(read.records[0].route, Route::ResetCreditAutoSpend);
    assert_eq!((read.records[0].verified, read.records[0].streak), (1, 1));
    assert_eq!(read.records[0].last_at, Some(T0 + 30.0));
    assert_eq!(Proofs::parse(&read.value()), Some(read.clone()));
    let text = text_of_file(&file);
    assert!(text.contains(FORMAT) && !text.contains("019a"), "{text}");
    assert!(
        proof
            .decide(
                Route::ResetCreditAutoSpend,
                Standing::Unsettled,
                Some(ENGINE),
                T0 + 32.0
            )
            .wide
    );
}

#[test]
fn an_attempt_left_by_an_earlier_process_ends_unknown_and_closes_the_route() {
    // GFR-2's lesson: the outcome of an attempt on a WIDE route is lost (a restart, a failed write) - the next process
    // must not find the route still open.
    let (file, first) = shared();
    let route = Route::KeepGoingFullCount;
    for at in 0..3 {
        first.record_outcome(route, ENGINE, Outcome::Verified, T0 + f64::from(at));
    }
    assert!(
        first
            .decide(route, Standing::Unsettled, Some(ENGINE), T0 + 3.0)
            .wide
    );
    assert!(first.begin("turn-9", route, ENGINE, T0 + 4.0));
    drop(first);
    let second = LocalProof::new(Box::new(Shared(std::sync::Arc::clone(&file))));
    assert!(
        !second
            .decide(route, Standing::Unsettled, Some(ENGINE), T0 + 10.0)
            .wide
    );
    let kept = second.record(route, ENGINE, T0 + 10.0).unwrap();
    assert_eq!((kept.unknown, kept.streak), (1, 0));
    assert_eq!(second.in_flight(T0 + 10.0), 0);
    // The ending reached the file at once.
    let read = Proofs::parse(&file.read().unwrap()).unwrap();
    assert!(read.pending.is_empty());
    assert_eq!(read.record(route, ENGINE).unwrap().unknown, 1);
    // The earlier process's token means nothing now.
    assert!(!second.settle("turn-9", Outcome::Verified, T0 + 11.0));
}

#[test]
fn an_attempt_past_its_life_ends_unknown_in_the_running_process() {
    let proof = memory();
    let route = Route::ResetCreditAutoSpend;
    assert!(proof.begin("rule-1", route, ENGINE, T0));
    assert_eq!(proof.in_flight(T0 + ENTRY_LIFE_SECONDS - 1.0), 1);
    assert_eq!(proof.in_flight(T0 + ENTRY_LIFE_SECONDS), 0);
    let kept = proof
        .record(route, ENGINE, T0 + ENTRY_LIFE_SECONDS)
        .unwrap();
    assert_eq!((kept.unknown, kept.last), (1, Some(Outcome::Unknown)));
    // A clock that moved back keeps an attempt in flight.
    assert!(proof.begin("rule-2", route, ENGINE, T0 + 100.0));
    assert_eq!(proof.in_flight(T0), 1);
}

#[test]
fn the_in_flight_cap_refuses_a_new_attempt_and_never_drops_one() {
    let proof = memory();
    for index in 0..IN_FLIGHT_LIMIT {
        assert!(proof.begin(&format!("t-{index}"), Route::KeepGoingFullCount, ENGINE, T0));
    }
    assert!(!proof.begin("one more", Route::KeepGoingFullCount, ENGINE, T0));
    assert_eq!(proof.in_flight(T0), IN_FLIGHT_LIMIT);
    // Every attempt in flight is still there to settle.
    for index in 0..IN_FLIGHT_LIMIT {
        assert!(
            proof.settle(&format!("t-{index}"), Outcome::Void, T0),
            "{index}"
        );
    }
    assert!(proof.begin("one more", Route::KeepGoingFullCount, ENGINE, T0));
    // Void counted nothing.
    assert!(
        proof
            .record(Route::KeepGoingFullCount, ENGINE, T0)
            .is_none()
    );
    // A file holding more attempts than the cap is no file this module wrote: refused.
    let mut many = Proofs::default();
    for index in 0..=IN_FLIGHT_LIMIT {
        many.pending.push(Attempt {
            key: key_of(&format!("x-{index}")),
            route: Route::KeepGoingFullCount,
            engine: ENGINE.into(),
            at: T0,
        });
    }
    assert_eq!(Proofs::parse(&many.value()), None);
}

#[test]
fn the_engines_cap_drops_the_engine_moved_longest_ago_whole_which_only_closes_routes() {
    let proof = memory();
    for index in 0..ENGINES_LIMIT {
        let engine = format!("codex-cli 0.{index}.0");
        for route in [Route::KeepGoingFullCount, Route::ResetCreditAutoSpend] {
            for _ in 0..3 {
                proof.record_outcome(route, &engine, Outcome::Verified, T0 + index as f64);
            }
        }
    }
    // Engine 0 moves again: engine 1 is now the one moved longest ago.
    proof.record_outcome(
        Route::KeepGoingFullCount,
        "codex-cli 0.0.0",
        Outcome::Verified,
        T0 + 50.0,
    );
    assert!(proof.begin(
        "in flight on 1",
        Route::KeepGoingFullCount,
        "codex-cli 0.1.0",
        T0 + 51.0
    ));
    proof.record_outcome(
        Route::KeepGoingFullCount,
        "codex-cli 9.0.0",
        Outcome::Verified,
        T0 + 60.0,
    );
    let held = proof.proofs(T0 + 60.0);
    let engines = held.engines();
    assert_eq!(engines.len(), ENGINES_LIMIT);
    assert!(!engines.contains(&"codex-cli 0.1.0"));
    assert!(engines.contains(&"codex-cli 0.0.0"));
    // keep_going's route closes on the dropped engine; reset_credit's tried route reads it UNTRIED again (it was PROVEN:
    // nothing it opens was not open before, and its next spend there is verified as a try).
    assert!(
        !proof
            .decide(
                Route::KeepGoingFullCount,
                Standing::Unsettled,
                Some("codex-cli 0.1.0"),
                T0 + 60.0
            )
            .wide
    );
    assert_eq!(
        proof
            .decide(
                Route::ResetCreditAutoSpend,
                Standing::Unsettled,
                Some("codex-cli 0.1.0"),
                T0 + 60.0
            )
            .because,
        Because::Untried
    );
    for route in [Route::KeepGoingFullCount, Route::ResetCreditAutoSpend] {
        assert!(
            proof
                .decide(
                    route,
                    Standing::Unsettled,
                    Some("codex-cli 0.2.0"),
                    T0 + 60.0
                )
                .wide
        );
    }
    // The attempt in flight on the dropped engine was not dropped.
    assert_eq!(held.pending.len(), 1);
    assert!(proof.settle("in flight on 1", Outcome::Contradicted, T0 + 61.0));
}

#[test]
fn a_damaged_or_unreadable_file_is_refused_never_overwritten_and_closes_every_evidence_route() {
    let damaged = [
        "{not json",
        "null",
        "[]",
        "{}",
        r#"{"format": "car-local-proof/2", "records": [], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": {}, "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [], "pending": [{"key": "x"}]}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going", "engine": "e", "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "e", "verified": 2, "contradicted": 0, "unknown": 0, "streak": 3}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "e", "verified": -1, "contradicted": 0, "unknown": 0, "streak": 0}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "e", "verified": 3.0, "contradicted": 0, "unknown": 0, "streak": 3}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "", "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "e", "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3, "last": "worked"}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [{"route": "keep_going.full_count", "engine": "e", "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3}, {"route": "keep_going.full_count", "engine": "e", "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3}], "pending": []}"#,
        r#"{"format": "car-local-proof/1", "records": [], "pending": [{"key": "0123456789ABCDEF0123456789abcdef", "route": "keep_going.full_count", "engine": "e", "at": 1}]}"#,
        r#"{"format": "car-local-proof/1", "records": [], "pending": [{"key": "0123456789abcdef0123456789abcdef", "route": "keep_going.full_count", "engine": "e", "at": true}]}"#,
    ];
    for text in damaged {
        let file = std::sync::Arc::new(MemoryFile::default());
        *file.text.lock().unwrap() = Some(text.to_owned());
        assert_eq!(peek(&Shared(std::sync::Arc::clone(&file))), None, "{text}");
        let proof = LocalProof::new(Box::new(Shared(std::sync::Arc::clone(&file))));
        assert_eq!(
            proof.decide(
                Route::KeepGoingFullCount,
                Standing::Unsettled,
                Some("e"),
                T0
            ),
            Decision {
                wide: false,
                because: Because::Unreadable
            },
            "{text}"
        );
        assert!(!proof.readable());
        assert!(!proof.record_outcome(Route::KeepGoingFullCount, "e", Outcome::Verified, T0));
        assert!(!proof.begin("t", Route::KeepGoingFullCount, "e", T0));
        assert_eq!(proof.in_flight(T0), 0, "nothing held for a refused file");
        assert_eq!(
            file.writes.load(Ordering::SeqCst),
            0,
            "never overwritten: {text}"
        );
        assert_eq!(text_of_file(&file), text);
        // A PASS here and a self-checked route are not the file's to decide.
        assert!(
            proof
                .decide(Route::KeepGoingFullCount, Standing::Pass, Some("e"), T0)
                .wide
        );
        assert!(
            proof
                .decide(Route::ParallelWorkers, Standing::Unsettled, Some("e"), T0)
                .wide
        );
    }
    // A missing file is the empty one, written at the first outcome.
    let file = std::sync::Arc::new(MemoryFile::default());
    assert_eq!(
        peek(&Shared(std::sync::Arc::clone(&file))),
        Some(Proofs::default())
    );
    let proof = LocalProof::new(Box::new(Shared(std::sync::Arc::clone(&file))));
    assert!(proof.record_outcome(Route::KeepGoingFullCount, "e", Outcome::Verified, T0));
    assert!(proof.readable());
    assert_eq!(file.writes.load(Ordering::SeqCst), 1);
}

#[test]
fn one_failed_write_closes_every_evidence_route_until_the_process_restarts() {
    let (file, proof) = shared();
    let route = Route::KeepGoingFullCount;
    for at in 0..3 {
        assert!(proof.record_outcome(route, ENGINE, Outcome::Verified, T0 + f64::from(at)));
    }
    assert!(
        proof
            .decide(route, Standing::Unsettled, Some(ENGINE), T0)
            .wide
    );
    file.refuse.store(true, Ordering::SeqCst);
    assert!(!proof.record_outcome(route, ENGINE, Outcome::Verified, T0 + 4.0));
    assert!(!proof.readable());
    assert_eq!(
        proof
            .decide(route, Standing::Unsettled, Some(ENGINE), T0 + 5.0)
            .because,
        Because::Unreadable
    );
    assert!(!proof.begin("t", route, ENGINE, T0 + 5.0));
    // Even once writes succeed again, this process stays closed (its memory may be ahead of the file).
    file.refuse.store(false, Ordering::SeqCst);
    assert!(
        !proof
            .decide(route, Standing::Unsettled, Some(ENGINE), T0 + 6.0)
            .wide
    );
    // A begin whose own write fails is refused: the caller takes the narrow route.
    let (file, proof) = shared();
    file.refuse.store(true, Ordering::SeqCst);
    assert!(!proof.begin("t", route, ENGINE, T0));
}

#[test]
fn an_engine_that_is_no_version_line_keeps_nothing() {
    let proof = memory();
    for engine in ["", "codex\ncli", &"x".repeat(201)] {
        assert!(!proof.record_outcome(Route::KeepGoingFullCount, engine, Outcome::Verified, T0));
        assert!(!proof.begin("t", Route::KeepGoingFullCount, engine, T0));
    }
    assert!(proof.proofs(T0).records.is_empty());
    // Unicode and the longest line are kept.
    let long = "é".repeat(200);
    assert!(proof.record_outcome(Route::KeepGoingFullCount, &long, Outcome::Verified, T0));
    assert!(proof.record(Route::KeepGoingFullCount, &long, T0).is_some());
}

#[test]
fn the_statement_field_shows_only_what_was_seen_on_the_engine_in_force() {
    let mut proofs = Proofs::default();
    // Nothing seen: no field at all (the statement stays v0.6.26's key for key).
    for capability in [
        "keep_going",
        "reset_credit",
        "goal_continuation",
        "crash_restart",
        "no_such",
    ] {
        assert_eq!(
            statement_field(capability, Some(ENGINE), &Table::new(), Some(&proofs)),
            None,
            "{capability}"
        );
    }
    proofs.count(Route::KeepGoingFullCount, OLDER, Outcome::Verified, T0);
    // Another engine's record is not this one's.
    assert_eq!(
        statement_field("keep_going", Some(ENGINE), &Table::new(), Some(&proofs)),
        None
    );
    assert_eq!(
        statement_field("keep_going", None, &Table::new(), Some(&proofs)),
        None
    );
    for at in 0..3 {
        proofs.count(
            Route::KeepGoingFullCount,
            ENGINE,
            Outcome::Verified,
            T0 + f64::from(at),
        );
    }
    let field = |table: &Table, proofs: Option<&Proofs>| {
        let found = statement_field("keep_going", Some(ENGINE), table, proofs).unwrap();
        car_machine::json::to_string(&found, &car_machine::json::Options::wire()).unwrap()
    };
    assert_eq!(
        field(&Table::new(), Some(&proofs)),
        r#"{"engine": "codex-cli 0.171.0", "readable": true, "routes": [{"route": "keep_going.full_count", "measurement": "mk", "standing": "unsettled", "wide": true, "because": "verified_here", "needed": 3, "verified": 3, "contradicted": 0, "unknown": 0, "streak": 3, "last": "verified", "last_at": 1788628002.0}]}"#
    );
    // A FAIL made here: shown narrow, never opened by the record.
    let here = table(&[(Measurement::Mk, Verdict::Fail, ENGINE)]);
    assert!(
        field(&here, Some(&proofs))
            .contains(r#""standing": "fail_here", "wide": false, "because": "failed_here""#)
    );
    // A FAIL made on an older engine: Q-B, the record decides.
    let older = table(&[(Measurement::Mk, Verdict::Fail, OLDER)]);
    assert!(
        field(&older, Some(&proofs))
            .contains(r#""standing": "fail_elsewhere", "wide": true, "because": "verified_here""#)
    );
    // A file that cannot be read: shown, closed, no counts.
    let unreadable = field(&Table::new(), None);
    assert!(unreadable.contains(r#""readable": false"#), "{unreadable}");
    assert!(
        unreadable
            .contains(r#""wide": false, "because": "unreadable", "needed": 3, "verified": 0"#)
    );
    // Content-free: the engine's version, route names, words, counts and a time - nothing else.
    for key in ["conversation", "thread", "text", "path", "account"] {
        assert!(!field(&Table::new(), Some(&proofs)).contains(key), "{key}");
    }
    assert!(shows("goal_continuation", None, None));
    assert!(!shows("crash_restart", None, None));
}

#[test]
fn the_real_file_is_written_in_the_advanced_folder_and_a_damaged_one_is_left_alone() {
    let scratch = std::env::temp_dir().join(format!(
        "car-v0627-nu2-localproof-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let home = scratch.to_string_lossy().into_owned();
    let paths = Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, std::sync::Arc::new(NoLinks)),
    )
    .unwrap();
    let written = Path::new(&paths.advanced_dir).join(FILE);
    let reader = RealFile {
        paths: paths.clone(),
    };
    assert_eq!(peek(&reader), Some(Proofs::default()));
    let proof = LocalProof::real(&paths);
    assert!(proof.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, T0));
    assert!(written.is_file());
    let again = LocalProof::real(&paths);
    assert_eq!(
        again
            .record(Route::KeepGoingFullCount, ENGINE, T0)
            .map(|record| record.verified),
        Some(1)
    );
    assert_eq!(peek(&reader).unwrap().records.len(), 1);
    std::fs::write(&written, b"\xff\xfe damaged").unwrap();
    assert_eq!(peek(&reader), None);
    let damaged = LocalProof::real(&paths);
    assert!(!damaged.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, T0));
    assert!(!damaged.readable());
    assert_eq!(std::fs::read(&written).unwrap(), b"\xff\xfe damaged");
    // Too large is damaged too.
    std::fs::write(&written, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
    assert_eq!(peek(&reader), None);
    std::fs::remove_file(&written).unwrap();
    let fresh = LocalProof::real(&paths);
    assert!(fresh.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, T0));
    assert!(fresh.readable());
    let _ = std::fs::remove_dir_all(&scratch);
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

#[test]
fn a_tried_route_is_wide_untried_and_proven_and_narrow_after_a_contradiction_or_an_unknown() {
    let route = Route::ResetCreditAutoSpend;
    let fresh = |last: Option<Outcome>, streak: i64| Record {
        route,
        engine: ENGINE.into(),
        verified: streak,
        contradicted: i64::from(last == Some(Outcome::Contradicted)),
        unknown: i64::from(last == Some(Outcome::Unknown)),
        streak,
        last,
        last_at: last.map(|_| T0),
    };
    for standing in [Standing::Unsettled, Standing::FailElsewhere] {
        // UNTRIED: nothing recorded on this engine (another engine's record says nothing of it).
        let mut elsewhere = fresh(Some(Outcome::Contradicted), 0);
        elsewhere.engine = OLDER.into();
        for record in [None, Some(&elsewhere)] {
            assert_eq!(
                decide(route, standing, Some(ENGINE), record, true),
                Decision {
                    wide: true,
                    because: Because::Untried
                }
            );
        }
        // PROVEN: one verified outcome in a row.
        assert_eq!(
            decide(
                route,
                standing,
                Some(ENGINE),
                Some(&fresh(Some(Outcome::Verified), 1)),
                true
            )
            .because,
            Because::Verified
        );
        // NARROWED: a contradiction or an unknown since.
        for last in [Outcome::Contradicted, Outcome::Unknown] {
            assert_eq!(
                decide(
                    route,
                    standing,
                    Some(ENGINE),
                    Some(&fresh(Some(last), 0)),
                    true
                ),
                Decision {
                    wide: false,
                    because: Because::NotYet
                }
            );
        }
        // Never untried with the file unreadable or no engine.
        assert_eq!(
            decide(route, standing, Some(ENGINE), None, false).because,
            Because::Unreadable
        );
        assert_eq!(
            decide(route, standing, None, None, true).because,
            Because::NoEngine
        );
    }
    // A FAIL here and a PASS here are v0.6.26's whatever is recorded.
    assert!(!decide(route, Standing::FailHere, Some(ENGINE), None, true).wide);
    assert_eq!(
        decide(route, Standing::Pass, Some(ENGINE), None, true).because,
        Because::Measured
    );
    assert_eq!(Because::Untried.as_str(), "untried");
}

#[test]
fn the_engines_cap_keeps_an_engine_whose_tried_route_is_narrowed() {
    let proof = memory();
    let route = Route::ResetCreditAutoSpend;
    // The oldest engine was NARROWED by a contradiction; eight newer engines follow.
    proof.record_outcome(route, "codex-cli 0.0.0", Outcome::Contradicted, T0);
    for index in 1..=ENGINES_LIMIT {
        proof.record_outcome(
            route,
            &format!("codex-cli 0.{index}.0"),
            Outcome::Verified,
            T0 + index as f64,
        );
    }
    let held = proof.proofs(T0 + 100.0);
    assert_eq!(held.engines().len(), ENGINES_LIMIT);
    assert!(
        held.engines().contains(&"codex-cli 0.0.0"),
        "the narrowed engine is kept"
    );
    assert!(
        !held.engines().contains(&"codex-cli 0.1.0"),
        "the oldest other engine went"
    );
    assert!(
        !proof
            .decide(
                route,
                Standing::Unsettled,
                Some("codex-cli 0.0.0"),
                T0 + 100.0
            )
            .wide
    );
    // Where every engine is narrowed, the oldest goes anyway (the cap holds).
    let all = memory();
    for index in 0..=ENGINES_LIMIT {
        all.record_outcome(
            route,
            &format!("codex-cli 1.{index}.0"),
            Outcome::Unknown,
            T0 + index as f64,
        );
    }
    let kept = all.proofs(T0 + 100.0);
    assert_eq!(kept.engines().len(), ENGINES_LIMIT);
    assert!(!kept.engines().contains(&"codex-cli 1.0.0"));
}
