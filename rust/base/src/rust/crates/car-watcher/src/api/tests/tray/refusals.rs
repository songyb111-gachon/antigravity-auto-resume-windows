use super::*;
use car_machine::json::NULL;

#[test]
fn tray_refusals_stop_catalog_work() {
    use crate::watchloop::World;
    car_platform::powerdown::refuse_power_actions();
    let (watcher, base, state) = watched("refusals");
    let paths = watcher.paths().unwrap();
    let events = Arc::new(Events::for_host());
    let popup = crate::surface::new_popup();
    let mut app = App::new(Start {
        plug: Arc::new(null(&paths)),
        paths,
        project_root: watcher.project_root.clone(),
        codex_home: base.join("codex").to_string_lossy().into_owned(),
        host: Arc::new(car_control::host::SystemHost::new(&watcher.project_root)),
        events: Arc::clone(&events),
        maker: Box::new(NotJoined),
        popup: popup.clone(),
    });
    let store =
        car_store::Store::open(std::path::Path::new(&state), Arc::new(crate::app::Probe)).unwrap();
    let mut settings = app.harness_settings().0.clone();
    settings.insert("show_tray".into(), true.into());
    app.harness_assign_settings(Some(settings), None);
    let catalog = crate::surface::catalog();
    for _ in 0..3 {
        assert!(events.start_surfaces("", &catalog, &NULL, "", ""));
        assert!(events.next(Duration::ZERO).is_some());
        events.closed();
    }
    crate::surface::held(&popup).language = "unchanged".into();
    for _ in 0..2 {
        app.update_tray(&store, false);
        assert_eq!(crate::surface::held(&popup).language, "unchanged");
        assert!(events.next(Duration::ZERO).is_none());
    }
    drop((store, app));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn tray_refusals_outvote_a_late_start() {
    for start_first in [false, true] {
        let events = Events::new();
        assert!(events.start_surfaces("", &crate::surface::catalog(), &NULL, "", ""));
        if start_first {
            events.tray_started(true);
        }
        events.closed();
        events.tray_started(true);
        assert!(!events.tray_requested(), "{start_first}");
    }
}
