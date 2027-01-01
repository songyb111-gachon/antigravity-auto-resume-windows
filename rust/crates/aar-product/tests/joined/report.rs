//! This PC's own report and *Worked here* read the published product's log lines and records as 0.1.4 does.
use crate::control::{control_at, field};
use crate::world::Scene;
use car_machine::{
    json::{self, Value},
    pyval,
};
use std::{fs, os::windows::process::CommandExt, path::Path, process::Command};

fn answers(root: &Path) -> Vec<Value> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = here.ancestors().nth(3).unwrap().join("src");
    let mut cmd = Command::new(include!("../../../python.in"));
    for name in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
    ] {
        cmd.env(name, root);
    }
    let done = cmd
        .arg("-B")
        .arg(here.join("golden/export_report.py"))
        .arg(root)
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONOPTIMIZE")
        .env("PYTHONPATH", source)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    json::from_slice(&fs::read(root.join("answers.json")).unwrap())
        .unwrap()
        .into_array()
        .unwrap()
}

#[test]
fn the_own_report_is_the_published_one() {
    let scene = Scene::new("report");
    for answer in answers(&scene.root) {
        let folder = pyval::text(field(&answer, "home")).unwrap();
        let home = scene.root.join(folder);
        let manifest = home.join(product_names::MANIFEST_PATH);
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(manifest, r#"{"name":"example","version":"0.1.5"}"#).unwrap();
        let control = control_at(&home, &scene.root.join("nobody"));
        let view = field(&answer, "view");
        let made = control.own_report_with(Some(Some(view.clone()))).unwrap();
        let mut report = made.into_object().unwrap();
        if let Some(text) = report.get("text") {
            report = json::from_str(pyval::text(text).unwrap())
                .unwrap()
                .into_object()
                .unwrap();
            assert_eq!(report.shift_remove("product_version"), Some("0.1.5".into()));
            assert!(report.shift_remove("recorded_at").is_some());
        }
        let wanted = field(&answer, "report").clone().into_object().unwrap();
        let at = format!("{folder} {view:?}");
        assert_eq!(report, wanted, "{at}");
        let worked = control.worked_here(view).to_value();
        assert_eq!(&worked, field(&answer, "worked"), "{at}");
    }
}

#[test]
fn own_report_refusals_self_check_and_evidence_rules() {
    use car_control::ownreport::{document, evidence};
    use car_machine::json::Map;
    use std::collections::BTreeMap;
    use std::time::SystemTime;

    let scene = Scene::new("own-report-rules");
    let no_state = scene.root.join("no-state");
    fs::create_dir_all(no_state.join("config")).unwrap();
    let control = control_at(&no_state, &scene.root.join("nobody"));
    let view = json::from_str(r#"{"version":"2.38.0","compatibility":"COMPATIBLE"}"#).unwrap();
    let refused = control.own_report_with(Some(Some(view.clone()))).unwrap();
    assert_eq!(field(&refused, "refusal"), &"no_state".into());

    // Build a valid home with a recovery_client_id ("another_route") and verify sha256, bytes, and read-only.
    let home = scene.root.join("good");
    let config = home.join("config");
    let logs = home.join("logs");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&logs).unwrap();
    let manifest = home.join(product_names::MANIFEST_PATH);
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    fs::write(manifest, r#"{"name":"example","version":"0.1.4"}"#).unwrap();
    let store = car_store::Store::open_with(
        &config,
        car_store::Options {
            migrate: true,
            check: true,
            clock: Box::new(|| 1_765_500_000.0),
            links: std::sync::Arc::new(crate::evening::NoLinks),
        },
    )
    .unwrap();
    let id_a = "a".repeat(64);
    let id_b = "b".repeat(64);
    let cid = car_machine::domain::ids::continuation_client_id(&id_b);
    for (iid, tid, turn, ord) in [
        (
            &id_a,
            "0a1b2c3d-0001-7000-8000-000000000001",
            "0a1b2c3d-0002-7000-8000-000000000001",
            1,
        ),
        (
            &id_b,
            "0a1b2c3d-0001-7000-8000-000000000002",
            "0a1b2c3d-0002-7000-8000-000000000002",
            2,
        ),
    ] {
        let rec = json::from_str(&format!(
            r#"{{"interruption_id":"{iid}","thread_id":"{tid}","turn_id":"{turn}","ordinal":{ord},
                "started_at":1765529950.0,"completed_at":1765529990.0,"reset_at":1765530900.0,
                "limit_type":"unknown","uncertain":false,"category":"usage_limit"}}"#
        ))
        .unwrap()
        .into_object()
        .unwrap();
        assert!(
            store
                .register(&rec, 1_765_530_000.0, &Default::default())
                .unwrap()
        );
    }
    drop(store);
    let db = rusqlite::Connection::open(config.join("state.sqlite")).unwrap();
    let passed = r#"{"consent":["PASS","ok"],"engine_compatible":["PASS","ok"],"identity":["PASS","ok"],"thread_available":["PASS","ok"],"usage":["PASS","ok"]}"#;
    db.execute(
        "UPDATE interruptions SET state='recovered', last_error='progress_observed', \
         submitted_at=1765531800.0, resumed_at=1765531800.0, outcome_at=1765533600.0, \
         recovery_turn_id='0a1b2c3d-0003-7000-8000-000000000001', recovery_turn_status='completed', \
         gate_eval=?1, last_claim_at=1765531800.0 WHERE interruption_id=?2",
        rusqlite::params![passed, &id_a],
    )
    .unwrap();
    db.execute(
        "UPDATE interruptions SET state='recovered', last_error='progress_observed', \
         submitted_at=1765531800.0, resumed_at=1765531800.0, outcome_at=1765533600.0, \
         recovery_turn_id='0a1b2c3d-0003-7000-8000-000000000002', recovery_turn_status='completed', \
         gate_eval=?1, recovery_client_id=?2, last_claim_at=1765531800.0 WHERE interruption_id=?3",
        rusqlite::params![passed, &cid, &id_b],
    )
    .unwrap();
    drop(db);
    fs::write(
        logs.join("auto-resume.log"),
        "[2025-12-10 08:00:00] compatibility: COMPATIBLE for Desktop 2.38.0 (running app; data bundled #1)\n",
    )
    .unwrap();

    fn snap(root: &Path, out: &mut BTreeMap<std::path::PathBuf, (u64, SystemTime)>) {
        for e in fs::read_dir(root).unwrap() {
            let p = e.unwrap().path();
            let m = fs::metadata(&p).unwrap();
            if m.is_dir() {
                snap(&p, out);
            } else {
                out.insert(p, (m.len(), m.modified().unwrap()));
            }
        }
    }
    let mut before = BTreeMap::new();
    snap(&home, &mut before);
    let control = control_at(&home, &scene.root.join("nobody"));
    let written = control.own_report_with(Some(Some(view))).unwrap();
    let mut after = BTreeMap::new();
    snap(&home, &mut after);
    assert_eq!(before, after, "reading must not write beside the records");
    let text = pyval::text(field(&written, "text")).unwrap();
    assert_eq!(
        field(&written, "sha256"),
        &Value::from(car_machine::hash::hex(&car_machine::hash::sha256(
            text.as_bytes()
        )))
    );
    assert_eq!(field(&written, "bytes"), &Value::from(text.len() as i64));
    assert_eq!(
        field(field(&written, "left_out"), "another_route"),
        &Value::from(1)
    );
    for secret in [
        &id_a,
        &id_b,
        "0a1b2c3d-0001-7000-8000-000000000001",
        "codex",
    ] {
        assert!(!text.to_lowercase().contains(secret), "{secret}");
    }

    // Self-check document::check mutations and windows forms.
    let made = json::from_str(text).unwrap();
    assert_eq!(document::check(&made).unwrap(), text);
    for (win, ok) in [
        (Value::from("10.0.26100"), true),
        (Value::Null, true),
        (Value::from("10.0.261"), false),
        (Value::from("6.1.7601"), false),
        (Value::from(r"C:\Users\ExampleUser"), false),
    ] {
        let mut copy = made.clone().into_object().unwrap();
        copy.insert("windows".into(), win.clone());
        assert_eq!(document::check(&Value::Object(copy)).is_ok(), ok, "{win:?}");
    }
    type Mutation = (&'static str, Box<dyn FnOnce(&mut Map)>);
    let mut mutations: Vec<Mutation> = vec![
        (
            "extra key",
            Box::new(|d| {
                d.insert("extra".into(), 1.into());
            }),
        ),
        (
            "note changed",
            Box::new(|d| {
                d.insert("note".into(), "hello".into());
            }),
        ),
        (
            "bad product_version",
            Box::new(|d| {
                d.insert("product_version".into(), "ExampleUser".into());
            }),
        ),
        (
            "bad engine current",
            Box::new(|d| {
                let Value::Object(e) = d.get_mut("engine").unwrap() else {
                    panic!()
                };
                e.insert("current".into(), "Antigravity 2.38.0".into());
            }),
        ),
        (
            "bad engine from",
            Box::new(|d| {
                let Value::Object(e) = d.get_mut("engine").unwrap() else {
                    panic!()
                };
                e.insert("from".into(), "a file".into());
            }),
        ),
        (
            "leading zero version",
            Box::new(|d| {
                let Value::Array(v) = d.get_mut("versions").unwrap() else {
                    panic!()
                };
                let Value::Object(e) = &mut v[0] else {
                    panic!()
                };
                e.insert("antigravity_version".into(), "02.38.0".into());
            }),
        ),
        (
            "duplicate version",
            Box::new(|d| {
                let Value::Array(v) = d.get_mut("versions").unwrap() else {
                    panic!()
                };
                v.push(v[0].clone());
            }),
        ),
        (
            "bool count",
            Box::new(|d| {
                let Value::Object(l) = d.get_mut("left_out").unwrap() else {
                    panic!()
                };
                l.insert("hidden".into(), Value::Bool(true));
            }),
        ),
        (
            "unknown unplaced",
            Box::new(|d| {
                let Value::Object(l) = d.get_mut("left_out").unwrap() else {
                    panic!()
                };
                let Value::Object(u) = l.get_mut("unplaced").unwrap() else {
                    panic!()
                };
                u.insert("elsewhere".into(), 1.into());
            }),
        ),
    ];
    for (label, mutate) in mutations.drain(..) {
        let mut copy = made.clone().into_object().unwrap();
        mutate(&mut copy);
        assert!(document::check(&Value::Object(copy)).is_err(), "{label}");
    }

    // Pure evidence rules: placement and unknown words mapped to "other".
    let timeline = vec![(1000.0, "2.37.0".to_owned()), (2000.0, "2.38.0".to_owned())];
    assert_eq!(
        evidence::placement(&timeline, 500.0, 600.0, "2.38.0"),
        (None, Some("no_engine_line_before"))
    );
    assert_eq!(
        evidence::placement(&timeline, 1100.0, 2100.0, "2.38.0"),
        (None, Some("engine_changed_during"))
    );
    assert_eq!(
        evidence::placement(&timeline, 1100.0, 1200.0, "2.38.0"),
        (None, Some("next_line_other_version"))
    );
    assert_eq!(
        evidence::placement(&timeline, 2100.0, 2200.0, "2.38.0"),
        (Some("2.38.0".into()), None)
    );
    assert_eq!(
        evidence::placement(&timeline, 2100.0, 2200.0, "2.37.0"),
        (None, Some("engine_changed_after"))
    );
    let odd = json::from_str(
        r#"{"detected_at":1765530000,"category":"c:\\users\\somebody","state":"made up","last_error":"free text","recovery_turn_status":"x"}"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let body = evidence::body("2.38.0", &[odd], &[], None, &[None]).unwrap();
    let Value::Array(recs) = field(&body, "records") else {
        panic!()
    };
    for k in ["state", "category", "reason", "turn_status"] {
        assert_eq!(field(&recs[0], k), &"other".into(), "{k}");
    }
    assert!(!format!("{body:?}").contains("somebody"));

    // Exceeding MAX_RECORDS refuses with too_many_records.
    let mut many = made.clone().into_object().unwrap();
    let Value::Array(v) = many.get_mut("versions").unwrap() else {
        panic!()
    };
    let Value::Object(e) = &mut v[0] else {
        panic!()
    };
    let Value::Object(b) = e.get_mut("body").unwrap() else {
        panic!()
    };
    let Value::Array(r) = b.get_mut("records").unwrap() else {
        panic!()
    };
    let one = r[0].clone();
    while r.len() <= evidence::MAX_RECORDS {
        r.push(one.clone());
    }
    assert_eq!(
        document::check(&Value::Object(many)),
        Err(document::Fault::Refused(document::TOO_MANY_RECORDS))
    );
}
