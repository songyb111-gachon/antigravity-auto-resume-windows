use super::*;
use crate::fixture::Scratch;
use app_antigravity::relay::{
    document::{Beat, Identity},
    name::HomeKind,
};
use car_control::{host::SystemHost, parts::Parts};
use car_watcher::{clock::LogClock, parts::AppParts};

#[test]
fn requires_a_relay_and_credit_safety() {
    let on = || {
        Some(RelayStatus::On(Beat {
            identity: Identity {
                pid: 42,
                started_at: 1760000000.0,
            },
            version: None,
            takes_model: false,
            takes_records: false,
            drop_folder: "requests",
        }))
    };
    let safe = CreditGuard::AfterResetOnly;
    assert_eq!(
        app_antigravity::readiness::desktop_verdict(false, &on().unwrap(), safe, || panic!()),
        Verdict::Unknown
    );
    for missing in [None, Some(RelayStatus::Stale), Some(RelayStatus::Off)] {
        assert_eq!(state(missing, safe, || Verdict::Verified), "unknown");
    }
    assert_eq!(
        state(on(), CreditGuard::RunSetting { works: false }, || {
            Verdict::Checked
        }),
        "unknown"
    );
    assert_eq!(state(on(), safe, || Verdict::Incompatible), "incompatible");
    assert_eq!(
        state(on(), safe, || Verdict::Compatible),
        "structurally_compatible"
    );
}

#[test]
fn only_the_running_relay_is_held_to_what_it_answered() {
    use app_antigravity::relay::Refusal::{Consent, Format};
    let relay = |pid| Identity {
        pid,
        started_at: 1760000000.0,
    };
    let ask = |reason: &str, on: Option<u64>, last: Option<(Outcome, u64)>| {
        let last = last.map(|(end, pid)| (end, relay(pid)));
        facts(&BTreeSet::from([reason.to_owned()]), || on.map(relay), last)
    };
    let waits = "queue_process_not_started";
    let broken = Some((Outcome::Refused(Format), 7));
    for (on, last, refuses) in [
        (Some(7), broken, Some(true)),
        (Some(8), broken, Some(false)),
        (None, broken, Some(false)),
        (Some(7), None, Some(false)),
        (Some(7), Some((Outcome::Refused(Consent), 7)), Some(false)),
        (Some(7), Some((Outcome::Unanswered, 7)), Some(false)),
    ] {
        let (runs, found) = ask(waits, on, last);
        assert_eq!(runs, Some(on.is_some()));
        assert_eq!(found["relay_refuses"], refuses, "{on:?} {last:?}");
        assert_eq!(found["usage_protocol"], Some(false));
    }
    let (runs, found) = ask("usage_probe_broken_answer", Some(7), broken);
    assert_eq!((runs, found["usage_protocol"]), (Some(true), Some(true)));
    assert_eq!(found["relay_refuses"], Some(false));
    let nothing = facts(
        &BTreeSet::from(["usage_exhausted".into()]),
        || panic!("asked for nothing"),
        None,
    );
    assert_eq!(nothing, (None, BTreeMap::new()));
}

struct NoLinks;
impl car_store::session::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

#[test]
fn quota_follows_the_product_binding() {
    use std::{sync::mpsc, time::Duration};
    let (tell, heard) = mpsc::channel();
    let mut maker = Maker::new(&Antigravity::with_quota(Arc::new(move |state| {
        tell.send(state.to_owned()).unwrap();
        None
    })));
    let scratch = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target/scratch");
    for name in ["first", "second"] {
        let root = scratch.join(name);
        let paths = car_config::Paths::new(
            root.to_str(),
            "",
            &|_| None,
            car_config::Os::here(false, Arc::new(car_watcher::app::Probe)),
        )
        .unwrap();
        maker.bind_quota(&paths);
        let now = app_contract::ids::Time::new(wall()).unwrap();
        let _ = maker.quota.as_ref().unwrap().quota.read(now, None);
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(30)).unwrap(),
            root.join("config")
        );
    }
}

