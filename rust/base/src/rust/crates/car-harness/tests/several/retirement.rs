//! A new watcher after the removal must follow only the outstanding submission.
use super::*;

struct Reopen<'a> {
    side: &'a Side,
    broken: bool,
    attempts: usize,
}

impl HomesApp for Reopen<'_> {
    fn values(&self) -> Value {
        Value::Null
    }
    fn info(&self, _: &str) {}
    fn record_failure(&self, _: &str, _: &Fault) {
        assert!(self.broken)
    }
    fn now(&mut self) -> f64 {
        self.side.clock.now()
    }
    fn monotonic(&mut self) -> f64 {
        self.now() - BASE
    }
    fn path_os(&self) -> Arc<dyn car_policy::settings::os::Os + Send + Sync> {
        App.path_os()
    }
    fn default_codex_exe(&mut self) -> Option<String> {
        Some("stand-in".into())
    }
    fn default_app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
    fn default_lock_identity(&self) -> Option<String> {
        Some("default".into())
    }
    fn codex_home(&self) -> String {
        self.side.base.to_string_lossy().into_owned()
    }
    fn extra_home_lock(&mut self, path: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        assert_eq!(std::path::Path::new(path), self.side.codex());
        self.attempts += 1;
        Ok(Box::new(Held))
    }
    fn home_backend(&mut self, _: &str, _: &str) -> Res<Box<dyn HomeBackend>> {
        if self.broken {
            return Err(Fault::named("OSError", "unavailable"));
        }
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
        Ok(run(self.side, store, key).engine)
    }
}

#[test]
fn a_two_column_hint_survives_an_older_reader_and_a_busy_restart() {
    let (w, extra, homes, thread, queue) = queued("retirement-upgrade");
    let key = folder_key(&extra.codex());
    receipt_lost(&w);
    stop(&w, &extra, &thread, "pause");
    drop(homes);
    let db = rusqlite::Connection::open(w.store.state_dir.join("usage-answers.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE watched_folders(key TEXT PRIMARY KEY, path TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS answers(id TEXT PRIMARY KEY, token TEXT NOT NULL);
        INSERT INTO answers VALUES ('old','kept');",
    )
    .unwrap();
    db.execute(
        "INSERT INTO watched_folders VALUES (?,?)",
        [&key, extra.codex().to_str().unwrap()],
    )
    .unwrap();
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let mut app = Reopen {
        side: &extra,
        broken: false,
        attempts: 0,
    };
    let mut again = Homes::new();
    let started = std::time::Instant::now();
    again.sync(&mut app, &w.store).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(8));
    assert!(again.runs.is_empty());
    db.execute_batch("ROLLBACK").unwrap();
    extra.clock.turn(600.);
    again.sync(&mut app, &w.store).unwrap();
    assert!(again.runs[0].retiring);
    assert_eq!(
        db.query_row(
            "SELECT path FROM watched_folders WHERE key=?",
            [&key],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        extra.codex().to_str().unwrap()
    );
    assert_eq!(
        db.query_row("SELECT token FROM answers WHERE id='old'", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        "kept"
    );
    again.close(&mut app);
    let mut again = Homes::new();
    again.sync(&mut app, &w.store).unwrap();
    assert!(again.runs[0].retiring);
    again.runs[0].engine.watch().unwrap();
    assert_eq!(count(&queue), 0);
    assert_eq!(extra.sim.sends.load(Ordering::SeqCst), 1);
    again.close(&mut app);
}

#[test]
fn an_unavailable_retiring_backend_does_not_block_the_other_homes() {
    let (w, extra, homes, thread, db) = queued("reopen-retiring");
    let key = folder_key(&extra.codex());
    w.store
        .remember_folder(&key, extra.codex().to_str().unwrap())
        .unwrap();
    receipt_lost(&w);
    stop(&w, &extra, &thread, "pause");
    w.store.set_enabled(true, extra.clock.now() + 1.).unwrap();
    drop(homes);
    let mut app = Reopen {
        side: &extra,
        broken: true,
        attempts: 0,
    };
    let mut again = Homes::new();
    again
        .sync(&mut app, &w.store)
        .expect("retiring backend is optional");
    app.broken = false;
    extra.clock.turn(1.);
    again.sync(&mut app, &w.store).unwrap();
    assert_eq!(app.attempts, 1);
    assert!(again.runs.is_empty());
    extra.clock.turn(600.);
    again.sync(&mut app, &w.store).unwrap();
    assert_eq!(again.runs.len(), 1);
    assert!(again.runs[0].retiring);
    again.runs[0].engine.watch().unwrap();
    assert_eq!(count(&db), 0);
}
