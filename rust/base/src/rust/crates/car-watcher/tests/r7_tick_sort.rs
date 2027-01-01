mod r7_tick;

macro_rules! case {
    ($test:ident,$build:expr,$tick:expr,$code:expr,$line:expr) => {
        #[test]
        fn $test() {
            r7_tick::check(stringify!($test), $build, $tick, |code, log, _| {
                assert_eq!(code, $code, "{log}");
                assert!(log.contains($line), "{log}");
                if $build == Some("Unreadable") {
                    assert!(!log.contains("failed (Unreadable)"), "{log}");
                }
            });
        }
    };
}
case!(
    newer_state,
    Some("StateFromNewerVersion"),
    None,
    4,
    "schema_newer_than_watcher"
);
case!(
    newer_record,
    None,
    Some("RecordSchemaMismatch"),
    4,
    "schema_newer_than_watcher"
);
case!(
    unread_before_engine,
    Some("Unreadable"),
    None,
    0,
    "watcher stopped"
);
case!(
    unread_with_engine,
    None,
    Some("Unreadable"),
    0,
    "tick failed (Unreadable)"
);
case!(
    store_before_engine,
    Some("StoreError"),
    None,
    0,
    "tick failed (StoreError)"
);
case!(
    upgrade_before_engine,
    Some("UpgradePending"),
    None,
    0,
    "tick failed (UpgradePending)"
);
case!(
    other_before_engine,
    Some("OSError"),
    None,
    0,
    concat!(
        car_config::product_text!(log_adapter, "initialising Codex adapter"),
        " failed (OSError)"
    )
);
case!(
    other_with_engine,
    None,
    Some("OSError"),
    0,
    "tick failed (OSError)"
);

/// The store is open and validated before a concurrent writer changes a row.
/// Neither the tick nor its poll reader may interpret a malformed flag as consent.
#[test]
fn odd_settings_refuse_the_tick_and_keep_the_poll_fallback() {
    use car_store::session::{Store, connect};
    use car_watcher::watchloop::{World, poll_interval};
    fn corrupt(store: &Store) {
        connect(&store.path).unwrap().execute_batch(
            "PRAGMA ignore_check_constraints=ON; UPDATE settings SET enabled=2, armed_at=10, poll_seconds=137;"
        ).unwrap();
    }
    const POLL: &str = "poll interval read failed (StoreError); no submission was made";
    r7_tick::check_with(
        "odd_settings_refuse_the_tick_and_keep_the_poll_fallback",
        None,
        None,
        |app| {
            let (store, _) = app.open_store().unwrap();
            corrupt(&store);
            assert_eq!(poll_interval(app, &store, None), 30);
            assert_eq!(poll_interval(app, &store, Some(17)), 17);
            let log = std::fs::read_to_string(&app.paths.log_file).unwrap();
            assert_eq!(log.matches(POLL).count(), 1, "{log}");
            connect(&store.path)
                .unwrap()
                .execute_batch("UPDATE settings SET enabled=1;")
                .unwrap();
            assert_eq!(poll_interval(app, &store, None), 137);
        },
        corrupt,
        |code, log, _| {
            assert_eq!(code, 0, "{log}");
            assert_eq!(log.matches(POLL).count(), 2, "{log}");
            assert!(
                log.contains("tick failed (StoreError); no submission was made"),
                "{log}"
            );
            assert!(!log.contains("auto-resume is "), "{log}");
        },
    );
}

