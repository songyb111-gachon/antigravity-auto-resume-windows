use super::*;
#[test]
fn menu_and_popup_refresh_the_stored_switch_before_the_next_tick() {
    let base = std::env::temp_dir().join(format!("car-hunt-toggle-{}", std::process::id()));
    let home = base.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let home_text = home.to_string_lossy().into_owned();
    let project_root = base.join("app").to_string_lossy().into_owned();
    let paths = crate::app::paths(Some(&home_text), &project_root).unwrap();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let watcher = Watcher {
        events: Arc::new(Events::new()),
        state: Arc::new(Mutex::new(Some(paths.state_dir))),
        home: Some(home_text),
        project_root,
        plug: Arc::new(SharedPlug::new(counting)),
        popup: crate::surface::new_popup(),
        acted: Default::default(),
        thread: Mutex::new(None),
    };
    let control = watcher.control().unwrap();
    control.set_enabled(false).unwrap();
    {
        let mut popup = crate::surface::held(&watcher.popup);
        popup.adopt(&crate::surface::catalog());
        popup.snapshot = Some(Map::from([("enabled".into(), false.into())]));
    }
    for (kind, enabled) in [("toggle", true), ("popup", false)] {
        let args = Map::from([
            ("paused".into(), enabled.into()),
            ("call".into(), "set_enabled".into()),
            ("args".into(), Value::Array(vec![enabled.into()])),
        ]);
        let Value::Object(reply) = &watcher.act(match kind {
            "toggle" => Act::Toggle(&args),
            "popup" => Act::Popup(&args),
            _ => unreachable!(),
        }) else {
            panic!()
        };
        assert_eq!(reply.get("ok"), Some(&true.into()), "{reply:?}");
        let event = watcher.events.next(std::time::Duration::ZERO);
        let Some(Value::Object(event)) = &event else {
            panic!("no snapshot for {kind}")
        };
        let Some(Value::Object(s)) = event.get("snapshot") else {
            panic!()
        };
        assert_eq!(s.get("enabled"), Some(&enabled.into()));
        if kind == "popup" {
            let Some(Value::Object(field)) = event.get("popup") else {
                panic!()
            };
            assert!(reply.contains_key("revision"));
            assert_eq!(field.get("revision"), reply.get("revision"));
        }
    }
    drop(control);
    drop(watcher);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn seen_is_bounded_by_the_presented_failure() {
    let base = std::env::temp_dir().join(format!("car-hunt-mark-{}", std::process::id()));
    let home = base.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let text = home.to_string_lossy().into_owned();
    let paths = crate::app::paths(Some(&text), &text).unwrap();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let watcher = Watcher {
        events: Arc::new(Events::new()),
        state: Arc::new(Mutex::new(Some(paths.state_dir))),
        home: Some(text.clone()),
        project_root: text,
        plug: Arc::new(SharedPlug::new(counting)),
        popup: crate::surface::new_popup(),
        acted: Default::default(),
        thread: Mutex::new(None),
    };
    let control = watcher.control().unwrap();
    watcher.act(Act::FailureSeen(&Map::from([(
        "through".into(),
        10.into(),
    )])));
    assert_eq!(control.failure_seen_at().unwrap(), Some(10.));
    assert!(
        control
            .failure_unseen(Some(&Map::from([("failed_at".into(), 20.into())])))
            .unwrap()
    );
    let _ = std::fs::remove_dir_all(base);
}

/// A watcher with a home of its own, which folder that is, and its state's.
fn watched(name: &str) -> (Watcher, std::path::PathBuf, String) {
    let base = std::env::temp_dir().join(format!("car-tick-{name}-{}", std::process::id()));
    let home = base.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let text = home.to_string_lossy().into_owned();
    let paths = crate::app::paths(Some(&text), &text).unwrap();
    std::fs::create_dir_all(&paths.state_dir).unwrap();
    let popup = crate::surface::new_popup();
    let acted = crate::surface::held(&popup).acted.clone();
    let watcher = Watcher {
        events: Arc::new(Events::new()),
        state: Arc::new(Mutex::new(Some(paths.state_dir.clone()))),
        home: Some(text.clone()),
        project_root: text,
        plug: Arc::new(SharedPlug::new(counting)),
        popup,
        acted,
        thread: Mutex::new(None),
    };
    (watcher, base, paths.state_dir)
}

mod actions;
mod refusals;

/// The tick asked before the click, and gets the popup after it: the dot is gone, and nothing is armed any more.
#[test]
fn a_tick_that_began_before_a_click_does_not_take_the_icons_answer_back() {
    let (watcher, base, state) = watched("answers");
    let control = watcher.control().unwrap();
    control.set_enabled(true).unwrap();
    let store =
        car_store::Store::open(std::path::Path::new(&state), Arc::new(crate::app::Probe)).unwrap();
    let look = control.look(&store).unwrap();
    let marks = Map::from([("failed_at".into(), 10.into())]);
    let asked = Map::from([
        ("failures".into(), Value::Object(marks)),
        ("failure_unseen".into(), true.into()),
        ("power_armed".into(), "sleep".into()),
    ]);
    crate::surface::held(&watcher.popup).snapshot = Some(asked.clone());
    let before = watcher.acted.count();
    let next = || {
        let Some(Value::Object(event)) = &watcher.events.next(std::time::Duration::ZERO) else {
            panic!("a snapshot")
        };
        let Some(Value::Object(snapshot)) = event.get("snapshot") else {
            panic!()
        };
        ["failure_unseen", "power_armed"].map(|key| snapshot.get(key).cloned())
    };
    let settled = [Some(false.into()), Some(Value::Null)];
    watcher.act(Act::FailureSeen(&Map::from([(
        "through".into(),
        10.into(),
    )])));
    assert_eq!(next(), settled);
    let live = crate::surface::ControlPopup {
        control: &control,
        source: None,
    };
    let (seen, now) = ((&store, &look), 1_700_000_000.);
    crate::surface::tick_view(
        &watcher.popup,
        live,
        seen,
        before,
        asked,
        now,
        &watcher.events,
    );
    assert_eq!(next(), settled);
    drop((store, control, watcher));
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn a_ticks_snapshot_is_sent_before_a_click_can_send_a_newer_one() {
    let (watcher, base, state) = watched("order");
    let control = watcher.control().unwrap();
    control.set_enabled(true).unwrap();
    let store =
        car_store::Store::open(std::path::Path::new(&state), Arc::new(crate::app::Probe)).unwrap();
    let look = control.look(&store).unwrap();
    let next = || watcher.events.next(std::time::Duration::ZERO);
    std::thread::scope(|scope| {
        // Whoever gets the popup next, once the tick has drawn, finds its snapshot sent.
        let click = scope.spawn(|| {
            loop {
                if crate::surface::held(&watcher.popup).snapshot.is_some() {
                    return next();
                }
                std::thread::yield_now();
            }
        });
        let tick = || {
            crate::surface::tick_view(
                &watcher.popup,
                crate::surface::ControlPopup {
                    control: &control,
                    source: None,
                },
                (&store, &look),
                0,
                Map::from([("enabled".into(), true.into())]),
                1_700_000_000.,
                &watcher.events,
            )
        };
        // The other thread may hold the popup for the moment it looks: the tick then sends nothing.
        while crate::surface::held(&watcher.popup).snapshot.is_none() {
            tick();
        }
        let sent = click.join().unwrap();
        assert!(sent.is_some(), "drawn, and not sent yet");
    });
    drop((store, control, watcher));
    let _ = std::fs::remove_dir_all(base);
}
