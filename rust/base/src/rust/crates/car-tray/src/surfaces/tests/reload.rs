use super::*;

#[test]
fn tray_menu_failure_opens_feedback() {
    struct Refused;
    impl crate::pump::Core for Refused {
        fn next(&self, _: u32) -> Option<String> {
            None
        }
        fn stop(&self) -> i32 {
            0
        }
        fn post(&self, _: Action) -> Value {
            decode(r#"{"ok":false}"#)
        }
    }
    for (id, missing) in [(2, false), (5, false), (2, true), (5, true)] {
        let (mut h, _) = host();
        h.actions = Actions::isolated(std::sync::Arc::new(Refused));
        h.icon.as_mut().unwrap().content.catalog = crate::stage::catalog("en");
        let told = Rc::new(RefCell::new(vec![]));
        h.views.popup = Some(Box::new(StandIn(told.clone(), false)));
        h.views.snapshot(&decode(
            r#"{"view":{"title":"Example"},"read":true,"menus":[]}"#,
        ));
        if missing {
            h.views
                .snapshot(&decode(r#"{"view":null,"read":true,"menus":[]}"#));
        }
        told.borrow_mut().clear();
        h.act(id);
        let until = Instant::now() + Duration::from_secs(2);
        while told.borrow().is_empty() && Instant::now() < until {
            h.messages();
            std::thread::yield_now();
        }
        assert!(told.borrow().iter().any(|s| s == "Show"), "{id}: {told:?}");
        let expected = car_words::l10n::catalog("en")
            .get("action.failed")
            .unwrap()
            .to_owned();
        assert!(told.borrow().contains(&expected), "{id}: {told:?}");
    }
}

#[test]
fn tray_reload_off_hides_open_windows_and_survives_explorer_restart() {
    use car_platform::ui::tray::Change;
    let (mut h, _) = host();
    h.open(Open::Show);
    assert!(h.views.visible());
    h.icon.as_ref().unwrap().tray.calls.take();
    h.settings(&decode(r#"{"show_tray":false}"#));
    assert!(!h.views.visible());
    let tray = &h.icon.as_ref().unwrap().tray;
    assert!(tray.calls.take().contains(&Change::Delete));
    tray.messages
        .borrow_mut()
        .extend([Message::Restart, Message::Timer(1)]);
    h.messages();
    assert!(
        !h.icon
            .as_ref()
            .unwrap()
            .tray
            .calls
            .take()
            .contains(&Change::Add)
    );
    h.settings(&decode(r#"{"show_tray":true}"#));
    assert!(
        h.icon
            .as_ref()
            .unwrap()
            .tray
            .calls
            .take()
            .contains(&Change::Add)
    );
}

#[test]
fn tray_unavailable_replaces_idle_and_withdraws_toggle() {
    let data = decode(r#"{"unavailable":true}"#);
    let catalog = crate::stage::catalog("en");
    let entries = menu::items(&data, &catalog, 0., true, true);
    assert_eq!(words::light(&data, 0., false), "attention");
    assert!(
        words::parts(&data, &catalog, 0., "")
            .tooltip()
            .contains(text(&catalog, "pending.unavailable"))
    );
    assert!(
        !entries
            .iter()
            .any(|e| crate::wire::get(e, "id") == &2.into())
    );
}
