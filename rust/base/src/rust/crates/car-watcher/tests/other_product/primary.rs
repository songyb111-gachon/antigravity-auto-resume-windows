const PRIMARY: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const PREVIOUS: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const FOREIGN: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

fn register(store: &car_store::Store, key: &str) {
    let options = Register {
        home_key: Value::from(key),
        ..Register::default()
    };
    store.register(&waiting(), 100.0, &options).unwrap();
}

#[test]
fn first_sync_keeps_the_only_home() {
    if car_store::SCHEMA_VERSION != 6 {
        return;
    }
    let Some((start, _)) = program("first_sync_keeps_the_only_home") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    for (i, key) in [PRIMARY, PREVIOUS, FOREIGN, ""].into_iter().enumerate() {
        let mut row = waiting();
        row.insert(
            "thread_id".into(),
            Value::from(format!("0a1b2c3d-0001-7000-8000-00000000001{i}").as_str()),
        );
        row.insert(
            "interruption_id".into(),
            Value::from(if key.is_empty() { KEY } else { key }),
        );
        let options = Register {
            home_key: Value::from(key),
            ..Register::default()
        };
        store.register(&row, 100.0, &options).unwrap();
    }
    let states = ["waiting_reset".to_owned()];
    let before = store.records_in(&states, None).unwrap();
    assert_eq!(before.len(), 4);
    car_watcher::homes::Homes::new()
        .sync(&mut app, &store)
        .unwrap();
    assert_eq!(store.records_in(&states, None).unwrap().len(), 4);
    assert_eq!(store.records_in(&states, None).unwrap(), before);
    assert_eq!(store.schema_version().unwrap(), 6);
}

#[test]
fn rescan_uses_only_confirmed_primary_keys() {
    let Some((start, parts)) = program("rescan_uses_only_confirmed_primary_keys") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    register(&store, PRIMARY);
    drop(store);
    let control = control_of(&app, parts.clone());
    let answer = control.rescan("gui", false).unwrap();
    assert_eq!(at(&answer, "retired"), &Value::from(1), "{answer:?}");
    assert_eq!(parts.count("evidence"), 1);

    use car_control::host::Judge;
    let mut judge = car_watcher::rescan::judge_for(&control, 120., 60., parts.clone()).unwrap();
    for key in [PREVIOUS, "", FOREIGN] {
        let mut row = waiting();
        row.insert("home_key".into(), Value::from(key));
        let (outcome, reason) = judge.judge(&row, &[]).unwrap();
        if key == FOREIGN {
            assert_eq!(reason, Value::from("home_unknown"));
        } else {
            assert_eq!(outcome, Value::from("retired"), "{key}: {reason:?}");
        }
    }
    assert_eq!(parts.count("evidence"), 3);
}
