//! Pin the cost of a failed read and a click that ends during the tray question.
#[path = "r7_tick/isolated.rs"]
mod isolated;
use car_control::Control;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Answer, Guarded, Hook, Plug, Surface};
use car_store::{records::Register, session::connect};
use car_watcher::{
    app::{App, NotJoined},
    surface::{ControlPopup, held},
    watchloop::World,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Click = Box<dyn FnOnce() + Send>;
#[derive(Default)]
struct Questions {
    calls: Mutex<Vec<Surface>>,
    click: Mutex<Option<Click>>,
}
impl Plug for ArcQuestions {
    fn surface(&self, name: Surface, _: &Value) -> Hook<Value> {
        self.0.calls.lock().unwrap().push(name);
        if name == Surface::Tray
            && let Some(click) = self.0.click.lock().unwrap().take()
        {
            click();
        }
        Ok(Answer::Defer)
    }
}
struct ArcQuestions(Arc<Questions>);

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(map) = value else {
        panic!("expected an object for {key}")
    };
    map.get(key).unwrap_or_else(|| panic!("missing {key}"))
}
fn snapshot(events: &car_watcher::events::Events) -> Value {
    let event = events.next(Duration::ZERO).expect("snapshot");
    assert_eq!(field(&event, "kind"), &Value::from("snapshot"));
    assert_eq!(field(field(&event, "popup"), "read"), &Value::Bool(true));
    assert_eq!(events.next(Duration::ZERO), None);
    event
}
fn questions(start: &mut car_watcher::app::Start) -> Arc<Questions> {
    let q = Arc::new(Questions::default());
    start.plug = Arc::new(Guarded::new(Box::new(ArcQuestions(q.clone()))));
    q
}

#[test]
fn completed_click_wins_over_earlier_read() {
    const SEED: u64 = 0x7629ac7;
    eprintln!("click seed {SEED:#x}");
    let Some(mut start) = isolated::start(
        "completed_click_wins_over_earlier_read",
        Box::new(NotJoined),
    ) else {
        return;
    };
    let q = questions(&mut start);
    let (popup, events, host) = (
        start.popup.clone(),
        start.events.clone(),
        start.host.clone(),
    );
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    let mut seed = SEED;
    for round in 0..50 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let delay = Duration::from_micros((seed >> 32) % 8000);
        let enabled = !store.settings_facts().unwrap().enabled;
        let (paths, host, popup) = (app.paths.clone(), host.clone(), popup.clone());
        *q.click.lock().unwrap() = Some(Box::new(move || {
            std::thread::spawn(move || {
                let control = Control::new(paths, host, Arc::new(Guarded::null()));
                let live = ControlPopup {
                    control: &control,
                    source: None,
                };
                let mut guard = held(&popup);
                std::thread::sleep(delay);
                let reply = guard.act(
                    &live,
                    "set_enabled",
                    &Value::Array(vec![Value::Bool(enabled)]),
                    100.,
                );
                assert_eq!(field(&reply, "ok"), &Value::Bool(true), "{reply:?}");
            })
            .join()
            .unwrap();
        }));
        app.update_tray(&store, false);
        assert_eq!(
            store.settings_facts().unwrap().enabled,
            enabled,
            "round {round}"
        );
        let event = snapshot(&events);
        let view = field(field(&event, "popup"), "view");
        assert_eq!(
            field(view, "paused"),
            &Value::Bool(!enabled),
            "seed {SEED:#x}, round {round}"
        );
        assert_eq!(
            std::mem::take(&mut *q.calls.lock().unwrap()),
            [Surface::Tray, Surface::Status]
        );
    }
}

