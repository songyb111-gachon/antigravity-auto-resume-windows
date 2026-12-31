//! The reproducing review of v0.6.29's R3: cases its own comparisons do not hold. The keyed look at one usage request
//! says of itself that it answers as the listing (`usage_checks_asked`) would; a batch says it reads one snapshot.

use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use car_machine::domain::newtypes::{InterruptionId, ThreadId};
use car_machine::domain::states::RecordState;
use car_machine::json::{Map, Str, Value};
use car_machine::lax::Lax;
use car_store::Store;
use car_store::records::Register;
use car_store::session::Links;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The product's probe says a junction is no symbolic link (`Path.is_symlink()`), and nothing here is one.
struct NoLinks;
impl Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("car-v0629-r3rev-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(home: &Path) -> Store {
    Store::open(home, Arc::new(NoLinks)).unwrap()
}

/// What the listing answers for `id`, the answer the keyed look stands for.
fn listed(store: &Store, id: &str) -> Option<f64> {
    match store.usage_checks_asked(NOW).unwrap().get(id) {
        Some(Value::Float(at)) => Some(*at),
        None => None,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_junction_named_in_capitals_is_no_request_though_it_leads_to_the_lower_case_name() {
    let home = Scratch::new("junction");
    let store = open(&home.0);
    let id = "ab".repeat(32);
    let folder = home.0.join("usage-checks");
    let away = home.0.join("away").join(&id);
    std::fs::create_dir_all(&away).unwrap();
    std::fs::create_dir(&folder).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(folder.join(id.to_uppercase()))
        .arg(&away)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    assert!(made.status.success(), "a junction: {made:?}");
    assert_eq!(
        listed(&store, &id),
        None,
        "the folder names it in capitals only"
    );
    assert_eq!(store.usage_check_asked(&id), listed(&store, &id));
}

#[test]
fn a_request_another_program_holds_or_is_deleting_is_answered_as_the_listing_does() {
    let home = Scratch::new("held");
    let store = open(&home.0);
    let id = "ab".repeat(32);
    let folder = home.0.join("usage-checks");
    let file = folder.join(&id);
    let same = |what: &str, wanted: Option<f64>| {
        assert_eq!(listed(&store, &id), wanted, "{what}, listed");
        assert_eq!(store.usage_check_asked(&id), wanted, "{what}, keyed");
    };
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    same("written", Some(NOW));
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    same("held by another program", Some(0.0));
    drop(held);
    let kept = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(&file)
        .unwrap();
    // DELETE access and FILE_FLAG_DELETE_ON_CLOSE: closed, the file is deleted once the reader above lets go.
    drop(
        std::fs::OpenOptions::new()
            .access_mode(0x0001_0000)
            .share_mode(7)
            .custom_flags(0x0400_0000)
            .open(&file)
            .unwrap(),
    );
    assert!(std::fs::File::open(&file).is_err(), "it is being deleted");
    same("being deleted", Some(0.0));
    drop(kept);
    same("gone", None);
    assert!(store.ask_usage_check(&id, NOW, "retry_now").unwrap());
    // FILE_FLAG_BACKUP_SEMANTICS opens a folder.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(0x0200_0000)
        .open(&folder)
        .unwrap();
    same("the folder held by another program", None);
    drop(held);
    same("let go", Some(NOW));
}

/// `cancel_thread` turns a conversation off and stops its records in one transaction: a batch sees both or neither,
/// whatever commits beside it.
#[test]
fn a_batch_never_sees_half_of_another_writers_transaction() {
    let home = Scratch::new("batch");
    let store = open(&home.0);
    store.set_enabled(true, NOW).unwrap();
    let id = "a".repeat(64);
    let mut row = Map::new();
    for (name, value) in [
        ("thread_id", Value::from(THREAD)),
        (
            "turn_id",
            Value::lit("0a1b2c3d-0002-7000-8000-000000000001"),
        ),
        ("completed_at", Value::Float(110.0)),
        ("started_at", Value::Float(105.0)),
        ("ordinal", Value::from(1)),
        ("interruption_id", Value::from(id.as_str())),
        ("reset_at", Value::Null),
        ("limit_type", Value::lit("x")),
        ("uncertain", Value::Bool(false)),
        ("category", Value::lit("server_5xx")),
    ] {
        row.insert(Str::lit(name), value);
    }
    let options = Register::new(RecordState::WaitingReset);
    assert!(store.register(&row, NOW, &options).unwrap());
    let path = home.0.join("state.sqlite");
    let stop = Arc::new(AtomicBool::new(false));
    let halt = stop.clone();
    let writer = std::thread::spawn(move || {
        let other = rusqlite::Connection::open(path).unwrap();
        other
            .busy_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let mut turns = 0;
        while !halt.load(Ordering::Relaxed) {
            for (enabled, state) in [(0, "waiting_retry"), (1, "waiting_reset")] {
                other
                    .execute_batch(&format!(
                        "BEGIN IMMEDIATE; UPDATE interruptions SET state='{state}'; \
                         INSERT OR REPLACE INTO threads (thread_id, enabled) VALUES ('{THREAD}', {enabled}); COMMIT"
                    ))
                    .unwrap();
            }
            turns += 1;
        }
        turns
    });
    let (ids, threads) = (
        [InterruptionId::new(Str::new(&id))],
        [ThreadId::lit(THREAD)],
    );
    let mut seen = [0, 0];
    for _ in 0..300 {
        let facts = store.read_facts(&ids, &threads).unwrap();
        let state = facts.records[0].as_ref().unwrap().state();
        let on = facts.thread_enabled[0];
        let wanted = if on {
            RecordState::WaitingReset
        } else {
            RecordState::WaitingRetry
        };
        assert_eq!(state, Lax::Typed(wanted));
        seen[usize::from(on)] += 1;
    }
    stop.store(true, Ordering::Relaxed);
    let turns = writer.join().unwrap();
    assert!(turns > 0 && seen[1] > 0, "{turns} turns, {seen:?}");
}
