//! Parity tests for engine gate blocking, usage probe outcomes, and mixed progress/transient chains.
use crate::{
    app::{EVENING, Error, GEMINI, Talk, id},
    control::control_at,
    evening::{Evening, NoLinks, Paths as TestOs, RESET, Rig, text},
    world::Scene,
};
use antigravity_io::meter::Reading;
use app_antigravity::quota::QuotaReason;
use car_appjoin::{AppBackend, Backend};
use car_engine::{Engine, Given};
use car_machine::json::{self, Value};
use car_policy::plug::Guarded;
use car_store::{Options, Store};
use std::{cell::Cell, fs, rc::Rc, sync::Arc};

const CONFIG: &str = "config";

/// Engine gate holds incompatible/unknown versions and missing home lock, follows relay replacement, and guards retry-now.
#[test]
fn engine_gate_blocks_incompatible_unknown_home_lock_and_retry_now() {
    let evening = Evening::new("parity-gate");
    let mut rig = Rig::open(&evening, CONFIG);
    let gate = Rc::new(Cell::new("incompatible"));
    let locked = Rc::new(Cell::new(true));
    let (g, l) = (gate.clone(), locked.clone());
    rig.engine.engine_state = Box::new(move || Ok(Value::from(g.get())));
    rig.engine.home_lock = Box::new(move || Ok(l.get()));
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    let rec_id = text(&rig.records()[0], "interruption_id");

    // retry-now on a measured usage_limit stop stays behind reset_at.
    let control = control_at(&evening.files.scene.root, &evening.files.home());
    assert!(
        control
            .request_retry_now(&Value::from(rec_id.as_str()), "gui")
            .is_ok()
    );
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    assert!(evening.sent.borrow().is_empty());

    // Incompatible version holds with waiting_for_app / engine_incompatible.
    let Value::Float(due) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(due.max(RESET + 61.0) + 1.0);
    evening.beat();
    rig.tick();
    assert_eq!(rig.state(), "waiting_for_app");
    assert_eq!(text(&rig.records()[0], "last_error"), "engine_incompatible");
    assert!(evening.sent.borrow().is_empty());

    // Unknown version holds with engine_unknown.
    gate.set("unknown");
    let Value::Float(t) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(t + 1.0);
    evening.beat();
    rig.tick();
    assert_eq!(text(&rig.records()[0], "last_error"), "engine_unknown");

    // Missing home lock holds with home_lock_unavailable.
    gate.set("structurally_compatible");
    locked.set(false);
    let Value::Float(t) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(t + 1.0);
    evening.beat();
    rig.tick();
    assert_eq!(
        text(&rig.records()[0], "last_error"),
        "home_lock_unavailable"
    );

    // Relay replacement is seen without rebuilding the backend, and once lock returns the send goes once.
    let backend = AppBackend(rig.join.clone());
    let old = backend.app_identity().unwrap();
    let thread = evening.talk.borrow().id.as_str().to_owned();
    let now = t + 100.0;
    evening.clock.set(now);
    let new_beat = app_antigravity::relay::document::beat_document(
        app_antigravity::relay::document::Identity {
            pid: 2048,
            started_at: now,
        },
        now,
        "1",
    )
    .unwrap();
    fs::write(
        evening.files.scene.at("heartbeat.json"),
        new_beat.to_string(),
    )
    .unwrap();
    assert_ne!(backend.app_identity().unwrap(), old);
    assert_eq!(
        backend.loaded(&thread, &old).unwrap(),
        Value::from("unknown")
    );

    // Restore lock and let a compatible tick send once.
    locked.set(true);
    let Value::Float(t) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(t + 1.0);
    evening.beat();
    rig.tick();
    assert_eq!(evening.sent.borrow().len(), 1);
}

