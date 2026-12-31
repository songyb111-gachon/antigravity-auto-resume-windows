//! One recorded wait and the newer, unreadable generations of the same home.
use crate::world::{BASE, World};
use car_codex::{documented::Tables, source::LocalSource, system::PolicyOs};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const HISTORY: &str = "thread_history_1.sqlite";
pub const QUEUE: &str = "queue_1.sqlite";
pub const H: &str = "thread_history_2.sqlite";
pub const Q: &str = "queue_2.sqlite";
pub const RESET: f64 = BASE + 3600.;

// SQLite turn times already use whole seconds. Match the fixture file's
// write time to the simulated turn instead of the speed of the test PC.
pub fn quiet_rollout(root: &std::path::Path, thread: &str, at: f64) {
    std::fs::File::options()
        .write(true)
        .open(
            root.join("sessions")
                .join(format!("rollout-{thread}.jsonl")),
        )
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs_f64(at))
        .unwrap();
}

pub fn seed(world: &World, thread: &str, reset: f64) -> PathBuf {
    let root = world.codex(|db| {
        db.fail_usage(thread, BASE, reset);
        db.root.clone()
    });
    Connection::open(root.join(HISTORY))
        .unwrap()
        .execute(
            "UPDATE thread_turns SET rollout_ordinal=900 WHERE thread_id=?",
            [thread],
        )
        .unwrap();
    quiet_rollout(&root, thread, BASE);
    root
}

pub fn source(world: &World, root: &Path, reads: Arc<dyn Tables>) -> LocalSource {
    let clock = world.clock.clone();
    LocalSource::new(Arc::new(PolicyOs), root.to_str().unwrap(), None)
        .unwrap()
        .with_documented(Some(reads))
        .with_read_clock(Arc::new(move || clock.now()), 1000)
}

pub fn break_file(root: &Path, file: &str) {
    let schema = match file {
        H => "CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal);
              CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json)",
        Q => "CREATE TABLE queued_items(id,thread_id)",
        _ => unreachable!(),
    };
    Connection::open(root.join(file))
        .unwrap()
        .execute_batch(schema)
        .unwrap();
}
