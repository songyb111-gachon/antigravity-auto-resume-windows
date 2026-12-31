//! Each start acquires a scratch lock and builds a fresh reader of the same Codex.
use super::*;

struct SimApp<'a> {
    side: &'a Side,
    neighbor: Option<&'a Side>,
    fail_rebuild: bool,
    settings: With,
    exits: Rc<std::cell::Cell<usize>>,
    check_at_cancel: Option<std::path::PathBuf>,
}

struct Lock(Rc<std::cell::Cell<usize>>);
impl HeldLock for Lock {
    fn identity(&self) -> Option<String> {
        Some("extra".into())
    }
    fn held(&self) -> bool {
        true
    }
    fn exit(&mut self) {
        self.0.set(self.0.get() + 1);
    }
}

impl HomesApp for SimApp<'_> {
    fn values(&self) -> Value {
        self.settings.values()
    }
    fn info(&self, _: &str) {}
    fn record_failure(&self, label: &str, failed: &Fault) {
        if self.fail_rebuild && label == "other Codex homes" {
            return;
        }
        panic!("{label}: {failed:?}")
    }
    fn now(&mut self) -> f64 {
        if let Some(dir) = &self.check_at_cancel {
            let db = rusqlite::Connection::open(dir.join("usage-answers.sqlite")).unwrap();
            let confirmed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM watched_folders WHERE removing=1)",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            if confirmed {
                // A competing settings edit at entry to the blocked cancellation.
                car_machine::pyfile::sole(&dir.join("settings.json.lock")).unwrap();
                self.check_at_cancel = None;
            }
        }
        self.side.clock.now()
    }
    fn monotonic(&mut self) -> f64 {
        self.side.clock.now() - BASE
    }
    fn path_os(&self) -> Arc<dyn car_policy::settings::os::Os + Send + Sync> {
        self.settings.path_os()
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        Some("sim".into())
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
    fn default_lock_identity(&self) -> Option<String> {
        Some("default".into())
    }
    fn codex_home(&self) -> String {
        self.side.base.join("other").to_str().unwrap().into()
    }
    fn extra_home_lock(&mut self, path: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        if self
            .neighbor
            .is_some_and(|s| s.codex() == std::path::Path::new(path))
        {
            return Ok(Box::new(Held));
        }
        assert_eq!(std::path::Path::new(path), self.side.codex());
        Ok(Box::new(Lock(self.exits.clone())))
    }
    fn home_backend(&mut self, _: &str, _: &str) -> Res<Box<dyn HomeBackend>> {
        Ok(Box::new(Asked))
    }
    fn home_engine(
        &mut self,
        store: &Rc<Store>,
        _: &str,
        _: &str,
        key: &str,
        _: Rc<RefCell<Box<dyn HeldLock>>>,
    ) -> Res<Box<dyn TickEngine>> {
        if let Some(side) = self.neighbor.filter(|s| folder_key(&s.codex()) == key) {
            return Ok(run(side, store, key).engine);
        }
        if self.fail_rebuild {
            return Err(Fault::named("OSError", "local rebuild"));
        }
        Ok(run(self.side, store, key).engine)
    }
}

fn app(side: &Side) -> SimApp<'_> {
    SimApp {
        side,
        neighbor: None,
        fail_rebuild: false,
        settings: With(vec![side.codex()]),
        exits: Rc::default(),
        check_at_cancel: None,
    }
}

