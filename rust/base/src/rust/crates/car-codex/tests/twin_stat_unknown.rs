//! Exercise activity against valid history and state databases with the rollout stat handed in.
use car_codex::{LocalSource, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::{cell::Cell, fs, io, path::PathBuf, sync::Arc};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-00000000000a";

struct Home(PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn a_rollout_that_cannot_be_stated_is_unknown_and_one_not_there_is_skipped() {
    let home = Home(std::env::temp_dir().join(format!("car-stat-unknown-{}", std::process::id())));
    fs::create_dir_all(home.0.join("sessions")).unwrap();
    let rollout = home
        .0
        .join("sessions")
        .join(format!("rollout-{THREAD}.jsonl"));
    let state = Connection::open(home.0.join("state_5.sqlite")).unwrap();
    state
        .execute_batch(
            "CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)",
        )
        .unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            [THREAD, rollout.to_str().unwrap()],
        )
        .unwrap();
    let history = Connection::open(home.0.join("thread_history_1.sqlite")).unwrap();
    history.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)").unwrap();
    drop((state, history));
    let reader = LocalSource::new(Arc::new(PolicyOs), home.0.to_str().unwrap(), None).unwrap();
    let threads = [THREAD.to_owned()];
    let now = Value::from(1_790_000_000);
    let recent = Value::from(60);
    let booted = Value::Null;
    // An unprojected, present rollout is known to be behind.
    fs::write(&rollout, b"{}\n").unwrap();
    assert_eq!(
        reader
            .activity(&threads, &now, &recent, &booted)
            .unwrap()
            .get("history"),
        Some(&Value::Bool(false))
    );
    fs::remove_file(&rollout).unwrap();
    // A missing file and an inaccessible file have different meanings even when exists() would say false.
    for (kind, expected) in [
        (io::ErrorKind::PermissionDenied, Value::Null),
        (io::ErrorKind::NotFound, Value::Bool(true)),
    ] {
        let calls = Cell::new(0);
        let answer = reader
            .activity_with_stat(&threads, &now, &recent, &booted, &|path| {
                // The reader resolves its home: where TEMP has a short name (RUNNER~1) only the end is spelled alike.
                let end = rollout.strip_prefix(std::env::temp_dir()).unwrap();
                assert!(std::path::Path::new(path).ends_with(end), "{path}");
                calls.set(calls.get() + 1);
                Err(io::Error::from(kind))
            })
            .unwrap();
        assert_eq!(calls.get(), 1, "the rollout must be stated");
        assert_eq!(answer.get("history"), Some(&expected), "{kind:?}");
        assert_eq!(answer.get("running"), Some(&car_machine::json::NULL));
        assert_eq!(answer.get("queued"), Some(&car_machine::json::NULL));
    }
}
