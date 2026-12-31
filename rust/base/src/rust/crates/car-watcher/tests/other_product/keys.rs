/// One waiting record of each folder in `keys`, with the conversation each is of.
fn records_of(store: &car_store::Store, keys: [&'static str; 2]) -> [(&'static str, String); 2] {
    let mut number = 0;
    keys.map(|key| {
        number += 1;
        let thread = format!("0a1b2c3d-0001-7000-8000-00000000001{number}");
        let mut row = waiting();
        row.insert("thread_id".into(), Value::from(thread.as_str()));
        row.insert("interruption_id".into(), Value::from(key));
        let options = Register {
            home_key: Value::from(key),
            ..Register::default()
        };
        store.register(&row, 100.0, &options).unwrap();
        (key, thread)
    })
}

/// The main folder's records carry a key of their own, and its engine answers for them.
#[test]
fn a_request_for_the_main_folder_is_left_to_its_engine() {
    let Some((start, _)) = program("a_request_for_the_main_folder_is_left_to_its_engine") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    let asked = records_of(&store, [PRIMARY, FOREIGN]);
    for (key, _) in &asked {
        assert!(store.ask_usage_check(key, 100.0, "rescan").unwrap());
    }
    car_watcher::homes::Homes::new()
        .look(&mut app, &store, &mut |_, _| Ok(()))
        .unwrap();
    let standing = asked.map(|(key, _)| store.usage_check_asked(key).is_some());
    assert_eq!(standing, [true, false]);
}

/// The project of a conversation is read in its own folder, or it is not known.
#[test]
fn a_project_is_read_in_the_records_own_folder() {
    let Some((start, parts)) = program("a_project_is_read_in_the_records_own_folder") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    let [main, foreign] = records_of(&store, [PRIMARY, FOREIGN]);
    drop(store);
    *parts.scenario.lock().unwrap() = "projects";
    let control = control_of(&app, parts.clone());
    let names = control.labels().unwrap();
    let rule = |(key, thread): (&str, String)| {
        let (id, thread) = (Value::from(key), Value::from(thread.as_str()));
        let said = control.set_project_rule(&id, &thread, true, Some(&*names), "gui");
        said.map(|_| ()).map_err(|error| format!("{error:?}"))
    };
    assert_eq!(rule(main), Ok(()));
    let said = rule(foreign);
    assert!(
        matches!(&said, Err(why) if why.contains("project_unreadable")),
        "{said:?}"
    );
}

/// A product may judge a waiting record by rules of its own.
#[test]
fn rescan_asks_the_products_own_judge() {
    let Some((start, parts)) = program("rescan_asks_the_products_own_judge") else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    register(&store, PRIMARY);
    drop(store);
    *parts.scenario.lock().unwrap() = "judge";
    let control = control_of(&app, parts.clone());
    let answer = control.rescan("gui", false).unwrap();
    assert_eq!(at(&answer, "scanned"), &Value::from(1), "{answer:?}");
    assert_eq!(at(&answer, "retired"), &Value::from(0), "{answer:?}");
    assert_eq!((parts.count("judge"), parts.count("evidence")), (1, 0));
}