#[test]
fn malformed_settings_never_supply_a_poll_or_consent() {
    use car_store::session::connect;
    use car_watcher::watchloop::{World, poll_interval};
    r7_tick::check_with(
        "malformed_settings_never_supply_a_poll_or_consent",
        None,
        None,
        |app| {
            let (store, _) = app.open_store().unwrap();
            let db = connect(&store.path).unwrap();
            // Only the scratch table has unconstrained columns. Exercise malformed and older schemas
            // against the already-open watcher connection, then put its original schema back.
            db.execute_batch("ALTER TABLE settings RENAME TO saved_settings;")
                .unwrap();
            for change in [
                "DELETE FROM settings",
                "UPDATE settings SET enabled=NULL",
                "UPDATE settings SET enabled='yes'",
                "UPDATE settings SET enabled=-1",
                "UPDATE settings SET poll_seconds=NULL",
                "UPDATE settings SET poll_seconds='bad'",
                "UPDATE settings SET poll_seconds=4",
                "UPDATE settings SET poll_seconds=3601",
                "UPDATE settings SET armed_at=NULL",
                "UPDATE settings SET armed_at='bad'",
                "UPDATE settings SET armed_at=0",
                "UPDATE settings SET armed_at=253402300800",
                "UPDATE settings SET observe_only=NULL",
                "UPDATE settings SET observe_only='bad'",
                "UPDATE settings SET observe_only=2",
                "ALTER TABLE settings DROP COLUMN enabled",
                "ALTER TABLE settings DROP COLUMN poll_seconds",
                "ALTER TABLE settings DROP COLUMN armed_at",
            ] {
                db.execute_batch("CREATE TABLE settings AS SELECT 1 singleton,1 enabled,10 armed_at,137 poll_seconds,0 observe_only;").unwrap();
                db.execute_batch(change).unwrap();
                assert!(store.settings_facts().is_err(), "{change}");
                assert_eq!(poll_interval(app, &store, None), 30, "{change}");
                db.execute_batch("DROP TABLE settings").unwrap();
            }
            db.execute_batch("CREATE TABLE settings AS SELECT 1 singleton,1 enabled,10 armed_at,137 poll_seconds;").unwrap();
            let facts = store.settings_facts().unwrap();
            assert!(facts.enabled && !facts.observe_only);
            assert_eq!(poll_interval(app, &store, None), 137);
            db.execute_batch("DROP TABLE settings; ALTER TABLE saved_settings RENAME TO settings;")
                .unwrap();
        },
        |_| {},
        |code, log, _| {
            assert_eq!(code, 0, "{log}");
            assert!(
                log.contains("auto-resume is disabled (kill switch active; no submissions)"),
                "{log}"
            );
        },
    );
}

#[test]
fn unvalidated_poll_arguments_keep_python_integer_conversion() {
    use car_machine::json::Value;
    use car_watcher::fail::{Fault, Res};
    fn poll_seconds(found: Option<&Value>) -> Res<i64> {
        match found {
            None => Err(Fault::named("KeyError", "poll_seconds")),
            Some(Value::Bool(flag)) => Ok(i64::from(*flag)),
            Some(Value::Int(number)) => number
                .as_i64()
                .ok_or_else(|| Fault::named("OverflowError", "")),
            Some(Value::Float(number)) if number.is_finite() => Ok(number.trunc() as i64),
            Some(Value::Float(_)) => Err(Fault::named("ValueError", "")),
            Some(Value::Str(text)) => {
                car_machine::pytext::parse_int(&car_watcher::fail::lossy(text), 10)
                    .and_then(|parsed| {
                        parsed.magnitude.and_then(|magnitude| {
                            i64::try_from(magnitude)
                                .ok()
                                .map(|n| if parsed.negative { -n } else { n })
                        })
                    })
                    .ok_or_else(|| Fault::named("ValueError", ""))
            }
            Some(_) => Err(Fault::named("TypeError", "")),
        }
    }
    assert_eq!(poll_seconds(Some(&Value::from("  +57 "))).unwrap(), 57);
    assert_eq!(poll_seconds(Some(&Value::Float(5.8))).unwrap(), 5);
    assert_eq!(poll_seconds(Some(&Value::Bool(true))).unwrap(), 1);
    assert_eq!(poll_seconds(None).unwrap_err().class(), "KeyError");
    assert!(poll_seconds(Some(&car_machine::json::NULL)).is_err());
}

#[test]
fn quiet_hours_saved_after_start_are_read_before_the_first_tick() {
    r7_tick::check_with(
        "quiet_hours_saved_after_start_are_read_before_the_first_tick",
        None,
        None,
        |app| {
            std::fs::write(
                app.paths.path(car_config::Which::SettingsFile),
                r#"{"quiet_hours_start":"18:00","quiet_hours_end":"08:00"}"#,
            )
            .unwrap();
        },
        |_| {},
        |code, log, _| {
            assert_eq!(code, 0);
            assert!(log.contains("settings reloaded"), "{log}");
        },
    );
}

