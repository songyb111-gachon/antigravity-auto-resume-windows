//! What Codex's own files are read as when one of them was away, unfinished or replaced at an earlier look (v0.6.29, the
//! correctness review of step R5: findings 1, 2, 4, 5 and 8). Real files and SQLite databases in a scratch home.
use car_codex::{LocalSource, rollout, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const B: &str = "0a1b2c3d-0001-7000-8000-00000000000b";
const C: &str = "0a1b2c3d-0001-7000-8000-00000000000c";
const D: &str = "0a1b2c3d-0001-7000-8000-00000000000d";
const T: &str = "0a1b2c3d-0001-7000-8000-0000000000c1";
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
            World(std::env::temp_dir().join(format!("car-fixr5-{}-{tag}", std::process::id())));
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
        let chains = car_codex::chains::ChainMemory::new(None, true);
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

/// Finding 1: A was split to B and then to C, and B's file was away when C was first read (archived, on a drive that was
/// not there). Once it is back, C is still the conversation's current id: its turns are the latest, its offset the one
/// compared with its file.
#[test]
fn a_split_found_late_never_becomes_the_current_one() {
    let (world, reader) = World::new("late");
    let line = meta(A, "user");
    let (b, c) = (world.split(1, B), world.split(3, C));
    std::fs::write(&c, &line).unwrap();
    world.current(&c, "user");
    world.turn(B, B);
    world.turn(C, C);
    world.offset(B, 1);
    world.offset(C, line.len());
    assert_eq!(reader.turn_chain(A).unwrap(), [A, C]);
    std::fs::write(&b, &line).unwrap();
    rollout::forget(); // The listing is a minute old: it is read again.
    assert_eq!(reader.turn_chain(A).unwrap(), [A, B, C]);
    let latest = reader.latest(A).unwrap().expect("a latest turn");
    assert_eq!(latest.get("turn_id"), Some(&Value::from(C)));
    let fresh = reader.projection(A).unwrap();
    assert_eq!(fresh.get("fresh"), Some(&Value::Bool(true)));
    assert_eq!(
        reader.projections(&[A.to_owned()]).next(),
        Some(Ok(fresh)),
        "the batch reads what the single read does"
    );
    // A split made after that goes last, and what is remembered stays where it is once a file goes away.
    let d = world.split(4, D);
    std::fs::write(&d, &line).unwrap();
    std::fs::remove_file(&b).unwrap();
    world.current(&d, "user");
    rollout::forget();
    assert_eq!(reader.turn_chain(A).unwrap(), [A, B, C, D]);
}

/// Finding 1, for a chain an earlier version wrote down in the wrong order: the current id goes last at the next look.
#[test]
fn a_chain_remembered_out_of_order_is_put_right() {
    let (world, _) = World::new("order");
    let line = meta(A, "user");
    let c = world.split(3, C);
    std::fs::write(world.split(1, B), &line).unwrap();
    std::fs::write(&c, &line).unwrap();
    world.current(&c, "user");
    let file = world.0.join("split-chains.json");
    let mut held = car_codex::chains::ChainMemory::new(Some(&file), true);
    let home = world.0.to_str().unwrap();
    held.extend(&PolicyOs, home, A, &[C.to_owned(), B.to_owned()])
        .unwrap();
    let reader = LocalSource::new(
        Arc::new(PolicyOs),
        home,
        Some(Arc::new(std::sync::Mutex::new(held))),
    )
    .unwrap();
    assert_eq!(reader.turn_chain(A).unwrap(), [A, B, C]);
    let mut again = car_codex::chains::ChainMemory::new(Some(&file), false);
    assert_eq!(again.get(&PolicyOs, home, A).unwrap(), [B, C]);
}

fn event(kind: &str) -> String {
    format!("{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"{kind}\",\"turn_id\":\"{T}\"}}}}\n")
}

/// Finding 2: a line after the failed turn's end that is not finished - Codex is writing it, or a power cut left it - may
/// be a rollback, so nothing in the file proves that a person went on.
#[test]
fn an_unfinished_line_after_the_failure_proves_nothing() {
    let (world, _) = World::new("unfinished");
    let file = world.0.join("sessions").join("one.jsonl");
    let read = |text: String| {
        std::fs::write(&file, text).unwrap();
        rollout::superseded_in(file.to_str().unwrap(), T, None)
    };
    let whole = event("task_complete") + &event("user_message");
    for cut in ["{", "{\"type\":\"event_", "{\"type\":\"event_msg\",\"payl"] {
        assert_eq!(read(format!("{whole}{cut}")), rollout::ROLLED_BACK, "{cut}");
        // The same line with the next one written straight after it, or ended by the next start of Codex.
        assert_eq!(
            read(format!("{whole}{cut}{{\"type\":\"response_item\"}}\n")),
            rollout::ROLLED_BACK,
            "{cut} and more"
        );
        // Before the failed turn's end it says nothing of what came after.
        assert_eq!(read(format!("{cut}\n{whole}")), rollout::LATER_MESSAGE);
    }
    // A line that is whole but for its line end is read, and so are other events and an empty line.
    let last = event("user_message");
    assert_eq!(
        read(event("task_complete") + last.trim_end()),
        rollout::LATER_MESSAGE
    );
    assert_eq!(
        read(whole + "\n{\"type\":\"response_item\",\"payload\":{}}\n"),
        rollout::LATER_MESSAGE
    );
}

#[test]
fn an_unrecorded_trigger_needs_the_switch_even_beside_every_desktop() {
    let (world, reader) = World::new("unrecorded87");
    let file = world.0.join("sessions").join(format!("rollout-{A}.jsonl"));
    std::fs::write(&file, meta(A, "agent_created_thread")).unwrap();
    world.current(&file, "agent_created_thread");
    for advanced in [false, true] {
        let mut wide = std::collections::BTreeSet::new();
        if advanced {
            wide.insert("every_desktop".to_owned());
        }
        let taken = |w: &std::collections::BTreeSet<String>| {
            reader
                .eligibility(A, true, None, Some(T), Some(w))
                .unwrap()
                .0
                .is_some()
        };
        assert!(!taken(&wide));
        wide.insert("agent_created_threads".to_owned());
        assert!(taken(&wide));
    }
}

/// Finding 4: a turn's trigger is remembered for the file it was read from, not for whatever stands at that path later.
#[test]
fn a_replaced_rollout_is_asked_again_how_the_turn_started() {
    let (world, reader) = World::new("trigger");
    let file = world.0.join("sessions").join(format!("rollout-{A}.jsonl"));
    let text = |trigger: &str| {
        meta(A, "agent_created_thread")
            + &format!(
                "{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"task_started\",\"turn_id\":\"{T}\",\"turn_attribution\":{{\"turn_trigger\":\"{trigger}\"}}}}}}\n"
            )
    };
    std::fs::write(&file, text("composer")).unwrap();
    world.current(&file, "agent_created_thread");
    let taken = || {
        let (path, _) = reader.eligibility(A, true, None, Some(T), None).unwrap();
        path.is_some()
    };
    assert!(taken());
    let other = world.0.join("other");
    std::fs::write(&other, text("schedule")).unwrap();
    std::fs::rename(&other, &file).unwrap();
    assert!(!taken(), "the turn of the new file was no person's");
}

/// Finding 5: an earlier file whose first line was not finished at the first look is asked again once it is.
#[test]
fn a_first_line_finished_later_names_its_conversation() {
    let (world, _) = World::new("first");
    let file = world.split(1, B);
    let line = meta(A, "user");
    std::fs::write(&file, &line[..40]).unwrap();
    let path = file.to_str().unwrap();
    assert_eq!(rollout::meta_id(path), None);
    assert_eq!(rollout::meta_id(path), None);
    std::fs::write(&file, &line).unwrap();
    assert_eq!(rollout::meta_id(path).as_deref(), Some(A));
}

/// Finding 8: while the batch waits for a lock on the history, it holds no handle on the state database (Windows refuses to
/// replace a file SQLite has open); the single read never did.
#[test]
fn a_batch_that_waits_for_the_history_leaves_the_state_database_alone() {
    let (world, reader) = World::new("handles");
    let line = meta(A, "user");
    let file = world.0.join("sessions").join(format!("rollout-{A}.jsonl"));
    std::fs::write(&file, &line).unwrap();
    world.current(&file, "user");
    world.offset(A, line.len());
    let state = world.0.join(STATE);
    let writer = world.db(HISTORY);
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let reading = std::thread::spawn(move || {
        let ids = [A.to_owned()];
        let begin = Instant::now();
        (reader.projections(&ids).next(), begin.elapsed())
    });
    // Asked until the read is over what a replacement asks (DELETE access, which SQLite's own handles do not share): refused
    // only in the moments the state database itself is read.
    let mut replaceable = Vec::new();
    while !reading.is_finished() {
        let asked = std::fs::OpenOptions::new()
            .access_mode(0x0001_0000)
            .open(&state);
        replaceable.push(asked.is_ok());
        drop(asked);
        std::thread::sleep(Duration::from_millis(50));
    }
    let (_, took) = reading.join().unwrap();
    drop(writer);
    let free = replaceable.iter().filter(|each| **each).count();
    eprintln!("free {free} of {} times in {took:?}", replaceable.len());
    assert!(
        took > Duration::from_secs(2),
        "the read waited for the lock"
    );
    assert!(
        free * 2 > replaceable.len(),
        "the state database could be replaced {free} of {} times",
        replaceable.len()
    );
}