/// Due stop waits with no relay until heartbeat returns, then sends once; retry-now on a legacy keyless record skips desktop.
#[test]
fn due_stop_waits_for_relay_and_legacy_retry_now_skips_desktop() {
    let evening = Evening::new("parity-no-relay");
    evening.beats.set(false);
    let mut rig = Rig::open(&evening, CONFIG);
    let root = evening
        .files
        .scene
        .at("heartbeat.json")
        .parent()
        .unwrap()
        .to_path_buf();
    let clk = evening.clock.clone();
    rig.engine.engine_state = Box::new(move || {
        let st = antigravity_io::relay::status_in(&root, || clk.get());
        Ok(Value::from(if st.identity().is_some() {
            "structurally_compatible"
        } else {
            "unknown"
        }))
    });
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    let Value::Float(due) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(due.max(RESET + 61.0) + 1.0);
    rig.tick();
    assert_eq!(rig.state(), "waiting_for_app");
    assert!(evening.sent.borrow().is_empty());

    // Bring relay back: sends once and a second tick does not send again.
    let Value::Float(next) = rig.records()[0]["next_retry_at"] else {
        panic!()
    };
    evening.clock.set(next + 1.0);
    evening.beats.set(true);
    evening.beat();
    rig.tick();
    assert_eq!(evening.sent.borrow().len(), 1);
    rig.tick();
    assert_eq!(evening.sent.borrow().len(), 1);

    // Legacy keyless record (`home_key = ""`) is not touched by retry-now on the desktop engine.
    let legacy_id = format!("{:064x}", 999);
    let legacy_rec = json::from_str(&format!(
        r#"{{"interruption_id":"{legacy_id}","thread_id":"{}","turn_id":"0a1b2c3d-0009-7000-8000-000000000001",
            "ordinal":9,"started_at":{},"completed_at":{},"reset_at":{},
            "limit_type":"usage_limit","uncertain":false,"category":"usage_limit"}}"#,
        id(9).as_str(),
        EVENING - 10.0,
        EVENING,
        RESET
    ))
    .unwrap()
    .into_object()
    .unwrap();
    let reg = car_store::records::Register {
        home_key: "".into(),
        ..Default::default()
    };
    assert!(
        rig.store
            .register(&legacy_rec, EVENING + 1.0, &reg)
            .unwrap()
    );
    let control = control_at(&evening.files.scene.root, &evening.files.home());
    let before = evening.sent.borrow().len();
    assert!(
        control
            .request_retry_now(&Value::from(legacy_id.as_str()), "gui")
            .is_ok()
    );
    rig.tick();
    assert_eq!(evening.sent.borrow().len(), before);
    assert_eq!(
        text(&rig.store.get(&legacy_id).unwrap().unwrap(), "state"),
        "waiting_reset"
    );
}

/// Engine usage_wait maps Antigravity quota probe outcomes to usage_probe_broken_answer/start vs usage_unknown.
#[test]
fn usage_wait_records_probe_broken_reasons() {
    for (reason, expected) in [
        (
            QuotaReason::AgyOutputUnreadable,
            "usage_probe_broken_answer",
        ),
        (QuotaReason::AgyTimeout, "usage_probe_broken_start"),
        (QuotaReason::AgyMissing, "usage_unknown"),
        (QuotaReason::AgyFailed, "usage_unknown"),
    ] {
        let evening = Evening::new(&format!("parity-usage-{}", reason.as_str()));
        let mut talk = Talk::new(2, &[(EVENING - 900.0, None)]);
        talk.turn(EVENING + 30.0, "Go on.", Some(Error::Server(GEMINI)));
        evening.files.write(&talk);
        evening.talk.replace(talk);
        evening.clock.set(EVENING + 60.0);
        evening.beat();

        let state = evening.files.scene.root.join("state");
        fs::create_dir_all(&state).unwrap();
        let clock = evening.clock.clone();
        let store = Rc::new(
            Store::open_with(
                &state,
                Options {
                    migrate: true,
                    check: true,
                    clock: Box::new(move || clock.get()),
                    links: Arc::new(NoLinks),
                },
            )
            .unwrap(),
        );
        store.set_enabled(true, EVENING).unwrap();
        let parts = aar_product::desktop_parts(
            &evening.files.home(),
            &evening.files.scene.root,
            evening.clock.clone(),
            || Some(Vec::new()),
            move |now, _| Some(Reading::missing(reason, now)),
        )
        .unwrap();
        let (source, backend) = aar_product::joined(parts).unwrap();
        let key = evening.key();
        let clk = evening.clock.clone();
        let mut engine = Engine::new(
            Box::new(crate::store::EngineStore(store.clone(), None)),
            Box::new(source),
            Box::new(backend),
            Given {
                dispatch_lock: None,
                clock: Box::new(move || clk.get()),
                log: None,
                options: car_machine::json::Map::new(),
                notify: Some(Box::new(|_, _| Ok(()))),
                language: Some("en".into()),
                home_lock: Some(Box::new(|| Ok(true))),
                engine_state: Some(Box::new(|| Ok(Value::from("structurally_compatible")))),
                plug: Arc::new(Guarded::null()),
                connectivity: Some(Box::new(|| Ok(Value::Null))),
                home_key: key.clone(),
                open_store: false,
                once_words: None,
                draw: Box::new(|| 0.0),
                local: Box::new(crate::evening::Noon),
                environ: Box::new(|_| None),
                windows_languages: Box::new(Vec::new),
                os: Arc::new(TestOs),
            },
        );
        engine.default_home_key = key.clone();
        engine.tick().unwrap();
        // Advance past transient backoff so engine checks usage and enters waiting_for_usage.
        evening.clock.set(EVENING + 600.0);
        evening.beat();
        engine.tick().unwrap();
        let waiting = store
            .records_in(&["waiting_for_usage".into()], Some(&key))
            .unwrap();
        assert_eq!(waiting.len(), 1, "{reason:?}");
        assert_eq!(text(&waiting[0], "last_error"), expected, "{reason:?}");
    }
}