fn detection(key: char, thread: &str) -> Map {
    let mut map = Map::new();
    let mut put = |name: &str, value: Value| {
        map.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(thread));
    put(
        "turn_id",
        Value::from("0a1b2c3d-0002-7000-8000-000000000002"),
    );
    put("completed_at", Value::Float(110.0));
    put("started_at", Value::Float(105.0));
    put("ordinal", Value::from(2));
    put("interruption_id", Value::from(key.to_string().repeat(64)));
    put("reset_at", Value::Float(150.0));
    put("limit_type", Value::from("codex.primary"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from("usage_limit"));
    map
}

#[test]
fn each_failure_costs_only_its_original_part() {
    let Some(mut start) = isolated::start(
        "each_failure_costs_only_its_original_part",
        Box::new(NotJoined),
    ) else {
        return;
    };
    let q = questions(&mut start);
    let (popup, events) = (start.popup.clone(), start.events.clone());
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    store
        .register(
            &detection('a', "0a1b2c3d-0001-7000-8000-000000000001"),
            100.,
            &Register::default(),
        )
        .unwrap();
    let db = connect(&store.path).unwrap();
    let mut check = |case: &str, expected: &[Surface]| {
        app.update_tray(&store, true);
        assert_eq!(
            std::mem::take(&mut *q.calls.lock().unwrap()),
            expected,
            "{case}"
        );
        if expected.is_empty() {
            // No ordinary snapshot or extra plug call. The previous rows become read-only.
            let event = snapshot(&events);
            assert_eq!(
                field(&event, "snapshot"),
                &Value::Object(Map::from([("unavailable".into(), true.into())])),
                "{case}"
            );
            let popup_field = field(&event, "popup");
            assert_eq!(field(popup_field, "menus"), &Value::Array(Vec::new()));
            let view = field(popup_field, "view");
            assert_eq!(field(view, "toggle_busy"), &Value::Bool(true));
            assert!(held(&popup).model.read_failed);
            assert_eq!(events.next(Duration::ZERO), None, "{case}");
        } else {
            let event = snapshot(&events);
            assert_eq!(
                field(field(&event, "snapshot"), "blocked"),
                &Value::Bool(true)
            );
            let guard = held(&popup);
            assert_eq!(guard.model.read_failed, expected.len() == 1, "{case}");
            assert_eq!(
                guard.model.rows.as_ref().unwrap().len(),
                1,
                "retained after {case}"
            );
        }
    };
    let both = &[Surface::Tray, Surface::Status];
    let tray = &[Surface::Tray];
    check("start", both);
    for (name, damage, restore, expected) in [
        (
            "pending",
            "UPDATE interruptions SET thread_id='bad'",
            "UPDATE interruptions SET thread_id='0a1b2c3d-0001-7000-8000-000000000001'",
            &[][..],
        ),
        (
            "settings",
            "UPDATE settings SET enabled=2",
            "UPDATE settings SET enabled=0",
            &[],
        ),
        (
            "marks",
            "ALTER TABLE interruptions RENAME COLUMN history_hidden_at TO hidden",
            "ALTER TABLE interruptions RENAME COLUMN hidden TO history_hidden_at",
            &[],
        ),
        (
            "tiers",
            "ALTER TABLE threads RENAME COLUMN tier TO missing",
            "ALTER TABLE threads RENAME COLUMN missing TO tier",
            tray,
        ),
        (
            "heartbeat",
            "ALTER TABLE watcher_status RENAME TO missing",
            "ALTER TABLE missing RENAME TO watcher_status",
            tray,
        ),
        (
            "counts",
            "UPDATE interruptions SET state=CAST(X'80' AS TEXT)",
            "UPDATE interruptions SET state='waiting_reset'",
            tray,
        ),
        (
            "disabled",
            "ALTER TABLE threads RENAME COLUMN enabled TO missing",
            "ALTER TABLE threads RENAME COLUMN missing TO enabled",
            tray,
        ),
    ] {
        db.execute_batch("PRAGMA ignore_check_constraints=ON")
            .unwrap();
        db.execute_batch(damage).unwrap();
        check(name, expected);
        if name == "disabled" {
            db.execute_batch("UPDATE interruptions SET last_error='app_server_unmatched: example'")
                .unwrap();
            check(
                "unmatched needs disabled",
                if !car_config::names::writes_reason("app_server_unmatched") {
                    tray
                } else {
                    &[]
                },
            );
        }
        db.execute_batch(restore).unwrap();
        check("restored", both);
    }
    let lock = held(&popup);
    app.update_tray(&store, false);
    assert_eq!(std::mem::take(&mut *q.calls.lock().unwrap()), *tray);
    assert_eq!(events.next(Duration::ZERO), None);
    drop(lock);
    app.update_tray(&store, false);
    snapshot(&events);
}
