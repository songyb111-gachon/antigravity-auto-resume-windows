use super::*;

#[test]
fn tray_stop_retires_an_owed_start_but_host_shutdown_does_not() {
    let root = std::env::temp_dir().join(format!("car-owed-tray-{}", std::process::id()));
    std::fs::create_dir_all(root.join("app")).unwrap();
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::write(root.join(car_config::names::OWNER_MARKER), "ours").unwrap();
    let path = root.join(car_config::names::INSTALLING);
    std::fs::write(&path, "standard running off 1.0").unwrap();
    let watcher = Watcher {
        events: Arc::new(Events::new()),
        state: Arc::new(Mutex::new(Some(
            root.join("config").to_string_lossy().into_owned(),
        ))),
        home: Some(root.to_string_lossy().into_owned()),
        project_root: root.join("app").to_string_lossy().into_owned(),
        plug: Arc::new(SharedPlug::new(null)),
        popup: crate::surface::new_popup(),
        acted: Default::default(),
        thread: Mutex::new(None),
    };
    watcher.stop();
    assert!(path.exists());
    watcher.act(Act::Stop);
    assert!(!path.exists());
    // The stop can also arrive while the launcher still waits for its start event.
    *watcher.state.lock().unwrap() = None;
    std::fs::write(&path, "standard running off 1.0").unwrap();
    watcher.act(Act::Stop);
    let result = path.exists();
    std::fs::remove_dir_all(root).unwrap();
    assert!(!result);
}