/// Mixed usage_limit (after progress) and transient chains spend links only on transient failures, while daily cap & 15m spacing hold.
#[test]
fn mixed_progress_usage_and_transient_chain_and_daily_pacing() {
    use car_policy::classify::gates::Limits;
    use car_store::{claims::Claim, records::Register};

    let scene = Scene::new("parity-chain");
    let store = Store::open_with(
        &scene.root,
        Options {
            migrate: false,
            check: true,
            clock: Box::new(|| EVENING),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap();
    store.set_enabled(true, EVENING).unwrap();
    let thread = id(1).as_str().to_owned();
    let limits = Limits {
        max_no_progress: 10.0,
        max_chain_continuations: 3.0,
        max_recovery_attempts: 10.0,
        max_chain_seconds: None,
        managed_max_recovery_attempts: None,
    };
    let mut at = EVENING;
    let key = |i: usize| format!("{:064x}", i + 1);
    let turn = |i: usize| format!("0a1b2c3d-0002-7000-8000-{i:012}");
    let reg_row = |i: usize, cat: &str, owner: Option<String>, now: f64| {
        let rec = json::from_str(&format!(
            r#"{{"interruption_id":"{}","thread_id":"{thread}","turn_id":"{}","ordinal":{i},
                "started_at":{},"completed_at":{},"reset_at":null,"limit_type":"x","uncertain":false,"category":"{cat}"}}"#,
            key(i),
            turn(i),
            now - 5.0,
            now
        ))
        .unwrap()
        .into_object()
        .unwrap();
        let opt = Register {
            state: "waiting_poll".into(),
            next_retry_at: Some(now),
            owner_id: owner,
            failed_turn_progress: if i == 0 {
                Value::Null
            } else {
                Value::Bool(true)
            },
            limits: Some(limits.clone()),
            ..Register::default()
        };
        store.register(&rec, now, &opt).unwrap();
    };

    // Root transient spends 1; usage limits after progress spend 0; 2nd & 3rd transients reach cap 3.
    let seq = [
        "server_5xx",
        "usage_limit",
        "usage_limit",
        "server_5xx",
        "usage_limit",
        "usage_limit",
        "server_5xx",
        "usage_limit",
    ];
    reg_row(0, seq[0], None, at);
    for (i, next_cat) in seq[1..].iter().enumerate() {
        at += 1000.0;
        let claim = Claim {
            limits: Some(limits.clone()),
            ..Claim::default()
        };
        assert!(
            store.reserve_detailed(&key(i), at, &claim).unwrap().0,
            "hop {i}"
        );
        assert!(
            store
                .correlate(&key(i), &turn(i + 1), at + 5.0, &Default::default())
                .unwrap()
        );
        let db = rusqlite::Connection::open(scene.root.join("state.sqlite")).unwrap();
        db.execute(
            "UPDATE interruptions SET state='recovered', last_error='progress_then_turn_failed', \
             submitted_at=?1, last_claim_at=?1, outcome_at=?1, recovery_turn_status='failed' WHERE interruption_id=?2",
            rusqlite::params![at + 10.0, key(i)],
        )
        .unwrap();
        reg_row(i + 1, next_cat, Some(key(i)), at + 20.0);
    }
    let counts: Vec<i64> = (0..seq.len())
        .map(|i| {
            let Value::Int(n) = &store.get(&key(i)).unwrap().unwrap()["chain_continuations"] else {
                panic!()
            };
            n.as_i64().unwrap()
        })
        .collect();
    assert_eq!(counts, [1, 1, 1, 2, 2, 2, 3, 3]);
    let last = store.get(&key(seq.len() - 1)).unwrap().unwrap();
    assert_eq!(text(&last, "state"), "retry_budget_exhausted");
    assert_eq!(text(&last, "last_error"), "chain_cap");

    // Daily cap (5 per 24h) and 15-minute cooldown still hold on a progress usage chain.
    let daily = Claim {
        limits: Some(Limits {
            max_chain_continuations: 100.0,
            ..limits
        }),
        caps: Some((5.0, 900.0)),
        ..Claim::default()
    };
    let t2 = id(2).as_str().to_owned();
    let base = EVENING + 100_000.0;
    let mut sent_times = Vec::new();
    for i in 0..7usize {
        let id_str = format!("{:064x}", 100 + i);
        let rec = json::from_str(&format!(
            r#"{{"interruption_id":"{id_str}","thread_id":"{t2}","turn_id":"0a1b2c3d-0003-7000-8000-{i:012}",
                "ordinal":{i},"started_at":{},"completed_at":{},"reset_at":null,"limit_type":"x","uncertain":false,"category":"usage_limit"}}"#,
            base + i as f64 * 1000.0,
            base + i as f64 * 1000.0 + 1.0
        ))
        .unwrap()
        .into_object()
        .unwrap();
        let opt = Register {
            state: "waiting_poll".into(),
            next_retry_at: Some(base),
            owner_id: (i > 0).then(|| format!("{:064x}", 99 + i)),
            failed_turn_progress: if i == 0 {
                Value::Null
            } else {
                Value::Bool(true)
            },
            limits: daily.limits.clone(),
            ..Register::default()
        };
        store
            .register(&rec, base + i as f64 * 1000.0 + 2.0, &opt)
            .unwrap();
        if i == 1 {
            // Within 15 minutes (900s) is refused by cooldown.
            assert_eq!(
                store
                    .reserve_detailed(&id_str, base + 100.0, &daily)
                    .unwrap()
                    .2
                    .as_deref(),
                Some("thread_submission_cooldown")
            );
        }
        let try_at = base + i as f64 * 1000.0 + 10.0;
        let (ok, _, why) = store.reserve_detailed(&id_str, try_at, &daily).unwrap();
        if i < 5 {
            assert!(ok, "claim {i} should pass");
            sent_times.push(try_at);
            store
                .correlate(
                    &id_str,
                    &format!("0a1b2c3d-0004-7000-8000-{i:012}"),
                    try_at + 1.0,
                    &Default::default(),
                )
                .unwrap();
            let db = rusqlite::Connection::open(scene.root.join("state.sqlite")).unwrap();
            db.execute(
                "UPDATE interruptions SET state='recovered', submitted_at=?1, last_claim_at=?1, outcome_at=?1 WHERE interruption_id=?2",
                rusqlite::params![try_at + 2.0, id_str],
            )
            .unwrap();
        } else {
            assert!(!ok, "6th claim within 24h must be refused by daily cap");
            assert_eq!(why.as_deref(), Some("daily_submission_cap"));
            break;
        }
    }
    assert_eq!(sent_times.len(), 5);
}
