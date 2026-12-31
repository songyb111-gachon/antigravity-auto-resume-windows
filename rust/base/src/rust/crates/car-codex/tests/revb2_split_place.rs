//! Split discovery must preserve a waiting turn and its chronological neighbours.
use car_codex::{LocalSource, rollout, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const B: &str = "0a1b2c3d-0001-7000-8000-00000000000b";
const C: &str = "0a1b2c3d-0001-7000-8000-00000000000c";
const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";

struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn meta(id: &str, thread_source: &str) -> String {
    format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"{thread_source}\"}}}}\n"
    )
}

impl World {
    fn new(tag: &str) -> (World, LocalSource) {
        let home =
            World(std::env::temp_dir().join(format!("car-revb2-{}-{tag}", std::process::id())));
        let _ = std::fs::remove_dir_all(&home.0);
        std::fs::create_dir_all(home.0.join("sessions")).unwrap();
        home.db(STATE).execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
        home.db(HISTORY).execute_batch("CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT);
            CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
            CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
        let reader = home.reader();
        (home, reader)
    }
    /// A reader as a fresh process has it: nothing remembered of a chain.
    fn reader(&self) -> LocalSource {
        let chains =
            car_codex::chains::ChainMemory::new(Some(&self.0.join("split-chains.json")), true);
        LocalSource::new(
            Arc::new(PolicyOs),
            self.0.to_str().unwrap(),
            Some(Arc::new(std::sync::Mutex::new(chains))),
        )
        .unwrap()
    }
    fn db(&self, name: &str) -> Connection {
        Connection::open(self.0.join(name)).unwrap()
    }
    /// The conversation A's file while its turns go on under `other` (Codex starts the name with its time).
    fn split(&self, day: u32, other: &str) -> PathBuf {
        self.0
            .join("sessions")
            .join(format!("rollout-2026-12-{day:02}-{A}_{other}.jsonl"))
    }
    /// What the `threads` row of A names as its file.
    fn current(&self, file: &Path, thread_source: &str) {
        self.db(STATE)
            .execute(
                "INSERT OR REPLACE INTO threads VALUES(?,?,'vscode',?,0,'paginated')",
                [A, file.to_str().unwrap(), thread_source],
            )
            .unwrap();
    }
    fn turn(&self, thread: &str, turn: &str) {
        self.db(HISTORY)
            .execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"serverOverloaded\"}',1788627900,1788628000,5,NULL)",[thread,turn])
            .unwrap();
    }
    fn offset(&self, thread: &str, bytes: usize) {
        self.db(HISTORY)
            .execute(
                "INSERT OR REPLACE INTO thread_history_projection_state VALUES(?,?)",
                (thread, bytes as i64),
            )
            .unwrap();
    }
}

/// C's failed turn waits to be recovered, recorded with its ordinal while B's file was away. B's file comes back: C's turn
/// is still the latest, nothing was said after it, and it has to stay the one that was recorded - a record is known by
/// its ordinal (`ids::interruption_id`), and what comes after it is asked for by it.
#[test]
fn a_waiting_recovery_outlives_an_earlier_part_that_comes_back() {
    let (world, reader) = World::new("ordinal");
    let line = meta(A, "user");
    let (b, c) = (world.split(1, B), world.split(3, C));
    std::fs::write(&c, &line).unwrap();
    world.current(&c, "user");
    world.turn(B, B);
    world.turn(C, C);
    world.offset(C, line.len());
    let recorded = reader.latest(A).unwrap().expect("C's failed turn");
    assert_eq!(recorded.get("turn_id"), Some(&Value::from(C)));
    let ordinal = recorded.get("ordinal").unwrap();
    let before = reader.progress(A, ordinal).unwrap();
    assert_eq!(before.get("later_turn"), Some(&Value::Bool(false)));
    std::fs::write(&b, &line).unwrap();
    rollout::forget();
    let now = reader.latest(A).unwrap().expect("a latest turn");
    assert_eq!(now.get("turn_id"), Some(&Value::from(C)), "the same turn");
    let after = reader.progress(A, ordinal).unwrap();
    assert_eq!(
        (after.get("later_turn"), now.get("ordinal")),
        (Some(&Value::Bool(false)), Some(ordinal)),
        "the waiting recovery is taken for one the person went on after, and the same turn for a new failure"
    );
}

const D: &str = "0a1b2c3d-0001-7000-8000-00000000000d";
const E: &str = "0a1b2c3d-0001-7000-8000-00000000000e";