#[test]
fn a_receipt_missed_at_registration_is_saved_before_restart() {
    let w = World::new("roles-retry-owner", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("default"), BASE);
    let mut app = app(&side);
    app.settings.0.clear();
    let mut homes = Homes::new();
    let folder = folder_key(&side.codex());
    let mut engine = side.engine(
        &w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    engine.default_home_key = folder.clone();
    let receipts =
        rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    receipts.execute_batch("BEGIN IMMEDIATE").unwrap();
    let thread = limit(&side, 1, BASE + 3600.);
    engine.tick().unwrap();
    let id = w.record(&thread);
    homes.sync(&mut app, &w.store).unwrap();
    receipts.execute_batch("ROLLBACK").unwrap();
    side.clock.turn(30.);
    homes.sync(&mut app, &w.store).unwrap();
    let reopened = Store::open(&w.store.state_dir, Arc::new(car_control::host::Probe)).unwrap();
    assert_eq!(reopened.schema_version().unwrap(), 5);
    assert_eq!(
        reopened.default_owner(&reopened.get(&id).unwrap().unwrap()),
        Some(folder)
    );
}

#[test]
fn adding_an_extra_during_a_receipts_lock_retries_at_the_next_look() {
    let w = World::new("roles-locked-open", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    let receipts =
        rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    receipts.execute_batch("BEGIN EXCLUSIVE").unwrap();
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(w.store.schema_version().unwrap(), 5);
    receipts.execute_batch("ROLLBACK").unwrap();
    side.clock.turn(30.);
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(homes.runs.len(), 1);
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(w.store.schema_version().unwrap(), 6);
    homes.close(&mut app);
}

#[test]
fn only_opening_another_home_changes_the_state_format() {
    let w = World::new("roles-open-format", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    let mut sync = |enabled, expected| {
        app.settings.0 = if enabled { vec![side.codex()] } else { vec![] };
        homes.sync(&mut app, &w.store).unwrap();
        assert_eq!(homes.runs.len(), usize::from(enabled));
        assert_eq!(w.store.schema_version().unwrap(), expected);
    };
    sync(false, 5);
    sync(true, 6);
    sync(false, 6);
    sync(true, 6);
    sync(false, 6);
    assert_eq!(app.exits.get(), 2);
    assert_eq!(
        std::fs::read_dir(&w.store.state_dir)
            .unwrap()
            .flatten()
            .filter(|e| e
                .file_name()
                .to_string_lossy()
                .starts_with("state.v5-backup-"))
            .count(),
        1
    );
}

#[test]
fn an_older_extra_only_needs_the_extension_if_it_left_work() {
    for pending in [true, false] {
        let mut w = World::new(&format!("roles-old-extra-{pending}"), &|_, _, _| {
            Arc::new(Guarded::null())
        });
        let thread = w.new_conversation();
        w.codex(|h| h.fail_usage(&thread, BASE, BASE + 3600.));
        w.tick(1.);
        let id = w.record(&thread);
        if !pending {
            w.store.cancel_interruption(&id, BASE + 2., "gui").unwrap();
        }
        let side = Side::at(&w.store.state_dir.join("extra"), BASE);
        let key = folder_key(&side.codex());
        rusqlite::Connection::open(&w.store.path)
            .unwrap()
            .execute(
                "UPDATE interruptions SET home_key=? WHERE interruption_id=?",
                [&key, &id],
            )
            .unwrap();
        assert_eq!(w.store.schema_version().unwrap(), 5);
        let mut app = app(&side);
        app.settings.0.clear();
        Homes::new().sync(&mut app, &w.store).unwrap();
        assert_eq!(field(&w.store, &thread, "state"), "cancelled");
        assert_eq!(
            w.store.schema_version().unwrap(),
            if pending { 6 } else { 5 }
        );
    }
}

#[test]
fn a_closed_run_is_watched_again_within_seconds() {
    for lost in [true, false] {
        let w = World::new(&format!("roles-back-{lost}"), &|_, _, _| {
            Arc::new(Guarded::null())
        });
        let side = Side::at(&w.store.state_dir.join("extra"), BASE);
        let mut app = app(&side);
        let mut homes = Homes::new();
        homes.sync(&mut app, &w.store).unwrap();
        assert_eq!(homes.runs.len(), 1);
        side.clock.turn(10.);
        let marker = w.store.state_dir.join(car_policy::settings::homes::LOST);
        if lost {
            std::fs::write(&marker, "lost").unwrap();
        }
        app.settings.0.clear();
        homes.sync(&mut app, &w.store).unwrap();
        assert_eq!(app.exits.get(), 1);
        if lost {
            std::fs::remove_file(&marker).unwrap();
        }
        side.clock.turn(10.);
        app.settings.0.push(side.codex());
        homes.sync(&mut app, &w.store).unwrap();
        assert_eq!(homes.runs.len(), 1);
        assert!(!homes.runs[0].retiring);
        let Value::Array(entries) = &homes.heartbeat(&app) else {
            panic!("missing extra")
        };
        let Value::Object(entry) = &entries[1] else {
            panic!("missing state")
        };
        assert_eq!(entry["state"], Value::from("watched"));
        homes.close(&mut app);
    }
}

#[test]
fn a_retired_queue_survives_restarts_until_a_pause_settles() {
    for just_before_removal in [false, true] {
        let w = World::new(
            &format!("roles-flight-{just_before_removal}"),
            &|_, _, _| Arc::new(Guarded::null()),
        );
        let side = Side::at(&w.store.state_dir.join("extra"), BASE);
        let mut app = app(&side);
        let mut homes = Homes::new();
        let thread = limit(&side, 1, BASE + 60.);
        homes.sync(&mut app, &w.store).unwrap();
        side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
        homes.runs[0].engine.tick().unwrap();
        side.clock.turn(130.);
        homes.runs[0].engine.tick().unwrap();
        assert_eq!(field(&w.store, &thread, "state"), "queued");
        app.settings.0.clear();
        if !just_before_removal {
            homes.sync(&mut app, &w.store).unwrap();
            assert!(homes.runs[0].retiring);
        }
        homes.close(&mut app);
        let next = limit(&side, 2, BASE + 600.);
        let mut homes = Homes::new();
        homes.sync(&mut app, &w.store).unwrap();
        assert_eq!(homes.runs.len(), 1);
        assert!(homes.runs[0].retiring);
        // Even if removal was first observed at startup, another restart
        // with the folder back must remember that the queue is retiring.
        if just_before_removal {
            homes.close(&mut app);
            app.settings.0.push(side.codex());
            homes = Homes::new();
            homes.sync(&mut app, &w.store).unwrap();
            assert!(homes.runs[0].retiring);
            app.settings.0.clear();
        }
        homes.runs[0].engine.tick().unwrap();
        assert!(
            w.store
                .all_records()
                .unwrap()
                .iter()
                .all(|row| row["thread_id"] != Value::from(next.as_str()))
        );
        w.store.set_enabled(false, side.clock.now()).unwrap();
        side.clock.turn(5.);
        homes.runs[0].engine.tick().unwrap();
        assert_eq!(field(&w.store, &thread, "state"), "withdrawn_unconfirmed");
        homes.close(&mut app);
        let mut homes = Homes::new();
        homes.sync(&mut app, &w.store).unwrap();
        assert!(homes.runs[0].retiring);
        side.clock.turn(1200.);
        homes.runs[0].engine.tick().unwrap();
        homes.sync(&mut app, &w.store).unwrap();
        assert!(homes.runs.is_empty());
        assert_eq!(field(&w.store, &thread, "state"), "cancelled");
        let exits = 3 + usize::from(just_before_removal);
        assert_eq!(app.exits.get(), exits);
        assert!(w.store.watched_folders().unwrap().is_empty());
        Homes::new().sync(&mut app, &w.store).unwrap();
        assert_eq!(app.exits.get(), exits);
        assert_eq!(side.sim.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn an_unwritable_note_does_not_stop_watching_or_retiring() {
    let w = World::new("roles-unwritable", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    std::fs::create_dir(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    let thread = limit(&side, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "waiting_reset");
    app.settings.0.clear();
    homes.sync(&mut app, &w.store).unwrap();
    assert!(homes.runs.is_empty());
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
}

#[test]
fn a_blocked_cancellation_leaves_settings_free_after_confirmation() {
    let w = World::new("roles-edit", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    let thread = limit(&side, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    let db = car_store::session::connect(&w.store.path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER busy BEFORE UPDATE ON interruptions BEGIN SELECT RAISE(ABORT,'busy'); END",
    )
    .unwrap();
    app.check_at_cancel = Some(w.store.state_dir.clone());
    app.settings.0.clear();
    assert!(homes.sync(&mut app, &w.store).is_err());
    assert!(app.check_at_cancel.is_none());
    db.execute_batch("DROP TRIGGER busy").unwrap();
    app.settings.0.push(side.codex());
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
    homes.close(&mut app);
}

#[test]
fn a_busy_removal_survives_restart_and_readdition() {
    removal_read(true);
}

#[test]
fn an_unreadable_removal_survives_restart_and_readdition() {
    removal_read(false);
}

fn removal_read(locked: bool) {
    let w = World::new(&format!("roles-busy-{locked}"), &|_, _, _| {
        Arc::new(Guarded::null())
    });
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    let thread = limit(&side, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    let db = car_store::session::connect(&w.store.path).unwrap();
    db.execute_batch(
        "CREATE TRIGGER busy BEFORE UPDATE ON interruptions BEGIN SELECT RAISE(ABORT,'busy'); END",
    )
    .unwrap();
    app.settings.0.clear();
    assert!(homes.sync(&mut app, &w.store).is_err());
    homes.close(&mut app);
    db.execute_batch("DROP TRIGGER busy").unwrap();
    side.clock.turn(200.);
    app.settings.0.push(side.codex());
    let path = w.store.state_dir.join("usage-answers.sqlite");
    let saved = path.with_extension("saved");
    let receipts = if locked {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("BEGIN EXCLUSIVE").unwrap();
        Some(db)
    } else {
        std::fs::rename(&path, &saved).unwrap();
        std::fs::create_dir(&path).unwrap();
        None
    };
    let mut homes = Homes::new();
    homes.sync(&mut app, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(side.sim.sends.load(Ordering::SeqCst), 0);
    if let Some(receipts) = receipts {
        receipts.execute_batch("ROLLBACK").unwrap();
    } else {
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(saved, path).unwrap();
    }
    side.clock.turn(30.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.runs[0].engine.tick().unwrap();
    assert_eq!(side.sim.sends.load(Ordering::SeqCst), 0);
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
    homes.close(&mut app);
}

#[test]
fn a_delayed_removal_receipt_retires_a_run_already_reopened() {
    let w = World::new("roles-delayed", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    limit(&side, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    homes.runs[0].engine.tick().unwrap();
    side.clock.turn(130.);
    homes.runs[0].engine.tick().unwrap();
    app.settings.0.clear();
    homes.sync(&mut app, &w.store).unwrap();
    homes.close(&mut app);
    app.settings.0.push(side.codex());
    let db = rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut homes = Homes::new();
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(homes.runs.len(), 1);
    db.execute_batch("ROLLBACK").unwrap();
    side.clock.turn(600.);
    homes.sync(&mut app, &w.store).unwrap();
    assert!(homes.runs[0].retiring);
    assert_eq!(side.sim.sends.load(Ordering::SeqCst), 1);
    homes.close(&mut app);
}

#[test]
fn readdition_while_retiring_does_not_accept_new_work_after_restart() {
    let w = World::new("roles-return", &|_, _, _| Arc::new(Guarded::null()));
    let side = Side::at(&w.store.state_dir.join("extra"), BASE);
    let mut app = app(&side);
    let mut homes = Homes::new();
    let thread = limit(&side, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    homes.runs[0].engine.tick().unwrap();
    side.clock.turn(130.);
    homes.runs[0].engine.tick().unwrap();
    app.settings.0.clear();
    homes.sync(&mut app, &w.store).unwrap();
    homes.close(&mut app);
    app.settings.0.push(side.codex());
    let mut homes = Homes::new();
    homes.sync(&mut app, &w.store).unwrap();
    assert!(homes.runs[0].retiring);
    w.store.set_enabled(false, side.clock.now()).unwrap();
    homes.runs[0].engine.tick().unwrap();
    side.clock.turn(1200.);
    homes.runs[0].engine.tick().unwrap();
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "cancelled");
    assert!(!homes.runs[0].retiring);
    homes.close(&mut app);
}

#[path = "local_retry.rs"]
mod local_retry;