#[test]
fn rediscovery_reads_the_policy_before_building() {
    use car_machine::json::{Map, Value};
    use car_policy::plug::Guarded;
    use car_policy::settings::managed::Managed;
    use car_store::session::Store;
    use car_watcher::app::{App, EngineMaker};
    use car_watcher::fail::{Fault, Res};
    use car_watcher::watchloop::TickEngine;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;
    let test = "rediscovery_reads_the_policy_before_building";
    use car_watcher::watchloop::World;
    struct Retry(Rc<RefCell<Vec<Map>>>);
    impl EngineMaker for Retry {
        fn engine(
            &mut self,
            _: &Rc<Store>,
            values: &Map,
            _: &Managed,
            _: Arc<Guarded>,
        ) -> Res<Box<dyn TickEngine>> {
            self.0.borrow_mut().push(values.clone());
            Err(Fault::named("Unavailable", "retry"))
        }
    }
    let attempts = Rc::new(RefCell::new(vec![]));
    let Some(start) = r7_tick::isolated::start(test, Box::new(Retry(attempts.clone()))) else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    assert!(app.enter_home_lock().is_ok());
    assert!(app.engine(&store).is_err());
    std::fs::write(
        app.paths.path(car_config::Which::SettingsFile),
        r#"{"quiet_hours_start":"00:00","quiet_hours_end":"23:59","observe_only":true}"#,
    )
    .unwrap();
    assert!(app.engine(&store).is_err());
    assert_eq!(attempts.borrow()[1]["observe_only"], Value::Bool(true));
    assert_eq!(
        attempts.borrow()[1]["quiet_hours_start"],
        Value::from("00:00")
    );
}

