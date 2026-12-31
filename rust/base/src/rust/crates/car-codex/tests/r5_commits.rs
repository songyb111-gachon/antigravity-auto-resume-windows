//! Seat r5rev2: a writer beside the batches in every journal mode SQLite has. A batch may give only what single reads made
//! one after the other could: for each conversation the rows of one commit, none older than the last commit finished before
//! that observation began, none newer than the last one begun before it ended, and never going back.
use car_codex::{LocalSource, system::PolicyOs};
use car_machine::json::Value;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const STATE: &str = "state_5.sqlite";
const HISTORY: &str = "thread_history_1.sqlite";
const MODES: [&str; 6] = ["DELETE", "TRUNCATE", "PERSIST", "MEMORY", "OFF", "WAL"];
const MANY: usize = 24;

// Keep the lock measurements out of the other fixtures' sustained disk traffic.
// Readers and writers within each fixture still run concurrently.
static DISK: std::sync::RwLock<()> = std::sync::RwLock::new(());

/// How long each mode is tried; `CAR_R5_SECONDS` for longer by hand.
fn seconds() -> Duration {
    let asked = std::env::var("CAR_R5_SECONDS").ok();
    Duration::from_secs(asked.and_then(|text| text.parse().ok()).unwrap_or(2))
}

struct World(PathBuf);
impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(n: usize) -> String {
    format!("0a1b2c3d-0001-7000-8000-{:012x}", n + 1)
}

/// What commit `at` holds for conversation `n`: each pair (0,1), (2,3), ... always holds one of each.
fn bit(n: usize, at: usize) -> bool {
    let mut mixed = (at as u64 ^ ((n / 2) as u64) << 32).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    mixed ^= mixed >> 29;
    mixed = mixed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (mixed >> 40 & 1 == 1) ^ (n % 2 == 1)
}

