use super::*;
use std::{cell::Cell, rc::Rc, sync::Arc};

struct Control(bool);
thread_local! {static WITHHELD:Cell<Option<bool>>=const{Cell::new(None)};}
impl PowerControl for Control {
    fn power_batch_finish(&self, _: &Value, _: f64) -> Res<Option<String>> {
        Ok(Some("done".into()))
    }
    fn read_power_action(&self, _: f64) -> Res<(String, Value)> {
        unreachable!()
    }
    fn power_batch_end(&self, _: &Value, _: &str, _: f64) -> Res<bool> {
        unreachable!()
    }
    fn power_withheld(&self, _: f64, active: bool, _: f64) -> Res<bool> {
        WITHHELD.set(Some(active));
        Ok(true)
    }
    fn power_refused(&self, _: f64) -> Res<bool> {
        panic!("no request reached Windows")
    }
    fn power_show(&self, _: &Value, _: &Value) -> Res<bool> {
        Ok(self.0)
    }
    fn plug_power(&self, _: &Value) -> Res<Option<Value>> {
        unreachable!()
    }
}
#[derive(Default)]
struct Pc {
    active: Cell<bool>,
    other: Cell<Option<i64>>,
    acted: Cell<bool>,
}
impl Powerdown for Rc<Pc> {
    fn available(&self, _: &Value) -> Res<(bool, Option<String>)> {
        Ok((true, None))
    }
    fn other_sessions(&self) -> Res<Value> {
        Ok(self.other.get().map_or(Value::Null, Value::from))
    }
    fn idle_seconds(&self) -> Res<Value> {
        Ok(if self.active.get() { 0 } else { 600 }.into())
    }
    fn act(&self, _: &Value) -> Res<Value> {
        self.acted.set(true);
        Ok(true.into())
    }
    fn last_error(&self) -> Res<Value> {
        Ok(Value::Null)
    }
}
#[test]
fn tray_failed_grace_write_does_not_start_a_countdown() {
    let path = std::env::temp_dir().join(format!("car-grace-write-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    let store = Store::open(&path, Arc::new(crate::app::Probe)).unwrap();
    let armed = Value::Object(map([
        ("action", "sleep".into()),
        ("grace_seconds", 120.into()),
        ("nonce", "aaaaaaaaaaaaaaaa".into()),
    ]));
    let notices = Cell::new(0);
    let look = Look {
        store: &store,
        engine: None,
        ok: true,
        waking: None,
        settings: &car_machine::json::NULL,
        managed: &Managed::default(),
        log: &|_| {},
        notice: &|_, _, _| {
            notices.set(notices.get() + 1);
            Ok(())
        },
        clock: &crate::clock::LogClock::here(),
    };
    let mut work = AfterWork::new(
        Box::new(Control(false)),
        Box::new(Rc::new(Pc::default())),
        Box::new(|| 500.),
    );
    work.start(&armed, 500., &look).unwrap();
    assert!(!work.counting());
    assert_eq!(notices.get(), 0);
    work.control = Box::new(Control(true));
    work.start(&armed, 510., &look).unwrap();
    assert_eq!(work.countdown.unwrap().until, 630.);
    assert_eq!(notices.get(), 1);
    drop(store);
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn input_during_the_final_notice_prevents_power() {
    let path = std::env::temp_dir().join(format!("car-hunt-input-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    let store = Store::open(&path, Arc::new(crate::app::Probe)).unwrap();
    store.set_enabled(true, 1.).unwrap();
    let armed = Value::Object(map([
        ("action", "sleep".into()),
        ("nonce", "aaaaaaaaaaaaaaaa".into()),
    ]));
    for (active, stopped, busy, others) in [
        (false, false, false, Some(0)),
        (true, false, false, Some(0)),
        (false, true, false, Some(0)),
        (false, false, true, Some(0)),
        (false, false, false, Some(1)),
        (false, false, false, None),
    ] {
        let running = Cell::new(false);
        let mut engine = FinalActivity(&running);
        let stop = Rc::new(Cell::new(false));
        let signal = stop.clone();
        let pc = Rc::new(Pc::default());
        pc.other.set(Some(0));
        let mut work = AfterWork::new(
            Box::new(Control(true)),
            Box::new(AtRequest(pc.clone(), move || signal.get())),
            Box::new(|| 500.),
        );
        let notice = |_: &str, _: Map, last: bool| {
            if last {
                running.set(busy);
                pc.other.set(others);
                pc.active.set(active);
                stop.set(stopped)
            }
            Ok(())
        };
        let mut look = Look {
            store: &store,
            engine: Some(&mut engine),
            ok: true,
            waking: None,
            settings: &car_machine::json::NULL,
            managed: &Managed::default(),
            log: &|_| {},
            notice: &notice,
            clock: &crate::clock::LogClock::here(),
        };
        work.finish(&armed, 500., &mut look, &[]).unwrap();
        let withheld = active || stopped || busy || others != Some(0);
        assert_eq!(WITHHELD.take(), withheld.then_some(active));
        if pc.acted.get() == withheld {
            drop(store);
            let _ = std::fs::remove_dir_all(&path);
            panic!(
                "unexpected act: active={active} stopped={stopped} busy={busy} others={others:?}"
            );
        }
    }
    drop(store);
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn no_power_request_with_another_session_or_an_unreadable_count() {
    for action in ["sleep", "hibernate", "shut_down"] {
        for count in [Some(1), None] {
            let pc = Rc::new(Pc::default());
            pc.other.set(count);
            let port = AtRequest(pc.clone(), || false);
            assert_eq!(
                port.act(&action.into()).unwrap(),
                Value::from("other_people"),
                "{action} {count:?}"
            );
            assert!(!pc.acted.get());
        }
    }
}

#[test]
fn a_failed_countdown_notice_leaves_no_countdown_to_expire() {
    let path = std::env::temp_dir().join(format!("car-power-notice-{}", std::process::id()));
    let store = Store::open(&path, Arc::new(crate::app::Probe)).unwrap();
    let mut work = AfterWork::new(
        Box::new(Control(true)),
        Box::new(Rc::new(Pc::default())),
        Box::new(|| 500.),
    );
    let armed = Value::Object(map([
        ("action", "sleep".into()),
        ("nonce", "aaaaaaaaaaaaaaaa".into()),
        ("grace_seconds", 60.into()),
    ]));
    let look = Look {
        store: &store,
        engine: None,
        ok: true,
        waking: None,
        settings: &car_machine::json::NULL,
        managed: &Managed::default(),
        log: &|_| {},
        notice: &|_, _, _| Err(Fault::named("OSError", "")),
        clock: &crate::clock::LogClock::here(),
    };
    let result = work.start(&armed, 500., &look);
    drop(store);
    std::fs::remove_dir_all(path).unwrap();
    assert!(result.is_err());
    assert!(work.countdown.is_none());
}

struct FinalActivity<'a>(&'a Cell<bool>);
impl Activity for FinalActivity<'_> {
    fn activity(&mut self, _: &[String]) -> Res<Value> {
        Ok(Value::Object(map([
            ("history", true.into()),
            ("running", i64::from(self.0.get()).into()),
            ("queued", 0.into()),
        ])))
    }
    fn follow_option(&self) -> Option<Value> {
        None
    }
}

#[test]
fn unreadable_or_lost_home_list_prevents_grace() {
    check_grace("list")
}
#[test]
fn a_session_blocks_sleep_before_any_notice() {
    check_grace("session")
}
#[test]
fn a_resume_restarts_grace() {
    check_grace("resume")
}
fn check_grace(case: &str) {
    let path = std::env::temp_dir().join(format!("car-grace-switch-{case}-{}", std::process::id()));
    let store = Store::open(&path, Arc::new(crate::app::Probe)).unwrap();
    store.set_enabled(true, 1.).unwrap();
    let pc = Rc::new(Pc::default());
    let mut work = AfterWork::new(
        Box::new(Control(true)),
        Box::new(pc.clone()),
        Box::new(|| 500.),
    );
    let armed = Value::Object(map([
        ("action", "sleep".into()),
        ("nonce", "aaaaaaaaaaaaaaaa".into()),
        ("grace_seconds", 120.into()),
    ]));
    let running = Cell::new(false);
    let mut engine = FinalActivity(&running);
    let notices = Cell::new(0);
    let mut look = Look {
        store: &store,
        engine: Some(&mut engine),
        ok: true,
        waking: None,
        settings: &car_machine::json::NULL,
        managed: &Managed::default(),
        log: &|_| {},
        notice: &|_, _, _| {
            notices.set(notices.get() + 1);
            Ok(())
        },
        clock: &crate::clock::LogClock::here(),
    };

    pc.other.set(Some(0));
    if case == "list" {
        let file = path.join("settings.json");
        std::fs::write(&file, b"{").unwrap();
        work.go(&armed, &[], 500., None, &mut look).unwrap();
        assert!(!work.counting());
        std::fs::write(&file, br#"{"codex_homes":[null]}"#).unwrap();
        work.go(&armed, &[], 500., None, &mut look).unwrap();
        assert!(!work.counting());
        std::fs::write(&file, b"{}").unwrap();
        std::fs::write(path.join(car_policy::settings::homes::LOST), b"lost").unwrap();
        work.go(&armed, &[], 500., None, &mut look).unwrap();
        assert!(!work.counting());
    } else if case == "session" {
        for count in [None, Some(1)] {
            pc.other.set(count);
            work.go(&armed, &[], 500., None, &mut look).unwrap();
            assert!(!work.counting());
            assert_eq!(notices.get(), 0);
        }
    } else {
        work.go(&armed, &[], 500., None, &mut look).unwrap();
        assert!(work.counting());
        store.set_enabled(false, 501.).unwrap();
        store.set_enabled(true, 502.).unwrap();
        work.go(&armed, &[], 515., None, &mut look).unwrap();
        assert_ne!(work.countdown.as_ref().map(|c| c.until), Some(620.));
    }
    drop(store);
    std::fs::remove_dir_all(path).unwrap();
}
