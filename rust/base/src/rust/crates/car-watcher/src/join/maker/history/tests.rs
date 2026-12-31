use super::*;
use car_store::session::connect;
use std::fs;

const ID: &str = "0a1b2c3d-0001-7000-8000-000000000001";

struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn growing_rollout_with_a_readable_but_idle_history_is_a_contradiction() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let home = Home(std::env::temp_dir().join(format!("car-still-history-{}", std::process::id())));
    let sessions = home.0.join("sessions");
    fs::create_dir(&home.0).unwrap();
    fs::create_dir(&sessions).unwrap();
    let path = sessions.join(format!("rollout-{ID}.jsonl"));
    let state = connect(&home.0.join("state_5.sqlite")).unwrap();
    state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            (ID, path.to_str().unwrap()),
        )
        .unwrap();
    let history = connect(&home.0.join("thread_history_1.sqlite")).unwrap();
    history.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset);
        INSERT INTO thread_history_projection_state VALUES('0a1b2c3d-0001-7000-8000-000000000001',1);").unwrap();
    let owner = |created: i64| {
        Some(vec![car_codex::system::object(vec![
            ("pid", 20.into()),
            ("created", Value::from(created)),
        ])])
    };
    let mut watch = Watch::default();
    let waits = [(Some(ID.to_owned()), Some("projection_stale".into()))];
    let reasons = BTreeSet::from(["projection_stale".into()]);
    let mut read = |size, created: i64, matched| {
        fs::write(&path, vec![b'x'; size]).unwrap();
        let look = Look {
            matched,
            server: Some(20),
            reasons: &reasons,
            lock_holders: &[],
            database_holders: Some(&[20]),
            locks_folder: Some(true),
            older_holders: &[],
        };
        let identity = car_codex::system::object(vec![(
            "server",
            car_codex::system::object(vec![("pid", 20.into()), ("created", Value::from(created))]),
        )]);
        watch.facts(
            &look,
            home.0.to_str().unwrap(),
            Some(&identity),
            &waits,
            |_| owner(created),
        )["stale_database"]
    };
    assert_eq!(read(1, 100i64, true), Some(false));
    assert_eq!(read(1, 100, true), Some(false));
    assert_eq!(read(2, 100, true), Some(true));
    assert_eq!(read(3, 101, true), Some(false));
    assert_eq!(read(4, 101, false), None);
    assert_eq!(read(5, 101, true), Some(false));
    history
        .execute_batch("UPDATE thread_history_projection_state SET next_rollout_byte_offset=6")
        .unwrap();
    assert_eq!(read(6, 101, true), Some(false));
    assert_eq!(read(7, 101, true), Some(true));
    assert_eq!(read(7, 101, true), Some(false));

    // A commit to an already open WAL can leave the main file's time unchanged.
    history
        .execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;
        UPDATE thread_history_projection_state SET next_rollout_byte_offset=8",
        )
        .unwrap();
    assert_eq!(read(8, 101, true), Some(false));
    assert_eq!(read(9, 101, true), Some(true));
    history
        .execute_batch("UPDATE thread_history_projection_state SET next_rollout_byte_offset=10")
        .unwrap();
    assert_eq!(read(10, 101, true), Some(false));
    assert_eq!(read(11, 101, true), Some(true));
    // A stopped reader can also leave no waiting record at all.
    let empty = Look {
        matched: true,
        server: Some(20),
        reasons: &BTreeSet::new(),
        lock_holders: &[],
        database_holders: Some(&[20]),
        locks_folder: Some(true),
        older_holders: &[],
    };
    let app = car_machine::json::from_str(r#"{"server":{"pid":20,"created":101}}"#).unwrap();
    let mut silent = Watch::default();
    let mut idle = |n| {
        fs::write(&path, vec![b'x'; n]).unwrap();
        silent.facts(&empty, home.0.to_str().unwrap(), Some(&app), &[], |_| {
            owner(if n == 14 { 100 } else { 101 })
        })["stale_database"]
    };
    assert_eq!(idle(12), Some(false));
    assert_eq!(idle(13), Some(true));
    assert_eq!(idle(14), Some(false));
    let system = Arc::new(Queries::default());
    let transport = Transport::new(Codex::new(
        system.clone(),
        home.0.to_str().unwrap(),
        r"C:\scratch\codex.exe",
        true,
        "1",
    ));
    let mut quiet = Watch::default();
    pairing::reset();
    quiet.silent(&transport, system.as_ref());
    quiet.silent(&transport, system.as_ref());
    fs::write(&path, [0; 15]).unwrap();
    history
        .execute_batch("UPDATE thread_history_projection_state SET next_rollout_byte_offset=15")
        .unwrap();
    quiet.silent(&transport, system.as_ref());
    assert_eq!(system.processes.load(Ordering::Relaxed), 0);
    assert_eq!(system.resources.load(Ordering::Relaxed), 0);
    fs::write(&path, [0; 16]).unwrap();
    assert_eq!(quiet.silent(&transport, system.as_ref()), Some(false));
    assert_eq!(system.processes.load(Ordering::Relaxed), 1);
    assert!(system.resources.load(Ordering::Relaxed) >= 2);
    fs::write(&path, [0; 17]).unwrap();
    assert_eq!(quiet.silent(&transport, system.as_ref()), Some(true));
    pairing::reset();
    system.restart.store(1, Ordering::Relaxed);
    fs::write(&path, [0; 18]).unwrap();
    assert_eq!(quiet.silent(&transport, system.as_ref()), Some(false));
    pairing::reset();
    let newer = connect(&home.0.join("thread_history_2.sqlite")).unwrap();
    newer
        .execute_batch("CREATE TABLE incompatible(id)")
        .unwrap();
    assert_eq!(read(12, 101, true), Some(false));
    assert_eq!(read(13, 101, true), Some(false));
}

