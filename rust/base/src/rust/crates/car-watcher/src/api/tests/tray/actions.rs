use super::*;

#[test]
fn tray_starting_hidden_can_attach_once_after_a_reload() {
    use crate::watchloop::World;
    car_platform::powerdown::refuse_power_actions();
    let (watcher, base, state) = watched("initially-hidden");
    let paths = watcher.paths().unwrap();
    let events = Arc::new(Events::for_host());
    let mut app = App::new(Start {
        plug: Arc::new(null(&paths)),
        paths,
        project_root: watcher.project_root.clone(),
        codex_home: base.join("codex").to_string_lossy().into_owned(),
        host: Arc::new(car_control::host::SystemHost::new(&watcher.project_root)),
        events: Arc::clone(&events),
        maker: Box::new(NotJoined),
        popup: crate::surface::new_popup(),
    });
    let store =
        car_store::Store::open(std::path::Path::new(&state), Arc::new(crate::app::Probe)).unwrap();
    let mut settings = app.harness_settings().0.clone();
    settings.insert("show_tray".into(), false.into());
    app.harness_assign_settings(Some(settings.clone()), None);
    assert!(
        app.start_tray(),
        "continue checking the setting while hidden"
    );
    app.update_tray(&store, false);
    assert!(events.next(Duration::ZERO).is_none());
    settings.insert("show_tray".into(), true.into());
    app.harness_assign_settings(Some(settings), None);
    events.tray_started(true);
    app.update_tray(&store, false);
    app.update_tray(&store, false);
    for kind in ["surfaces", "snapshot", "snapshot"] {
        let Some(Value::Object(event)) = &events.next(Duration::ZERO) else {
            panic!("missing {kind}")
        };
        assert_eq!(event.get("kind"), Some(&kind.into()));
    }
    events.closed();
    app.stop_tray();
    drop((store, app));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn tray_disarm_only_applies_to_the_batch_in_the_open_menu() {
    let (watcher, base, _) = watched("bound-disarm");
    let control = watcher.control().unwrap();
    let arm = |nonce: &str| {
        let doc = format!(
            r#"{{"format":"{}","armed":{{"nonce":"{nonce}","action":"sleep","after":"all_recovered","repeat":"once","grace_seconds":300,"armed_at":1700000000,"since":1700000000,"carried":[],"stop_at":null}},"shown":null,"last":null}}"#,
            car_policy::settings::poweraction::FORMAT
        );
        std::fs::write(&control.paths.power_action_file, doc).unwrap();
        assert_eq!(control.read_power_action().unwrap().0, "ok");
    };
    let press = |nonce: &str| {
        watcher.act(Act::DisarmPower(&Map::from([(
            "nonce".into(),
            nonce.into(),
        )])))
    };
    arm("aaaaaaaaaaaaaaaa");
    let mut displayed = Map::new();
    crate::surface::icon_answers(&control, &mut displayed);
    use std::os::windows::fs::OpenOptionsExt;
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&control.paths.power_action_file)
        .unwrap();
    let mut unknown = displayed.clone();
    crate::surface::icon_answers(&control, &mut unknown);
    drop(held);
    assert_ne!(
        unknown.get("power_countdown"),
        Some(&false.into()),
        "a busy file cannot retract the warning"
    );
    arm("bbbbbbbbbbbbbbbb");
    let stale = press("aaaaaaaaaaaaaaaa");
    assert_eq!(
        stale,
        Value::Object(Map::from([("ok".into(), false.into())]))
    );
    assert_eq!(
        displayed.get("power_nonce"),
        Some(&"aaaaaaaaaaaaaaaa".into())
    );
    assert_eq!(
        press("bbbbbbbbbbbbbbbb"),
        Value::Object(Map::from([("ok".into(), true.into())]))
    );
    let mut now = Map::new();
    crate::surface::icon_answers(&control, &mut now);
    assert_eq!(now.get("power_armed"), Some(&car_machine::json::NULL));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn tray_late_card_cancel_refreshes_both_views() {
    let (watcher, base, state) = watched("cancelled");
    let control = watcher.control().unwrap();
    control.set_enabled(true).unwrap();
    let store =
        car_store::Store::open(std::path::Path::new(&state), Arc::new(crate::app::Probe)).unwrap();
    let key = "a".repeat(64);
    let detection = Map::from([
        (
            "thread_id".into(),
            "0a1b2c3d-0001-7000-8000-000000000001".into(),
        ),
        (
            "turn_id".into(),
            "0a1b2c3d-0002-7000-8000-000000000001".into(),
        ),
        ("interruption_id".into(), Value::from(key.as_str())),
        ("completed_at".into(), 95.into()),
        ("started_at".into(), 90.into()),
        ("ordinal".into(), 2.into()),
        ("reset_at".into(), 150.into()),
        ("uncertain".into(), false.into()),
        ("limit_type".into(), "codex.primary".into()),
        ("category".into(), "usage_limit".into()),
    ]);
    store
        .register(&detection, 100., &car_store::records::Register::default())
        .unwrap();
    let mut shared = crate::surface::held(&watcher.popup);
    shared.adopt(&crate::surface::catalog());
    shared.read(
        &crate::surface::ControlPopup {
            control: &control,
            source: None,
        },
        100.,
    );
    assert_eq!(shared.model.rows.as_ref().unwrap().len(), 1);
    shared.snapshot = Some(Map::from([("waiting".into(), 1.into())]));
    drop(shared);
    // The first cancellation happened in another view. The card is still on screen.
    store.cancel_interruption(&key, 101., "gui").unwrap();
    let uri = car_surface::notice_uris::cancel_uri(&Value::from(key.as_str()));
    let Value::Object(reply) = &watcher.act(Act::NoticeAction(&Map::from([(
        "uri".into(),
        Value::from(uri),
    )]))) else {
        panic!()
    };
    assert_eq!(reply.get("result"), Some(&Value::from("already_finished")));
    let Some(Value::Object(event)) = &watcher.events.next(std::time::Duration::ZERO) else {
        panic!("no fresh snapshot")
    };
    assert!(event.contains_key("popup") && event.contains_key("snapshot"));
    let Some(Value::Object(snapshot)) = event.get("snapshot") else {
        panic!()
    };
    assert_eq!(snapshot.get("waiting"), Some(&0.into()));
    assert_eq!(
        crate::surface::held(&watcher.popup).model.rows,
        Some(vec![])
    );
    drop(store);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn tray_latest_rows_override_the_pre_click_deadline() {
    let (watcher, base, _) = watched("row-deadline");
    let control = watcher.control().unwrap();
    let mut shared = crate::surface::held(&watcher.popup);
    shared.snapshot = Some(Map::from([
        ("next_at".into(), 120.into()),
        ("waiting".into(), 2.into()),
        ("running".into(), 1.into()),
    ]));
    shared.model.rows = Some(vec![
        car_machine::json::from_str(r#"{"state":"waiting_retry","eligible_at":3600,"hold":null}"#)
            .unwrap(),
    ]);
    shared.model.status = Some(Value::Object(Map::from([("enabled".into(), true.into())])));
    watcher.snapshot_now(&control, &mut shared);
    let now = shared.snapshot.as_ref().unwrap();
    assert_eq!(now.get("next_at"), Some(&3600.into()));
    assert_eq!(now.get("waiting"), Some(&1.into()));
    assert_eq!(now.get("running"), Some(&0.into()));
    drop(shared);
    let _ = std::fs::remove_dir_all(base);
}