#[test]
fn desktop_engine() {
    let scratch = Scratch::new("bound");
    let root = scratch.0.to_str().unwrap();
    let paths = car_config::Paths::new(
        Some(root),
        root,
        &|_| None,
        car_config::Os::here(false, Arc::new(car_watcher::app::Probe)),
    )
    .unwrap();
    let folder = scratch.0.join("desktop");
    std::fs::create_dir(&folder).unwrap();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let store = Rc::new(
        Store::open(Path::new(&paths.state_dir), Arc::new(NoLinks))
            .ok()
            .unwrap(),
    );
    let log = car_config::logbook::Logbook::open(&paths.log_file, "", &[]);
    let product = Arc::new(Antigravity::keeping_data_in(&folder));
    let host = Arc::new(SystemHost::for_app(root, product.clone()));
    let plug = Arc::new(Guarded::null());
    let bound = Bound {
        paths,
        project_root: root.into(),
        codex_home: folder.to_str().unwrap().into(),
        codex_exe: None,
        host,
        log: SharedLog::new(log, LogClock::here()),
        home_lock: Rc::new(|| false),
        pending: Default::default(),
        announce: Arc::new(|_, _, _| Ok(false)),
        plug: plug.clone(),
    };
    let mut maker = Maker::new(&product);
    let settings = Map::new();
    let held = car_policy::settings::managed::parse(&Value::Null);
    assert!(
        product
            .maker()
            .engine(&store, &settings, &held, plug.clone())
            .is_err()
    );
    let manifest = scratch.0.join(product_names::MANIFEST_PATH);
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(manifest, r#"{"name":"example","version":"0.1.5"}"#).unwrap();
    let kept = Path::new(&bound.paths.state_dir).join(product_names::RELAY_SEEN);
    std::fs::write(
        &kept,
        format!(
            r#"{{"format":"{}","code_version":"0.1.4","last_seen_version":"0.1.4","updated_from":null,"unseen_after_update":false}}"#,
            product_names::RELAY_SEEN_FORMAT
        ),
    )
    .unwrap();
    assert_eq!(product.history_expected(), Some(None));
    maker.bind(bound);
    assert_eq!(product.history_expected(), Some(Some(false)));
    maker.compatibility_tick();
    let engine = maker
        .build(&store, &settings, &held, plug.clone())
        .ok()
        .unwrap();
    assert_eq!(
        engine.home_key,
        antigravity_io::home::key(HomeKind::Record, &folder).unwrap()
    );
    // Only the main folder's engine clears the file of one-time messages.
    assert_eq!(engine.default_home_key, engine.home_key);
    // Rescan looks for the records of a folder by the key this engine writes into them.
    assert_eq!(
        product.primary_record_keys(folder.to_str().unwrap()),
        std::slice::from_ref(&engine.home_key)
    );
    assert!(!(engine.home_lock)().unwrap());
    assert_eq!((engine.engine_state)().unwrap(), Value::from("unknown"));
    assert_eq!(maker.unmatched(), None);
    assert_eq!(maker.app_identity().ok(), Some(Value::Null));
    let now = wall().floor();
    // Updated under a running Antigravity: said once it has stayed open for a minute, and not while it is closed or
    // while nobody can tell.
    let gate = maker.gate.clone().unwrap();
    // The tick above looked at this PC, where the real app may run.
    gate.seen.borrow_mut().asked = None;
    gate.seen.borrow_mut().open = false;
    let later = |minutes: f64| now + minutes * LOOK_EVERY_SECONDS;
    assert_eq!(gate.unseen(later(1.0), || Some(true)), None);
    assert_eq!(
        gate.unseen(later(1.5), || panic!("asked twice in a minute")),
        None
    );
    let said = gate.unseen(later(2.0), || Some(true));
    assert_eq!(said.as_deref(), Some("0.1.4"));
    maker.updated.set(said);
    assert_eq!(
        product.layout("unused"),
        Value::Object(Map::from_iter([
            ("unpaired_after_update".into(), true.into()),
            ("updated_from".into(), "0.1.4".into()),
        ]))
    );
    assert_eq!(gate.unseen(later(3.0), || Some(false)), None);
    assert_eq!(gate.unseen(later(4.0), || Some(true)), None);
    assert_eq!(gate.unseen(later(5.0), || None), None);
    let beat = app_antigravity::relay::document::beat_document(
        Identity {
            pid: 42,
            started_at: now,
        },
        now,
        "1",
    )
    .unwrap();
    std::fs::write(
        scratch
            .0
            .join(product_names::RELAY_DIR)
            .join("heartbeat.json"),
        beat.to_string(),
    )
    .unwrap();
    maker.compatibility_tick();
    assert_eq!(product.layout("unused"), Value::Null);
    assert!(gate.seen.borrow().memory.seen_current());
    assert_eq!(product.history_expected(), Some(Some(true)));
    let beat_path = scratch
        .0
        .join(product_names::RELAY_DIR)
        .join("heartbeat.json");
    std::fs::write(&beat_path, b"{}").unwrap();
    assert_eq!(product.history_expected(), Some(Some(false)));
    std::fs::write(beat_path, beat.to_string()).unwrap();
    let kept = antigravity_io::relay::seen::read_relay_seen(&kept).unwrap();
    assert_eq!(kept.last_seen_version.as_deref(), Some("0.1.5"));
    assert_eq!(
        maker.app_identity().ok(),
        Some(Value::Array(vec![42.into(), now.into()]))
    );
    assert!(maker.engine(&store, &settings, &held, plug).is_ok());
}

#[test]
fn self_check_judge_thresholds_and_antigravity_rules() {
    use car_engine::impossible::{GAP_SECONDS, Judge};
    let held = BTreeMap::from([
        ("relay_refuses", Some(true)),
        ("usage_protocol", Some(true)),
    ]);
    // With the relay off, nothing is judged even past 30 minutes.
    let mut off = Judge::new();
    for step in 0..=31 {
        off.look(1000.0 + 60.0 * f64::from(step), false, &held);
    }
    assert_eq!(off.word(1000.0 + 31.0 * 60.0), None);
    // Four looks over 10 minutes is not enough; the fifth look raises relay_refuses, one clear clears it.
    let mut judge = Judge::new();
    let relay_only = BTreeMap::from([("relay_refuses", Some(true))]);
    for offset in [0.0, 200.0, 400.0, 600.0] {
        judge.look(1000.0 + offset, true, &relay_only);
    }
    assert_eq!(judge.word(1600.0), None);
    judge.look(1700.0, true, &relay_only);
    assert_eq!(
        judge.word(1700.0).as_deref(),
        Some("recovery_blocked:relay_refuses")
    );
    judge.look(
        1760.0,
        true,
        &BTreeMap::from([("relay_refuses", Some(false))]),
    );
    assert_eq!(judge.word(1760.0), None);
    // Looks farther apart than GAP_SECONDS restart the count.
    let mut gapped = Judge::new();
    gapped.look(1000.0, true, &relay_only);
    gapped.look(1000.0 + GAP_SECONDS + 100.0, true, &relay_only);
    assert_eq!(gapped.word(1000.0 + GAP_SECONDS + 100.0), None);
    // usage_protocol holds at 30 minutes, not 29, and clears on false.
    let mut usage = Judge::new();
    let broken = BTreeMap::from([("usage_protocol", Some(true))]);
    for step in 0..=29 {
        usage.look(1000.0 + 60.0 * f64::from(step), true, &broken);
    }
    assert_eq!(usage.word(1000.0 + 29.0 * 60.0), None);
    usage.look(1000.0 + 30.0 * 60.0, true, &broken);
    assert_eq!(
        usage.word(1000.0 + 30.0 * 60.0).as_deref(),
        Some("recovery_blocked:usage_protocol")
    );
    usage.look(
        1000.0 + 31.0 * 60.0,
        true,
        &BTreeMap::from([("usage_protocol", Some(false))]),
    );
    assert_eq!(usage.word(1000.0 + 31.0 * 60.0), None);
    // Codex-only rules are gone from Antigravity's public profile.
    assert_eq!(THIS.recovery_rules, ["relay_refuses", "usage_protocol"]);
    for gone in ["held_elsewhere", "locks_unread", "stale_database"] {
        assert!(!THIS.recovery_rules.contains(&gone));
        assert!(
            !THIS
                .words
                .contains(&format!("recovery_blocked:{gone}").as_str())
        );
    }
}