#[test]
fn a_former_current_file_can_leave_before_its_predecessor_returns() {
    let (world, reader) = World::new("former");
    let line = meta(A, "user");
    let c = world.split(2, C);
    std::fs::write(&c, &line).unwrap();
    world.current(&c, "user");
    world.turn(C, C);
    let ordinal = reader.latest(A).unwrap().unwrap()["ordinal"].clone();
    std::fs::remove_file(c).unwrap();
    let d = world.split(3, D);
    std::fs::write(&d, &line).unwrap();
    world.current(&d, "user");
    std::fs::write(world.split(1, B), &line).unwrap();
    world.turn(B, B);
    rollout::forget();
    let fresh = world.reader();
    assert_eq!(fresh.turn_chain(A).unwrap(), [A, B, C, D]);
    assert_eq!(fresh.latest(A).unwrap().unwrap()["ordinal"], ordinal);
    assert!(fresh.later_turns(A, &ordinal, E).unwrap().is_empty());
}

#[test]
fn missing_predecessors_return_in_either_order_across_restarts() {
    for (first, second) in [(B, C), (C, B)] {
        let (world, reader) = World::new(first);
        let line = meta(A, "user");
        let d = world.split(3, D);
        std::fs::write(&d, &line).unwrap();
        world.current(&d, "user");
        for id in [B, C, D] {
            world.turn(id, id);
        }
        let ordinal = Value::from(rollout::SPAN as i64 + 5);
        assert_eq!(
            reader.latest(A).unwrap().unwrap().get("ordinal"),
            Some(&ordinal)
        );
        // Simulate the file before the update: the old list was the slot order.
        let file = world.0.join("split-chains.json");
        let mut old: car_machine::json::Value =
            car_machine::compat::loads(&std::fs::read_to_string(&file).unwrap()).unwrap();
        if let Value::Object(map) = &mut old {
            map.shift_remove("places");
        }
        std::fs::write(
            &file,
            car_machine::json::to_string(&old, &car_machine::json::Options::new()).unwrap(),
        )
        .unwrap();
        for id in [first, second] {
            let path = world.split(if id == B { 1 } else { 2 }, id);
            std::fs::write(&path, &line).unwrap();
            rollout::forget();
            let fresh = world.reader();
            assert_eq!(
                fresh.latest(A).unwrap().unwrap().get("ordinal"),
                Some(&ordinal)
            );
            assert_eq!(
                fresh.progress(A, &ordinal).unwrap().get("later_turn"),
                Some(&Value::Bool(false))
            );
            assert!(fresh.later_turns(A, &ordinal, E).unwrap().is_empty());
            std::fs::remove_file(path).unwrap();
        }
        rollout::forget();
        assert_eq!(world.reader().turn_chain(A).unwrap(), [A, B, C, D]);
        let e = world.split(4, E);
        std::fs::write(&e, &line).unwrap();
        world.current(&e, "user");
        world.turn(E, E);
        rollout::forget();
        let fresh = world.reader();
        assert_eq!(
            fresh.progress(A, &ordinal).unwrap().get("later_turn"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            fresh
                .later_turns(A, &ordinal, "0a1b2c3d-0001-7000-8000-00000000000f")
                .unwrap()
                .len(),
            1
        );
    }
}

#[test]
fn later_parts_follow_time_but_keep_their_slots() {
    let (world, reader) = World::new("later");
    let line = meta(A, "user");
    let d = world.split(3, D);
    std::fs::write(&d, &line).unwrap();
    world.current(&d, "user");
    world.turn(D, D);
    let original = reader.latest(A).unwrap().unwrap()["ordinal"].clone();
    for (day, id) in [(2, C), (1, B)] {
        std::fs::write(world.split(day, id), &line).unwrap();
        world.turn(id, id);
        rollout::forget();
        world.reader().turn_chain(A).unwrap();
    }
    let fresh = world.reader();
    let rows = fresh.later_turns(A, &Value::from(0), E).unwrap();
    assert_eq!(rows.len(), 3);
    for (row, (id, slot)) in rows.iter().zip([(B, 3), (C, 2), (D, 1)]) {
        assert_eq!(row["turn_id"], Value::from(id));
        assert_eq!(row["ordinal"], Value::from(slot * rollout::SPAN as i64 + 5));
    }
    assert_eq!(rows[2]["ordinal"], original);
    let after_b = fresh.later_turns(A, &rows[0]["ordinal"], E).unwrap();
    assert_eq!(after_b, rows[1..]);
}