use car_codex::errors::Result;
use std::sync::atomic::{AtomicUsize, Ordering};
#[derive(Default)]
struct Queries {
    processes: AtomicUsize,
    resources: AtomicUsize,
    restart: AtomicUsize,
}
impl Queries {
    fn born(&self) -> i64 {
        101 + self.restart.load(Ordering::Relaxed) as i64
    }
}
const MAIN: &str =
    r"C:\Program Files\WindowsApps\OpenAI.Codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
const EXE: &str = r"C:\scratch\codex.exe";
impl System for Queries {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("ProgramW6432")
            .then(|| r"C:\Program Files".to_owned())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        self.processes.fetch_add(1, Ordering::Relaxed);
        use car_codex::system::object;
        let family = car_machine::domain::ids::codex_app_family();
        Ok(vec![
            object(vec![
                ("pid", 10.into()),
                ("parent", 1.into()),
                ("created", 100.into()),
                ("path", MAIN.into()),
                ("family", family.as_str().into()),
            ]),
            object(vec![
                ("pid", 20.into()),
                ("parent", 10.into()),
                ("created", self.born().into()),
                ("path", EXE.into()),
                ("family", Value::Null),
            ]),
        ])
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        self.resources.fetch_add(1, Ordering::Relaxed);
        Ok(vec![car_codex::system::object(vec![
            ("pid", 20.into()),
            ("created", self.born().into()),
        ])])
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        let (path, created) = if pid == &10.into() {
            (MAIN, 100)
        } else {
            (EXE, self.born())
        };
        Ok(car_codex::system::object(vec![
            ("pid", pid.clone()),
            ("created", created.into()),
            ("path", path.to_lowercase().as_str().into()),
        ]))
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok(pairing::OPENAI_SIGNER.to_owned())
    }
    fn own_pid(&self) -> i64 {
        1
    }
    fn monotonic(&self) -> f64 {
        0.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        true
    }

    fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
        Ok(Vec::new())
    }
}
