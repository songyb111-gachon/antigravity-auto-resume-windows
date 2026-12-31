fn with_product(test: &str, key: &str, run: impl FnOnce(Control, Arc<Madeup>)) {
    let Some((start, parts)) = program(test) else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    register(&store, key);
    drop(store);
    run(control_of(&app, parts.clone()), parts);
}

#[test]
fn product_contract_incomplete() {
    with_product("product_contract_incomplete", PRIMARY, |control, parts| {
        for reason in ["unchecked", "unreadable", "failed"] {
            *parts.scenario.lock().unwrap() = reason;
            let result = control.detection_check().unwrap();
            assert_eq!(at(&result, "summary"), &Value::from("unknown"), "{reason}");
        }
    });
}

#[test]
fn product_contract_missing() {
    with_product("product_contract_missing", PRIMARY, |control, parts| {
        *parts.scenario.lock().unwrap() = "missing";
        let result = control.detection_check().unwrap();
        assert_eq!(at(&result, "summary"), &Value::from("unknown"));
    });
}

#[test]
fn product_contract_copied() {
    with_product("product_contract_copied", FOREIGN, |control, parts| {
        *parts.scenario.lock().unwrap() = "copied";
        let result = control.detection_check().unwrap();
        let Value::Array(rows) = at(&result, "conversations") else {
            panic!()
        };
        assert_eq!(at(&rows[0], "records"), &Value::Array(vec![]));
    });
}

#[test]
fn product_contract_labels() {
    with_product("product_contract_labels", FOREIGN, |control, _| {
        let listed = control
            .list_pending(false, control.labels().as_deref())
            .unwrap();
        assert_eq!(at(&listed[0], "name"), &Value::Null);
    });
}

#[test]
fn product_contract_plugin() {
    with_product("product_contract_plugin", PRIMARY, |control, _| {
        let copy = control.plugin_copy();
        assert_eq!(at(&copy, "matches"), &Value::Bool(false));
        assert_eq!(at(&copy, "reason"), &Value::from("absent"));
        assert_eq!(
            at(&copy, "bound"),
            &Value::from(control.paths.home.as_str())
        );
    });
}

#[test]
fn product_contract_desktop() {
    with_product("product_contract_desktop", PRIMARY, |control, parts| {
        *parts.scenario.lock().unwrap() = "desktop";
        let status = control.get_status().unwrap();
        assert_eq!(at(at(&status, "desktop"), "relay"), &Value::from("ready"));
        assert_eq!(
            at(at(&status, "desktop"), "beside"),
            &Value::from(control.paths.state_dir.as_str())
        );
        let check = control.detection_check().unwrap();
        let facts = at(&check, "desktop");
        assert_eq!(at(facts, "version"), &Value::from("1.2.3"));
        assert_eq!(at(facts, "relay"), &Value::from("ready"));
        for key in ["home", "identity"] {
            assert_eq!(at(facts, key), &Value::Null);
        }
        let Value::Array(lines) = at(&check, "lines") else {
            panic!()
        };
        assert!(
            lines
                .iter()
                .any(|line| car_machine::pytext::py_str(line).contains("ready"))
        );
    });
}

#[test]
fn product_contract_local_version() {
    with_product(
        "product_contract_local_version",
        PRIMARY,
        |control, parts| {
            *parts.scenario.lock().unwrap() = "desktop";
            let view = car_machine::json::from_str(r#"{"version":"1.2.3"}"#).unwrap();
            assert_ne!(control.worked_here(&view).state, "unavailable");
            assert_eq!(control.worked_here(&view).recovered, 1);
            assert_eq!(control.worked_here(&Value::Null).state, "unavailable");
        },
    );
}

/// A view of the product's own shape: its version stands at the top, and no status beside it.
#[test]
fn product_contract_flat_view() {
    with_product("product_contract_flat_view", PRIMARY, |control, parts| {
        let view = car_machine::json::from_str(r#"{"version":"1.2.3"}"#).unwrap();
        // The one record here is placed on no version, so the grade is "cannot tell" either way: what is asked is
        // whether the view named a version to count for.
        let counted = || car_control::worked::computed(&control.paths.home);
        assert_eq!(control.worked_here(&view).state, "unavailable");
        assert_eq!(counted(), 0);
        *parts.scenario.lock().unwrap() = "flat";
        assert_eq!(control.worked_here(&view).state, "unavailable");
        assert_eq!(counted(), 1);
        let report = control.own_report_with(Some(Some(view))).unwrap();
        let Value::Str(text) = at(&report, "text") else {
            panic!("{report:?}")
        };
        let written = car_machine::json::from_str(text.as_str().unwrap()).unwrap();
        assert_ne!(at(at(&written, "engine"), "from"), &Value::from("log"));
        let Value::Array(versions) = at(&written, "versions") else {
            panic!("{written:?}")
        };
        let checks = at(at(&versions[0], "body"), "local_checks");
        assert_eq!(
            at(checks, "covers"),
            &Value::Array(vec![Value::from("engine_present")])
        );
        // A version it cannot write is no version, and the log has none here.
        let odd = car_machine::json::from_str(r#"{"version":"two"}"#).unwrap();
        let refused = control.own_report_with(Some(Some(odd))).unwrap();
        assert_eq!(at(&refused, "refusal"), &Value::from("no_engine_version"));
    });
}
