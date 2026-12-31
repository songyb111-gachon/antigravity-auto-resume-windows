//! Run the actual scalar and batch projections after the timed switch.
use super::sqlite::*;
use super::*;
use car_codex::{LocalSource, paths::Kind, system::PolicyOs};
use rusqlite::Connection;
use std::time::{Duration, SystemTime};

struct Answer {
    home: std::path::PathBuf,
    calls: AtomicU64,
}

impl Tables for Answer {
    fn tables(&self, spec: &'static Kind, scope: &Scope) -> Result<Connection> {
        assert_eq!(spec.name, "history");
        assert_eq!(scope.threads, [ID]);
        if self.calls.fetch_add(1, Ordering::SeqCst) == 3 {
            std::fs::OpenOptions::new()
                .append(true)
                .open(
                    self.home
                        .join("sessions")
                        .join(format!("rollout-{ID}.jsonl")),
                )
                .unwrap()
                .write_all(b"\n")
                .unwrap();
        }
        let db = Connection::open_in_memory()?;
        db.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal)")?;
        db.execute(
            "INSERT INTO thread_turns VALUES(?,?,'completed',NULL,?,?,1.0,NULL)",
            rusqlite::params![ID, turn(1), BASE, BASE + 1],
        )?;
        db.execute_batch("PRAGMA query_only=ON")?;
        Ok(db)
    }
}

pub(super) fn run() {
    let world = super::super::World::new("nu12-watch");
    let home = world.0.join("home");
    create(&home, 1, "completed", None, 1);
    let path = home.join("sessions").join(format!("rollout-{ID}.jsonl"));
    let set = |time| {
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap()
    };
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(BASE as u64);
    set(old);
    let now = Arc::new(AtomicU64::default());
    let time = now.clone();
    let answer = Arc::new(Answer {
        home: home.clone(),
        calls: AtomicU64::default(),
    });
    let source = LocalSource::new(Arc::new(PolicyOs), home.to_str().unwrap(), None)
        .unwrap()
        .with_read_clock(Arc::new(move || time.load(Ordering::SeqCst) as f64), 60000)
        .with_documented(Some(answer.clone()));
    assert_eq!(source.projection(ID).unwrap()["table"], Value::Bool(false));
    assert_eq!(answer.calls.load(Ordering::SeqCst), 0);
    Connection::open(file(&home, kind("history").unwrap(), 1))
        .unwrap()
        .execute_batch("ALTER TABLE thread_turns RENAME COLUMN started_at TO moved")
        .unwrap();
    for t in [0, 30, 60] {
        now.store(t, Ordering::SeqCst);
        assert!(source.begin_documented_look(false));
        let got = source.marker_rows(ID, MARK);
        assert_eq!(got.is_ok(), t == 60);
    }
    assert!(source.history_fallback());
    // The first look only begins to watch the file: it has to stand still from one timed look to the next.
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Bool(false));
    let walks = |n| assert_eq!(answer.calls.load(Ordering::SeqCst), n);
    walks(1);
    // One witness per walk. Move to a new timed look for each independent
    // walk so the fourth still changes the file inside the helper call.
    let next = |t| {
        now.store(t, Ordering::SeqCst);
        assert!(source.begin_documented_look(false));
    };
    let ids = [ID.to_owned()];
    let batched = || source.projections(&ids).next().unwrap().unwrap();
    next(121);
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Bool(true));
    assert_eq!(batched()["fresh"], Value::Bool(true));
    walks(2);
    next(181);
    assert_eq!(batched()["fresh"], Value::Bool(true));
    next(241);
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Null);
    walks(4);
    next(301);
    assert_eq!(batched()["fresh"], Value::Bool(false));
    set(old);
    next(361);
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Bool(false));
    // The wait has to be past, not only reached.
    next(422);
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Bool(true));
}
