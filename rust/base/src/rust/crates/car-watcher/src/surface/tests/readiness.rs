use super::*;

#[test]
fn real_popup_readiness_matches_the_event_even_after_a_failed_refresh() {
    use car_surface::wire::{NotReady, PopupField};
    let mut shared = Shared::default();
    shared.adopt(&catalog());
    let now = 1_700_000_000.0;
    let mut control = SlowWrite {
        entered: std::sync::mpsc::channel().0,
        release: Mutex::new(std::sync::mpsc::channel().1),
        reads: std::sync::atomic::AtomicUsize::new(0),
        rows: None,
    };
    let check = |shared: &mut Shared, expected: Readiness| {
        let field = shared.field(now);
        assert_eq!(field.readiness, expected);
        let want = match field.readiness {
            Readiness::NeverRead => Err(NotReady::NeverRead),
            Readiness::ReadFailed => Err(NotReady::ReadFailed),
            Readiness::NoStatus => Err(NotReady::NoStatus),
            Readiness::Ready => Ok(()),
        };
        let raw = Value::Object(field.map);
        let bytes =
            car_machine::json::to_string(&raw, &car_machine::json::Options::wire()).unwrap();
        let wire = PopupField::read(car_machine::compat::loads(&bytes).unwrap()).unwrap();
        assert_eq!(wire.ready(), want);
        assert_eq!(
            car_machine::json::to_string(&wire.into_value(), &car_machine::json::Options::wire())
                .unwrap(),
            bytes
        );
    };
    check(&mut shared, Readiness::NeverRead);
    shared.read(&control, now);
    check(&mut shared, Readiness::ReadFailed);
    control.rows = Some(vec![Value::Object(Map::from([
        ("interruption_id".into(), Value::from("example")),
        ("thread_id".into(), Value::from("thread")),
        ("state".into(), Value::from("waiting_retry")),
    ]))]);
    shared.read(&control, now);
    check(&mut shared, Readiness::Ready);
    let retained = control.rows.take();
    shared.read(&control, now);
    assert!(shared.model.read_failed);
    assert_eq!(shared.model.rows, retained);
    check(&mut shared, Readiness::ReadFailed);
    let unavailable = shared.field(now).map;
    assert_eq!(unavailable.get("menus"), Some(&Value::Array(vec![])));
    control.rows = Some(Vec::new());
    shared.read(&control, now);
    check(&mut shared, Readiness::Ready);
    assert_eq!(shared.model.rows, Some(Vec::new()));
    shared.model.status = None;
    check(&mut shared, Readiness::NoStatus);
}

#[test]
fn popup_clock_carries_the_deadlines_of_the_drawn_rows() {
    let mut shared = Shared::default();
    shared.adopt(&catalog());
    let row = car_machine::compat::loads(
        r#"{"interruption_id":"example","thread_id":"thread","state":"waiting_retry","eligible_at":110}"#,
    ).unwrap();
    shared.model.rows = Some(vec![row]);
    shared.model.notice_key = Some("action.failed".into());
    shared.model.notice_until = 105.;
    let field = shared.field(100.).map;
    let Some(Value::Object(view)) = field.get("view") else {
        panic!()
    };
    assert_eq!(view.get("notice_until"), Some(&Value::Float(105.)));
    assert_eq!(view.get("next_at"), Some(&Value::Float(110.)));
    let Some(Value::Array(tasks)) = view.get("tasks") else {
        panic!()
    };
    let Value::Object(task) = &tasks[0] else {
        panic!()
    };
    assert!(car_machine::pytext::py_str(&task["pattern"]).contains("{time}"));
}

#[test]
fn tooltip_distinguishes_started_turns_from_every_other_pending_state() {
    use car_machine::vocab_gen::domain_states::{STATES, TERMINAL, WAITING};
    let mut shared = Shared::default();
    let mut snapshot = Map::new();
    for &state in STATES.iter().filter(|s| !TERMINAL.contains(s)) {
        shared.model.rows = Some(vec![Value::Object(Map::from([(
            "state".into(),
            state.into(),
        )]))]);
        shared.sync_counts(&mut snapshot);
        assert_eq!(
            snapshot["waiting"],
            Value::from(i64::from(WAITING.contains(&state)))
        );
        assert_eq!(
            snapshot.get("recovering") == Some(&true.into()),
            !WAITING.contains(&state) && state != "turn_started",
            "{state}"
        );
    }
}