#[test]
fn status_off_retries_after_a_sharing_violation() {
    use car_machine::json::NULL;
    use car_policy::settings::statusfile;
    use car_watcher::app::{App, EngineMaker};
    use car_watcher::health::{Health, OwnProcess};
    use car_watcher::watchloop::World;
    use std::os::windows::fs::OpenOptionsExt;
    struct Stub;
    impl OwnProcess for Stub {
        fn memory(&self) -> Option<(u64, u64)> {
            None
        }
        fn sign_in(&self) -> Option<String> {
            None
        }
        fn booted_at(&self) -> Option<f64> {
            None
        }
    }
    impl EngineMaker for Stub {
        fn engine(
            &mut self,
            _: &std::rc::Rc<car_store::session::Store>,
            _: &car_machine::json::Map,
            _: &car_policy::settings::managed::Managed,
            _: std::sync::Arc<car_policy::plug::Guarded>,
        ) -> car_watcher::fail::Res<Box<dyn car_watcher::watchloop::TickEngine>> {
            unreachable!()
        }
    }
    let Some(start) = r7_tick::isolated::start(
        "status_off_retries_after_a_sharing_violation",
        Box::new(Stub),
    ) else {
        return;
    };
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    let path = app
        .paths
        .path(car_config::Which::StateDir)
        .join("status.json");
    std::fs::write(&path, format!(r#"{{"format":"{}"}}"#, statusfile::FORMAT)).unwrap();
    let mut health = Health::new(
        &path.to_string_lossy(),
        "0",
        Box::new(Stub),
        Box::new(|| 0.),
    );
    let mut off = || {
        health
            .status(&store, &NULL, true, "", &*app.os(), &|_| {})
            .unwrap()
    };
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    off();
    drop(held);
    assert!(path.exists());
    off();
    assert!(!path.exists());
}

mod retirement {
    use super::r7_tick;
    use car_machine::json::{Map, Value};
    use car_store::records::Register;
    use car_watcher::app::{App, NotJoined};
    use car_watcher::homes::{HeldLock, HomeBackend, HomeRun, Homes};
    use car_watcher::watchloop::World;
    use std::rc::Rc;

    struct Held;
    impl HeldLock for Held {
        fn identity(&self) -> Option<String> {
            None
        }
        fn held(&self) -> bool {
            true
        }
        fn exit(&mut self) {}
    }
    impl HomeBackend for Held {
        fn app_identity(&mut self) -> car_watcher::fail::Res<Value> {
            Ok(Value::Null)
        }
    }

    pub(super) fn removed(test: &str, state: &str) {
        let Some(start) = r7_tick::isolated::start(test, Box::new(NotJoined)) else {
            return;
        };
        let mut app = App::new(start);
        let (store, _) = app.open_store().unwrap();
        let database = app
            .paths
            .path(car_config::Which::StateDir)
            .join("state.sqlite");
        let path = database
            .with_file_name("offline")
            .to_string_lossy()
            .into_owned();
        let mut settings = Map::new();
        let entry = Map::from_iter([
            ("path".into(), Value::from(path.as_str())),
            ("alias".into(), Value::from("Other")),
        ]);
        settings.insert(
            "codex_homes".into(),
            Value::Array(vec![Value::Object(entry)]),
        );
        app.harness_assign_settings(Some(settings.clone()), None);
        let key = Homes::configured(&app)[0].0.clone();
        let mut homes = Homes::new();
        homes.sync(&mut app, &store).unwrap();
        let id = "a".repeat(64);
        let mut detection = Map::new();
        for (name, value) in [
            (
                "thread_id",
                Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
            ),
            (
                "turn_id",
                Value::from("0a1b2c3d-0002-7000-8000-000000000001"),
            ),
            ("completed_at", Value::Float(1790000000.)),
            ("started_at", Value::Float(1789999995.)),
            ("ordinal", Value::from(2)),
            ("interruption_id", Value::from(id.as_str())),
            ("reset_at", Value::Float(1790000500.)),
            ("limit_type", Value::from("codex.primary")),
            ("uncertain", Value::Bool(false)),
            ("category", Value::from("usage_limit")),
        ] {
            detection.insert(name.into(), value);
        }
        assert!(
            store
                .register(
                    &detection,
                    1790000005.,
                    &Register {
                        home_key: key.clone().into(),
                        ..Default::default()
                    }
                )
                .unwrap()
        );
        let db = car_store::session::connect(&database).unwrap();
        app.harness_assign_settings(Some(Map::new()), None);
        let single = car_policy::settings::products::THIS.homes
            != car_policy::settings::products::Use::Active;
        if state == "offline" || state == "busy" {
            if state == "busy" {
                db.execute_batch("CREATE TRIGGER refuse BEFORE UPDATE ON interruptions BEGIN SELECT RAISE(ABORT, 'busy'); END;").unwrap();
                assert_eq!(homes.sync(&mut app, &store).is_err(), !single);
                db.execute_batch("DROP TRIGGER refuse").unwrap();
                app.harness_assign_settings(Some(settings), None);
            }
            homes.sync(&mut app, &store).unwrap();
        } else {
            homes.runs.push(HomeRun {
                key,
                path,
                alias: "Other".into(),
                lock: Rc::new(std::cell::RefCell::new(Box::new(Held))),
                backend: Box::new(Held),
                engine: Box::new(r7_tick::Engine {
                    policy: None,
                    store: store.clone(),
                    failure: None,
                }),
                retiring: false,
                other_home: false,
                asked_at: 0.,
            });
            db.execute("UPDATE interruptions SET state=?1, recovery_turn_id='0a1b2c3d-0004-7000-8000-000000000001', submitted_at=1790000006., queue_id='0a1b2c3d-0005-7000-8000-000000000001'",[state]).unwrap();
            for _ in 0..3 {
                homes.sync(&mut app, &store).unwrap();
                if single {
                    assert!(!homes.runs[0].retiring);
                    assert_eq!(
                        db.query_row("SELECT state FROM interruptions", [], |r| r
                            .get::<_, String>(0))
                            .unwrap(),
                        state
                    );
                    continue;
                }
                assert!(homes.runs.first().is_some_and(|run| run.retiring));
                homes.tick(&mut app, &mut |_, _| Ok(())).unwrap();
            }
            if single {
                return;
            }
            if state == "queued" {
                db.execute_batch("UPDATE interruptions SET state='waiting_retry', queue_id=NULL, recovery_turn_id=NULL;").unwrap();
            } else {
                db.execute_batch(
                    "UPDATE interruptions SET state='recovered', outcome_at=1790000010.;",
                )
                .unwrap();
            }
            homes.sync(&mut app, &store).unwrap();
            assert!(homes.runs.is_empty());
        }
        let actual: String = db
            .query_row("SELECT state FROM interruptions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            actual,
            if single {
                "waiting_reset"
            } else if state.starts_with("turn_") {
                "recovered"
            } else {
                "cancelled"
            }
        );
    }
}

#[test]
fn retiring_running() {
    retirement::removed("retiring_running", "turn_started")
}
#[test]
fn retiring_finishing() {
    retirement::removed("retiring_finishing", "turn_completed")
}
#[test]
fn retiring_offline() {
    retirement::removed("retiring_offline", "offline")
}
#[test]
fn retiring_withdrawn() {
    retirement::removed("retiring_withdrawn", "queued")
}
#[test]
fn retiring_busy() {
    retirement::removed("retiring_busy", "busy")
}

#[path = "r7_tick/first.rs"]
mod first;

#[test]
fn first_tick_keeps_unchanged_settings() {
    first::check("first_tick_keeps_unchanged_settings", false);
}

#[test]
fn first_tick_honours_quiet_hours_saved_during_discovery() {
    first::check(
        "first_tick_honours_quiet_hours_saved_during_discovery",
        true,
    );
}
