//! Found by the reproducing review of v0.6.29's step R5: what its batches did that the single reads before them did not. Each
//! test holds the read before R5 (and v0.6.26's).
use car_codex::{LocalSource, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const A: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";

struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A home with one failed conversation, its databases in SQLite's rollback mode, and a reader of it.
fn world(tag: &str) -> (World, PathBuf, LocalSource) {
    let root = std::env::temp_dir().join(format!("car-r5rev-{}-{tag}", std::process::id()));
    let home = root.join("home");
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    let file = home.join("sessions").join(format!("rollout-{A}.jsonl"));
    let line = format!(
        "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{A}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
    );
    std::fs::write(&file, &line).unwrap();
    let state = Connection::open(home.join(STATE)).unwrap();
    state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            [A, file.to_str().unwrap()],
        )
        .unwrap();
    let history = Connection::open(home.join(HISTORY)).unwrap();
    history.execute_batch("CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
    history.execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"serverOverloaded\"}',1788627900,1788628000,5,NULL)",[A,A]).unwrap();
    history
        .execute(
            "INSERT INTO thread_history_projection_state VALUES(?,?)",
            (A, line.len() as i64),
        )
        .unwrap();
    let reader = LocalSource::new(Arc::new(PolicyOs), home.to_str().unwrap(), None).unwrap();
    (World(root), home, reader)
}

fn failures(reader: &LocalSource) -> car_codex::Result<usize> {
    reader
        .latest_failures(&Value::from(1788624400), &Default::default(), false, false)
        .map(|found| found.len())
}

fn held(path: &Path) -> Connection {
    let writer = Connection::open(path).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    writer
}

/// A database Codex holds locked costs one read's 3-second wait (`sqlite3.connect(timeout=3)`), then the refusal: the batch
/// does not wait for a lock, and the single read it leaves the answer to does. Measured against that read made in the same
/// moment, so a loaded PC slows both.
#[test]
fn a_locked_database_is_waited_for_once() {
    let (_world, home, reader) = world("locked");
    let ids = [A.to_owned()];
    for name in [STATE, HISTORY] {
        let writer = held(&home.join(name));
        let begin = Instant::now();
        let scalar = reader.projection(A).unwrap();
        let one = begin.elapsed();
        let begin = Instant::now();
        assert_eq!(reader.projections(&ids).next(), Some(Ok(scalar)));
        let batch = begin.elapsed();
        eprintln!("{name} locked: scalar {one:?}, batch {batch:?}");
        assert!(
            batch < one.mul_f64(1.6),
            "{name}: the batch waited {batch:?}, the scalar read {one:?}"
        );
        drop(writer);
    }
}

/// The same for the listing the watcher reads each tick: its owner lookup refuses after one wait.
#[test]
fn a_locked_state_database_is_waited_for_once_by_the_listing() {
    let (_world, home, reader) = world("listing");
    assert_eq!(failures(&reader), Ok(1));
    let writer = held(&home.join(STATE));
    let begin = Instant::now();
    assert!(reader.owner(Some(A), None).is_err());
    let one = begin.elapsed();
    let begin = Instant::now();
    assert!(failures(&reader).is_err());
    let listing = begin.elapsed();
    drop(writer);
    eprintln!("state locked: owner {one:?}, listing {listing:?}");
    assert!(
        listing < one.mul_f64(1.6),
        "the listing waited {listing:?}, one owner lookup {one:?}"
    );
}

/// Reading never refuses Codex a write: SQLite lets a writer reserve (`BEGIN IMMEDIATE`) while others read. A lock over the
/// file, even a shared one, covers SQLite's reserved byte too, and a writer that does not wait meets "database is locked".
#[test]
fn a_read_never_refuses_a_writer() {
    let (_world, home, reader) = world("writer");
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::clone(&stop);
    let reading = std::thread::spawn(move || {
        let ids = [A.to_owned()];
        let mut rounds = 0;
        while !done.load(Ordering::SeqCst) {
            assert_eq!(failures(&reader), Ok(1));
            assert_eq!(reader.projections(&ids).count(), 1);
            rounds += 1;
        }
        rounds
    });
    let writer = Connection::open(home.join(STATE)).unwrap();
    writer.busy_timeout(Duration::ZERO).unwrap();
    // The connection is warm: from here it only asks for the reserved lock.
    let (mut tries, mut refused) = (0, 0);
    let until = Instant::now() + Duration::from_secs(10);
    while Instant::now() < until {
        // The shared lock first (SQLite's readers contend for it a moment, before and after R5), then the reserved one.
        writer.execute_batch("BEGIN").unwrap();
        if writer
            .query_row("SELECT count(*) FROM threads", [], |row| {
                row.get::<_, i64>(0)
            })
            .is_ok()
        {
            tries += 1;
            if writer
                .execute_batch("UPDATE threads SET archived=archived")
                .is_err()
            {
                refused += 1;
            }
        }
        let _ = writer.execute_batch("ROLLBACK");
        std::thread::sleep(Duration::from_millis(1));
    }
    stop.store(true, Ordering::SeqCst);
    let rounds = reading.join().unwrap();
    eprintln!("{refused} of {tries} writes refused beside {rounds} rounds of reads");
    assert_eq!(refused, 0, "of {tries} writes beside {rounds} rounds");
}

/// `resolve` names the newest generation whose schema it supports and nothing else (schema.py): where the home's files
/// are is `_db`'s check. A home moved to another drive and joined back is the case: v0.6.26 answers the name.
#[test]
fn resolve_still_names_a_database_of_a_home_joined_elsewhere() {
    let (world, home, reader) = world("joined");
    let moved = world.0.join("moved");
    std::fs::rename(&home, &moved).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&home)
        .arg(&moved)
        .output()
        .unwrap();
    assert!(made.status.success());
    let named = reader.resolve("state");
    let read = reader.owner(Some(A), None);
    std::fs::remove_dir(&home).unwrap();
    assert!(read.is_err(), "a read outside the home is refused");
    assert_eq!(named, Ok(STATE.to_owned()));
}