fn world(tag: &str) -> (World, LocalSource, Vec<String>, i64) {
    let home = std::env::temp_dir().join(format!("car-r5rev2-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    let state = Connection::open(home.join(STATE)).unwrap();
    let history = Connection::open(home.join(HISTORY)).unwrap();
    state.execute_batch("PRAGMA synchronous=OFF; BEGIN; CREATE TABLE filler(n INTEGER PRIMARY KEY,x); CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT)").unwrap();
    history.execute_batch("PRAGMA synchronous=OFF; BEGIN; CREATE TABLE filler(n INTEGER PRIMARY KEY,x); CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
        CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset)").unwrap();
    let (mut ids, mut size) = (Vec::new(), 0);
    for n in 0..MANY {
        let one = id(n);
        let file = home.join("sessions").join(format!("rollout-{one}.jsonl"));
        let line = format!(
            "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{one}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
        );
        std::fs::write(&file, &line).unwrap();
        size = line.len() as i64;
        state
            .execute(
                "INSERT INTO threads VALUES(?,?,'vscode','user',?,'paginated')",
                (&one, file.to_str().unwrap(), i64::from(!bit(n, 0))),
            )
            .unwrap();
        history.execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"serverOverloaded\"}',1788627900,1788628000,5,NULL)",[&one,&one]).unwrap();
        history
            .execute(
                "INSERT INTO thread_history_projection_state VALUES(?,?)",
                (&one, if bit(n, 0) { size } else { 0 }),
            )
            .unwrap();
        ids.push(one);
    }
    // Pages enough that a commit is many writes, and that a small cache spills some of them before it.
    for db in [&state, &history] {
        for n in 0..60 {
            db.execute("INSERT INTO filler VALUES(?,randomblob(3000))", [n])
                .unwrap();
        }
        db.execute_batch("COMMIT").unwrap();
    }
    let reader = LocalSource::new(Arc::new(PolicyOs), home.to_str().unwrap(), None).unwrap();
    (World(home), reader, ids, size)
}

fn writer(path: &Path, mode: &str) -> Connection {
    let db = Connection::open(path).unwrap();
    db.busy_timeout(Duration::from_secs(30)).unwrap();
    let got: String = db
        .query_row(&format!("PRAGMA journal_mode={mode}"), [], |row| row.get(0))
        .unwrap();
    assert_eq!(got.to_uppercase(), mode);
    db.execute_batch("PRAGMA synchronous=OFF; PRAGMA cache_size=8")
        .unwrap();
    db
}

fn change(db: &Connection, name: &str, ids: &[String], size: i64, at: usize) {
    for (n, one) in ids.iter().enumerate() {
        let (sql, value) = if name == STATE {
            (
                "UPDATE threads SET archived=? WHERE id=?",
                i64::from(!bit(n, at)),
            )
        } else {
            (
                "UPDATE thread_history_projection_state SET next_rollout_byte_offset=? WHERE thread_id=?",
                if bit(n, at) { size } else { 0 },
            )
        };
        db.prepare_cached(sql)
            .unwrap()
            .execute((value, one))
            .unwrap();
    }
    db.execute_batch("UPDATE filler SET x=randomblob(3000) WHERE n%2=0")
        .unwrap();
}

/// The conversations a listing finds, as a bit for each.
fn listed(reader: &LocalSource, ids: &[String]) -> Option<Vec<bool>> {
    let found = reader
        .latest_failures(&Value::from(1788624400), &Default::default(), false, false)
        .map_err(|why| eprintln!("listing: {why:?}"))
        .ok()?;
    let named: Vec<Value> = found
        .iter()
        .map(|row| row.get("thread_id").unwrap().clone())
        .collect();
    Some(
        ids.iter()
            .map(|one| named.contains(&Value::from(one.as_str())))
            .collect(),
    )
}

fn fresh(answer: car_codex::Result<car_machine::json::Map>) -> Option<bool> {
    match answer.unwrap().get("fresh") {
        Some(Value::Bool(fresh)) => Some(*fresh),
        _ => None,
    }
}

/// One observation of conversation `n` within the commits `low..=high`, not before commit `from`: the first it can be.
fn placed(n: usize, seen: bool, from: usize, low: usize, high: usize) -> Option<usize> {
    (from.max(low)..=high).find(|at| bit(n, *at) == seen)
}

#[test]
fn a_writer_beside_the_batches_never_gives_a_stale_or_torn_answer() {
    let _disk = DISK.read().unwrap_or_else(|err| err.into_inner());
    for mode in MODES {
        for name in [STATE, HISTORY] {
            let (home, reader, ids, size) = world(&format!("beside-{mode}-{name}"));
            let (begun, finished) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let stop = Arc::new(AtomicBool::new(false));
            let writing = {
                let (path, ids) = (home.0.join(name), ids.clone());
                let (begun, finished, stop) = (begun.clone(), finished.clone(), stop.clone());
                let db = writer(&path, mode);
                std::thread::spawn(move || {
                    let mut at = 0;
                    while !stop.load(Ordering::SeqCst) {
                        at += 1;
                        db.execute_batch("BEGIN IMMEDIATE").unwrap();
                        change(&db, name, &ids, size, at);
                        begun.store(at, Ordering::SeqCst);
                        db.execute_batch("COMMIT").unwrap();
                        finished.store(at, Ordering::SeqCst);
                        // Four commits close together, then one that stands long enough for a whole listing.
                        let pause = (at as u64 * 7919) % 60;
                        std::thread::sleep(Duration::from_millis(if at % 5 == 0 {
                            700
                        } else {
                            pause
                        }));
                    }
                })
            };
            let until = Instant::now() + seconds();
            let (mut seen, mut unknown, mut same) = (0, 0, 0);
            while Instant::now() < until {
                let mut at = 0;
                if name == STATE {
                    let low = finished.load(Ordering::SeqCst);
                    let Some(found) = listed(&reader, &ids) else {
                        unknown += 1;
                        continue;
                    };
                    let high = begun.load(Ordering::SeqCst);
                    same += usize::from(low == high);
                    for (n, bit) in found.iter().enumerate() {
                        at = placed(n, *bit, at, low, high).unwrap_or_else(|| {
                            panic!("{mode}: listing, conversation {n} {bit}, commits {low}..={high}, after {at}")
                        });
                    }
                    seen += found.len();
                } else {
                    let mut batch = reader.projections(&ids);
                    for n in 0..ids.len() {
                        let low = finished.load(Ordering::SeqCst);
                        let answer = fresh(batch.next().unwrap());
                        let high = begun.load(Ordering::SeqCst);
                        same += usize::from(low == high);
                        let Some(answer) = answer else {
                            unknown += 1;
                            continue;
                        };
                        at = placed(n, answer, at, low, high).unwrap_or_else(|| {
                            panic!("{mode}: projection {n} {answer}, commits {low}..={high}, after {at}")
                        });
                        seen += 1;
                    }
                }
            }
            stop.store(true, Ordering::SeqCst);
            writing.join().unwrap();
            eprintln!(
                "{mode} {name}: {seen} observations, {same} reads inside one commit, {unknown} unknown, {} commits",
                finished.load(Ordering::SeqCst)
            );
        }
    }
}

/// The same, step by step: a commit between two observations is seen by the next one, whoever left a journal behind.
#[test]
fn a_commit_between_two_observations_is_seen_in_every_mode() {
    let _disk = DISK.read().unwrap_or_else(|err| err.into_inner());
    for mode in MODES {
        for spill in [false, true] {
            let (home, reader, ids, size) = world(&format!("between-{mode}-{spill}"));
            let db = writer(&home.0.join(HISTORY), mode);
            if !spill {
                db.execute_batch("PRAGMA cache_size=-20000").unwrap();
            }
            let mut batch = reader.projections(&ids);
            for (n, one) in ids.iter().enumerate() {
                if n % 3 == 1 {
                    db.execute_batch("BEGIN IMMEDIATE").unwrap();
                    change(&db, HISTORY, &ids, size, n);
                    db.execute_batch("COMMIT").unwrap();
                }
                let at = if n == 0 { 0 } else { (n - 1) / 3 * 3 + 1 };
                let answer = batch.next().unwrap();
                assert_eq!(answer, reader.projection(one), "{mode} {spill} {n}");
                assert_eq!(fresh(answer), Some(bit(n, at)), "{mode} {spill} {n}");
            }
        }
    }
}

/// How often a writer that does not wait is refused the lock it reserves, beside the reads, in each mode.
#[test]
fn no_mode_has_a_writer_refused_its_reservation() {
    let _disk = DISK.read().unwrap_or_else(|err| err.into_inner());
    for mode in MODES {
        let (home, reader, ids, size) = world(&format!("refused-{mode}"));
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let asked = ids.clone();
        let reading = std::thread::spawn(move || {
            let mut rounds = 0;
            while !done.load(Ordering::SeqCst) {
                let _ = listed(&reader, &asked);
                assert_eq!(reader.projections(&asked).count(), asked.len());
                rounds += 1;
            }
            rounds
        });
        let db = writer(&home.0.join(STATE), mode);
        db.busy_timeout(Duration::ZERO).unwrap();
        let (mut tries, mut refused, mut held, mut commits, mut other) =
            (0, 0, 0, 0, Vec::<String>::new());
        let until = Instant::now() + seconds();
        while Instant::now() < until {
            db.execute_batch("BEGIN").unwrap();
            // The shared lock first: every reader of SQLite's contends for that one a moment.
            let shared = db.query_row("SELECT count(*) FROM threads", [], |row| {
                row.get::<_, i64>(0)
            });
            if shared.is_ok() {
                tries += 1;
                match db.execute(
                    "UPDATE threads SET archived=? WHERE id=?",
                    (i64::from(!bit(0, tries)), &ids[0]),
                ) {
                    Err(why) => {
                        refused += 1;
                        other.push(why.to_string());
                    }
                    // A commit meets the readers' shared locks, as it always did; anything else is a fault of ours.
                    Ok(_) => match db.execute_batch("COMMIT") {
                        Ok(()) => commits += 1,
                        Err(why) if why.to_string().contains("locked") => held += 1,
                        Err(why) => other.push(why.to_string()),
                    },
                }
            }
            if !db.is_autocommit() {
                let _ = db.execute_batch("ROLLBACK");
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        stop.store(true, Ordering::SeqCst);
        let rounds = reading.join().unwrap();
        eprintln!(
            "{mode}: {refused} of {tries} reservations refused, {commits} commits, {held} held up by a reader, {rounds} rounds, other {other:?}"
        );
        assert_eq!(refused, other.len(), "{mode} {size}: {other:?}");
        // v0.6.26's own reads refused 1 of 828 in PERSIST: SQLite looks whether the journal left there is a live one.
        // A lock over the whole file (18c679b53) refused 3 to 6 of 100.
        assert!(refused <= 1 + tries / 100, "{mode}: {refused} of {tries}");
    }
}

// Time the contested read, from resolving the locked database to the first
// rollout path after it. A projection can visit a rollout before opening
// history, and a listing has another 23 conversations to finish afterwards.
#[derive(Default)]
struct ReadClock(std::sync::Mutex<Observation>);

#[derive(Default)]
struct Observation {
    database: &'static str,
    ready: Option<std::sync::mpsc::SyncSender<Instant>>,
    start: Option<Instant>,
    waited: Option<Duration>,
    last_state: Option<Instant>,
}

impl car_policy::settings::os::Os for ReadClock {
    fn is_symlink(&self, path: &Path) -> bool {
        PolicyOs.is_symlink(path)
    }
    fn is_junction(&self, path: &Path) -> bool {
        PolicyOs.is_junction(path)
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        PolicyOs.normcase(text)
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        PolicyOs.abspath(text)
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        let path = String::from_utf16_lossy(text);
        let mut clock = self.0.lock().unwrap();
        if let Some(start) = clock.start
            && path.ends_with(".jsonl")
        {
            clock.waited.get_or_insert_with(|| start.elapsed());
        }
        let answer = PolicyOs.resolve(text);
        if path.ends_with(STATE) {
            clock.last_state = Some(Instant::now());
        }
        if path.ends_with(clock.database)
            && let Some(ready) = clock.ready.take()
        {
            let start = Instant::now();
            clock.start = Some(start);
            ready.send(start).unwrap();
        }
        answer
    }
    fn replace(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        PolicyOs.replace(from, to)
    }
}

/// Locked for a second, then free: the batch, the listing and the single read all wait and answer.
#[test]
fn a_database_locked_for_a_second_is_answered_after_it() {
    let _disk = DISK.write().unwrap_or_else(|err| err.into_inner());
    let (home, _, ids, _) = world("second");
    let clock = Arc::new(ReadClock::default());
    let reader = LocalSource::new(clock.clone(), home.0.to_str().unwrap(), None).unwrap();
    for name in [STATE, HISTORY] {
        for read in ["single", "batch", "middle", "listing"] {
            let mut batch = reader.projections(&ids);
            if read == "middle" {
                assert_eq!(fresh(batch.next().unwrap()), Some(bit(0, 0)));
            }
            let db = writer(&home.0.join(name), "DELETE");
            db.execute_batch("BEGIN EXCLUSIVE; UPDATE filler SET x=randomblob(3000)")
                .unwrap();
            let (ready, started) = std::sync::mpsc::sync_channel(1);
            *clock.0.lock().unwrap() = Observation {
                database: name,
                ready: Some(ready),
                ..Default::default()
            };
            let freed = std::thread::spawn(move || {
                let start: Instant = started.recv_timeout(Duration::from_secs(30)).unwrap();
                std::thread::sleep(Duration::from_secs(1));
                let oversleep = start.elapsed().saturating_sub(Duration::from_secs(1));
                db.execute_batch("COMMIT").unwrap();
                oversleep
            });
            let begin = Instant::now();
            match read {
                "single" => assert_eq!(fresh(reader.projection(&ids[1])), Some(bit(1, 0))),
                "batch" => assert_eq!(fresh(batch.next().unwrap()), Some(bit(0, 0))),
                "middle" => assert_eq!(fresh(batch.next().unwrap()), Some(bit(1, 0))),
                _ => assert_eq!(
                    listed(&reader, &ids),
                    Some((0..MANY).map(|n| bit(n, 0)).collect())
                ),
            }
            let elapsed = begin.elapsed();
            let waited = clock
                .0
                .lock()
                .unwrap()
                .waited
                .expect("rollout after database read");
            let waited = waited.saturating_sub(freed.join().unwrap());
            eprintln!("{name} {read}: database {waited:?}, whole answer {elapsed:?}");
            assert!(waited < Duration::from_millis(2900), "{name} {read}");
            let rest = batch.map(fresh).collect::<Vec<_>>();
            assert_eq!(
                rest,
                (MANY - rest.len()..MANY)
                    .map(|n| Some(bit(n, 0)))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// No history file yet, and the state database that says whether one is due locked: a batch waits as long as single reads.
#[test]
fn a_history_not_made_yet_is_not_waited_for_twice() {
    let _disk = DISK.write().unwrap_or_else(|err| err.into_inner());
    let (home, _, ids, _) = world("unmade");
    let clock = Arc::new(ReadClock::default());
    let reader = LocalSource::new(clock.clone(), home.0.to_str().unwrap(), None).unwrap();
    std::fs::remove_file(home.0.join(HISTORY)).unwrap();
    let db = writer(&home.0.join(STATE), "DELETE");
    db.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let begin = Instant::now();
    let single = reader.projection(&ids[0]);
    let alone = begin.elapsed();
    let single_open = clock.0.lock().unwrap().last_state.take().unwrap();
    let begin = Instant::now();
    let batch = reader.projections(&ids[..1]).next().unwrap();
    let together = begin.elapsed();
    // The final state open is the same blocking single read on both paths.
    // Measure all extra work up to that open, including any wait in prefetch.
    // Two independently scheduled SQLite busy timeouts need not take equal time.
    let fallback = clock.0.lock().unwrap().last_state.unwrap();
    let extra = fallback.duration_since(begin);
    eprintln!("single {alone:?}, batch {together:?}, fallback after {extra:?}");
    assert_eq!(single, batch);
    assert!(fallback > single_open);
    assert!(
        extra < Duration::from_millis(1500),
        "fallback after {extra:?}"
    );
}
