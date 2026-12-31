use super::*;
use std::path::PathBuf;
#[path = "../../../tests/nu12/service.rs"]
mod service;
struct Home(PathBuf, Option<(std::sync::MutexGuard<'static, ()>, bool)>);
impl Drop for Home {
    fn drop(&mut self) {
        if let Some((_, old)) = &self.1 {
            documented::set_on(*old);
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn home() -> (Home, LocalSource) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "car-switch-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir(&path).unwrap();
    let source = LocalSource::new(
        Arc::new(crate::system::PolicyOs),
        path.to_str().unwrap(),
        None,
    )
    .unwrap();
    (Home(path, None), source)
}
fn check_unreadable(busy: bool) {
    let (home, source) = home();
    let path = home.0.join("queue_1.sqlite");
    let _writer = if busy {
        let writer = Connection::open(&path).unwrap();
        writer
            .execute_batch("CREATE TABLE queued_items(id,thread_id,payload_json); BEGIN EXCLUSIVE")
            .unwrap();
        Some(writer)
    } else {
        std::fs::write(&path, b"this is a damaged database").unwrap();
        None
    };
    let answer = source.check_file(
        path.to_str().unwrap(),
        crate::paths::kind("queue").unwrap(),
        Duration::ZERO,
    );
    assert!(
        answer.is_err(),
        "unreadable must never be classified as a missing column"
    );
    assert_eq!(
        answer.err().unwrap(),
        Error::source("No Codex queue database with the required schema")
    );
}
#[test]
fn busy_is_not_schema() {
    check_unreadable(true)
}
#[test]
fn damaged_is_not_schema() {
    check_unreadable(false)
}
#[test]
fn missing_column_is_schema() {
    let (home, source) = home();
    let path = home.0.join("queue_1.sqlite");
    Connection::open(&path)
        .unwrap()
        .execute_batch("CREATE TABLE queued_items(id,thread_id)")
        .unwrap();
    assert!(
        source
            .check_file(
                path.to_str().unwrap(),
                crate::paths::kind("queue").unwrap(),
                Duration::ZERO
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(
        source.resolve("queue"),
        Err(Error::source(
            "No Codex queue database with the required schema"
        ))
    );
}

use crate::documented::{self, Scope, Tables};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
thread_local! { pub(super) static OPENS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)}; }

const ID: &str = "0a1b2c3d-0001-7000-8000-00000000000a";
const FAILED: &str = "0a1b2c3d-0001-7000-8000-00000000000b";
const PERSON: &str = "0a1b2c3d-0001-7000-8000-00000000000c";
const STATE: &str =
    "CREATE TABLE threads(id,rollout_path,source,thread_source,archived,history_mode)";
const HISTORY:&str="CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal)";
const QUEUE: &str = "CREATE TABLE queued_items(id,thread_id,payload_json)";
fn marker() -> String {
    ids::marker(&"a".repeat(64))
}

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<(&'static str, Scope)>>,
    now: AtomicU64,
    refuse: AtomicBool,
    omit_anchor: AtomicBool,
    failed_last: AtomicBool,
    partial: AtomicBool,
}
impl Tables for Fake {
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> Result<Connection> {
        self.calls.lock().unwrap().push((kind.name, scope.clone()));
        if self.refuse.load(Relaxed) {
            return Err(Error::unavailable());
        }
        let db = Connection::open_in_memory()?;
        match kind.name {
            "history" => {
                db.execute_batch(HISTORY)?;
                let at = scope.after.as_ref().map_or(1, |after| {
                    assert_eq!(after.turn_id, FAILED);
                    after.ordinal
                });
                for id in &scope.threads {
                    if !self.omit_anchor.load(Relaxed) {
                        db.execute("INSERT INTO thread_turns VALUES(?,?,'failed',NULL,1700000000,1700000001,?,NULL)",(id,FAILED,at))?;
                    }
                    if self.failed_last.load(Relaxed) {
                        db.execute(
                            "UPDATE thread_turns SET error_json=? WHERE thread_id=?",
                            (r#"{"codexErrorInfo":"usageLimitExceeded"}"#, id),
                        )?;
                        continue;
                    }
                    db.execute(
                        "INSERT INTO thread_items VALUES(?,?,'person','userMessage','{}',2)",
                        (id, PERSON),
                    )?;
                    db.execute("INSERT INTO thread_turns VALUES(?,?,'completed',NULL,1700000002,1700000003,?,'person')",(id,PERSON,at+1))?;
                    db.execute(
                        "INSERT INTO thread_items VALUES(?,?,'marker','userMessage',?,1)",
                        (id, FAILED, marker()),
                    )?;
                }
            }
            "state" => {
                db.execute_batch(STATE)?;
                for id in &scope.threads {
                    db.execute(
                        "INSERT INTO threads VALUES(?,NULL,'vscode','user',1,'paginated')",
                        [id],
                    )?;
                }
            }
            "queue" => {
                if self.partial.load(Relaxed) {
                    db.execute_batch("CREATE TABLE queued_items(thread_id,payload_json)")?;
                    return Ok(db);
                }
                db.execute_batch(QUEUE)?;
                db.execute("INSERT INTO queued_items VALUES('theirs',?,'{}')", [ID])?;
            }
            _ => unreachable!(),
        }
        Ok(db)
    }
}
impl Home {
    fn make(&self, name: &str, schema: &str) -> Connection {
        let db = Connection::open(self.0.join(format!("{name}_1.sqlite"))).unwrap();
        db.execute_batch(schema).unwrap();
        db
    }
    fn conversation(&self) {
        self.make("state", STATE)
            .execute(
                "INSERT INTO threads VALUES(?,NULL,'vscode','user',0,'paginated')",
                [ID],
            )
            .unwrap();
    }
}
fn ready() -> (Home, LocalSource, Arc<Fake>) {
    static FLAG: Mutex<()> = Mutex::new(());
    let lock = FLAG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let (mut home, mut source) = home();
    home.1 = Some((lock, documented::on()));
    documented::set_on(true);
    let fake = Arc::new(Fake::default());
    let time = fake.clone();
    source.clock = Some(Arc::new(move || time.now.load(Relaxed) as f64));
    (home, source.with_documented(Some(fake.clone())), fake)
}
fn wait<T>(fake: &Fake, mut look: impl FnMut() -> Result<T>) {
    assert!(look().is_err());
    fake.now.store(59, Relaxed);
    assert!(look().is_err());
    assert!(look().is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
    fake.now.store(60, Relaxed);
}

#[test]
fn ordinary_tick_has_the_same_opens_and_no_helper() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("queue", QUEUE);
    home.make("thread_history", HISTORY);
    let tick = |s: &LocalSource| {
        OPENS.with(|n| n.set(0));
        let failures = s
            .latest_failures(&Value::from(1700000000), &BTreeSet::new(), false, false)
            .unwrap();
        let presence = s.marker_presence(ID, &marker()).unwrap();
        let projection = s.projection(ID).unwrap();
        (failures, presence, projection, OPENS.with(|n| n.get()))
    };
    let baseline = tick(&source.clone().with_documented(None));
    assert_eq!(baseline.3, 6);
    assert_eq!(tick(&source), baseline);
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn only_the_missing_queue_switches_after_a_minute() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("thread_history", HISTORY);
    wait(&fake, || source.foreign_queued(ID, &marker()));
    assert_eq!(source.foreign_queued(ID, &marker()), Ok(1));
    let presence = source.marker_presence(ID, &marker()).unwrap();
    assert_eq!(presence["history"], Value::from(0));
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(
        calls
            .iter()
            .all(|(k, s)| *k == "queue" && s.threads == [ID] && s.after.is_none())
    );
}
#[test]
fn clones_share_three_looks_and_repair_resets_immediately() {
    let (home, source, fake) = ready();
    home.conversation();
    let other = source.clone();
    let read = |s: &LocalSource| s.foreign_queued(ID, &marker());
    assert!(read(&source).is_err());
    fake.now.store(61, Relaxed);
    assert!(read(&other).is_err());
    assert_eq!(read(&source), Ok(1));
    let db = home.make("queue", QUEUE);
    assert_eq!(read(&other), Ok(0));
    db.execute_batch("ALTER TABLE queued_items DROP COLUMN payload_json")
        .unwrap();
    assert!(read(&source).is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}
#[test]
fn a_changed_state_column_cannot_switch() {
    let (home, source, fake) = ready();
    home.make("state", "CREATE TABLE threads(id)");
    home.make("queue", QUEUE);
    wait(&fake, || source.thread_row(ID));
    assert_eq!(
        source.thread_row(ID).unwrap_err(),
        LocalSource::unsupported("state")
    );
    assert_eq!(source.foreign_queued(ID, &marker()), Ok(0));
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn a_refused_marker_read_never_reports_zero() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("queue", QUEUE);
    wait(&fake, || source.marker_presence(ID, &marker()));
    fake.refuse.store(true, Relaxed);
    assert_eq!(
        source.marker_presence(ID, &marker()),
        Err(Error::unavailable())
    );
    fake.refuse.store(false, Relaxed);
    assert_eq!(
        source.marker_presence(ID, &marker()).unwrap()["history"],
        Value::from(1)
    );
}
#[test]
fn no_history_yet_and_empty_home_stay_as_they_were() {
    let (home, source, fake) = ready();
    for t in [0, 30, 60] {
        fake.now.store(t, Relaxed);
        assert_eq!(
            source.marker_rows(ID, &marker()),
            Err(LocalSource::unsupported("state"))
        );
        assert_eq!(
            source.foreign_queued(ID, &marker()),
            Err(LocalSource::unsupported("queue"))
        );
    }
    home.make("state", STATE);
    for t in [61, 91, 121] {
        fake.now.store(t, Relaxed);
        assert_eq!(
            source.marker_rows(ID, &marker()),
            Err(Error::history_not_yet())
        );
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn later_person_is_visible_past_a_stored_ordinal_of_900() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.later_turns_after(ID, &Value::from(900), Some(FAILED), &marker());
    wait(&fake, read);
    let later = read().unwrap();
    assert_eq!(later.len(), 1);
    assert_eq!(later[0]["kind"], Value::from("foreign"));
    assert_eq!(later[0]["turn_id"], Value::from(PERSON));
    assert_eq!(later[0]["ordinal"], Value::from(901));
    assert!(
        source
            .later_turns(ID, &Value::from(900), &marker())
            .is_err()
    );
}
#[test]
fn progress_uses_the_recorded_turn_too() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || source.marker_rows(ID, &marker()));
    let p = source
        .progress_after(ID, &Value::from(900), Some(FAILED))
        .unwrap();
    assert_eq!(p["later_completed"], Value::Bool(true));
    assert_eq!(
        fake.calls.lock().unwrap()[0]
            .1
            .after
            .as_ref()
            .unwrap()
            .ordinal,
        900
    );
    fake.refuse.store(true, Relaxed);
    assert!(
        source
            .progress_after(ID, &Value::from(900), Some(FAILED))
            .is_err()
    );
}

impl Home {
    fn session(&self, id: &str) -> PathBuf {
        let sessions = self.0.join("sessions").join("2026");
        std::fs::create_dir_all(&sessions).unwrap();
        let path = sessions.join(format!("rollout-{id}.jsonl"));
        std::fs::write(&path,format!(r#"{{"type":"session_meta","payload":{{"id":"{id}","source":"vscode","originator":"Codex Desktop","thread_source":"user"}}}}"#)+"\n").unwrap();
        path
    }
    fn eligible(&self) {
        let path = self.session(ID);
        self.make("state", STATE)
            .execute(
                "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
                (ID, path.to_str().unwrap()),
            )
            .unwrap();
    }
}

#[test]
fn a_page_missing_the_anchor_is_unknown() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || source.marker_rows(ID, &marker()));
    fake.omit_anchor.store(true, Relaxed);
    assert!(
        source
            .later_turns_after(ID, &Value::from(900), Some(FAILED), &marker())
            .is_err()
    );
}
#[test]
fn latest_cannot_move_a_made_ordinal_into_a_record() {
    let (home, source, fake) = ready();
    home.eligible();
    wait(&fake, || source.latest(ID));
    fake.failed_last.store(true, Relaxed);
    let latest = source.latest(ID).unwrap().unwrap();
    assert_eq!(latest["ordinal"], Value::Null);
    assert!(detect(&Value::Object(latest)).unwrap().is_none());
}
#[test]
fn a_file_is_believed_only_after_it_stood_still_for_the_measured_lag_even_in_a_batch() {
    let (home, source, fake) = ready();
    home.eligible();
    let written = |ago| {
        let file = std::fs::File::options()
            .append(true)
            .open(home.session(ID))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(ago))
            .unwrap();
    };
    written(600);
    wait(&fake, || source.marker_rows(ID, &marker()));
    let fresh = || source.projection(ID).unwrap()["fresh"].clone();
    assert_eq!(fresh(), Value::Bool(false), "seen once");
    fake.now.store(60 + 15, Relaxed);
    assert_eq!(fresh(), Value::Bool(false), "not longer than the lag");
    fake.now.store(60 + 16, Relaxed);
    assert_eq!(fresh(), Value::Bool(true));
    written(300);
    assert_eq!(fresh(), Value::Bool(false), "written again");
    fake.calls.lock().unwrap().clear();
    let single = source.projection(ID).unwrap();
    assert_eq!(single["fresh"], Value::Bool(false));
    assert_eq!(single["table"], Value::Null);
    let batch = source
        .projections(&[ID.to_string()])
        .next()
        .unwrap()
        .unwrap();
    assert_eq!(batch, single);
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
}
#[test]
fn documented_projection_of_a_split_is_unknown() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || source.marker_rows(ID, &marker()));
    assert!(source.project_current(ID, PERSON).is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn only_a_complete_older_list_can_meet_a_measured_lag() {
    let db = Connection::open_in_memory().unwrap();
    let times = |end: &str| sql::query(&db, &format!("SELECT 1700000000,{end}"), &[]).unwrap();
    let now = 1700000003.0;
    let older = |end| projections::older_than(&times(end), now, 1000).unwrap();
    assert_eq!(older("1700000001"), Some(true));
    assert_eq!(older("1700000002"), Some(false));
    assert_eq!(older("1700000004"), Some(false));
    assert_eq!(older("NULL"), None);
    assert_eq!(older("1700000001 UNION ALL SELECT 1700000002,NULL"), None);
}

mod surveys;

#[test]
fn minute_look_survives_shorter_ticks_and_stops_at_repair() {
    let (home, source, fake) = ready();
    home.conversation();
    home.session(ID);
    assert_eq!(source.documented_wait(), None);
    let look = || {
        source.begin_documented_look(false);
        source.latest_failures(&Value::from(1700000000), &BTreeSet::new(), false, false)
    };
    wait(&fake, look);
    assert_eq!(look(), Err(LocalSource::unsupported("history")));
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Null);
    assert_eq!(source.documented_wait().unwrap().0, Some(60.0));
    for t in [65, 90, 119] {
        fake.now.store(t, Relaxed);
        assert!(look().is_err());
        assert_eq!(source.documented_wait().unwrap().0, Some(120.0 - t as f64));
    }
    fake.now.store(120, Relaxed);
    assert_eq!(look(), Err(LocalSource::unsupported("history")));
    assert_eq!(source.projection(ID).unwrap()["fresh"], Value::Null);
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    home.make("thread_history", HISTORY);
    assert!(look().unwrap().is_empty());
    assert_eq!(source.documented_wait(), None);
}
#[test]
fn queue_only_takes_five_seconds_never_a_new_tick() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.foreign_queued(ID, &marker());
    wait(&fake, read);
    source.begin_documented_look(false);
    assert_eq!(read(), Ok(1));
    assert_eq!(source.documented_wait(), Some((None, 5.0)));
    for t in 61..=69 {
        fake.now.store(t, Relaxed);
        if source.begin_documented_look(true) {
            assert_eq!(read(), Ok(1));
        }
    }
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    home.make("queue", QUEUE);
    assert_eq!(read(), Ok(0));
    assert_eq!(source.documented_wait(), None);
}

#[test]
fn a_partial_table_cannot_prove_no_queue_marker() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("thread_history", HISTORY);
    wait(&fake, || source.marker_presence(ID, &marker()));
    fake.partial.store(true, Relaxed);
    assert!(source.marker_presence(ID, &marker()).is_err());
}

#[test]
fn a_lock_breaks_the_streak_even_after_a_switch() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.foreign_queued(ID, &marker());
    wait(&fake, read);
    assert_eq!(read(), Ok(1));
    let writer = home.make("queue", "CREATE TABLE queued_items(id);BEGIN EXCLUSIVE");
    let result = ReadBatch::once(&source).read_within(
        Duration::ZERO,
        "queue",
        None,
        About::Thread(ID),
        |_, _| Ok(()),
    );
    assert_eq!(result, Err(LocalSource::unsupported("queue")));
    writer.execute_batch("ROLLBACK").unwrap();
    fake.now.store(180, Relaxed);
    assert_eq!(read(), Err(LocalSource::unsupported("queue")));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn off_and_elsewhere_never_ask_this_homes_helper() {
    let (dir, source, fake) = ready();
    dir.conversation();
    let (other, _) = home();
    other.conversation();
    let elsewhere = source.elsewhere(other.0.to_str().unwrap()).unwrap();
    for (s, on) in [(&elsewhere, true), (&source, false)] {
        documented::set_on(on);
        for t in [0, 30, 60] {
            fake.now.store(t, Relaxed);
            assert_eq!(
                s.foreign_queued(ID, &marker()),
                Err(LocalSource::unsupported("queue"))
            );
            assert_eq!(s.documented_wait(), None);
        }
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn repeated_reads_inside_one_timed_look_are_not_three_looks() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.foreign_queued(ID, &marker());
    source.begin_documented_look(false);
    for _ in 0..5 {
        assert!(read().is_err());
    }
    fake.now.store(60, Relaxed);
    source.begin_documented_look(false);
    assert!(read().is_err());
    fake.now.store(61, Relaxed);
    source.begin_documented_look(false);
    assert_eq!(read(), Ok(1));
}

#[test]
fn empty_state_stays_empty_with_an_old_rollout() {
    let (home, source, fake) = ready();
    home.make("state", STATE);
    home.session(ID);
    for t in [0, 30, 60] {
        fake.now.store(t, Relaxed);
        assert_eq!(
            source.foreign_queued(ID, &marker()),
            Err(LocalSource::unsupported("queue"))
        );
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn resolving_a_good_file_restarts_the_clock() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.foreign_queued(ID, &marker());
    wait(&fake, read);
    assert_eq!(read(), Ok(1));
    let db = home.make("queue", QUEUE);
    assert!(source.resolve("queue").is_ok());
    db.execute_batch("ALTER TABLE queued_items DROP COLUMN payload_json")
        .unwrap();
    assert!(read().is_err());
}

#[test]
fn only_a_queue_watch_can_read_again_after_five_seconds() {
    let (home, source, fake) = ready();
    home.conversation();
    let read = || source.foreign_queued(ID, &marker());
    wait(&fake, read);
    source.begin_documented_look(false);
    assert_eq!(read(), Ok(1));
    fake.now.store(66, Relaxed);
    source.begin_documented_look(false);
    assert!(read().is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    assert!(source.begin_documented_look(true));
    assert_eq!(read(), Ok(1));
    fake.now.store(120, Relaxed);
    source.begin_documented_look(false);
    assert_eq!(read(), Ok(1));
    assert_eq!(fake.calls.lock().unwrap().len(), 3);
}

#[test]
fn two_anchors_must_stand_in_the_recorded_order() {
    let (home, source, fake) = ready();
    home.eligible();
    wait(&fake, || source.latest(ID));
    let record = |id: &str, ordinal: i64, end: i64| {
        obj(vec![
            ("thread_id", Value::from(ID)),
            ("turn_id", Value::from(id)),
            ("ordinal", Value::from(ordinal)),
            ("completed_at", Value::from(end)),
        ])
    };
    let first = record(FAILED, 900, 1700000001);
    let last = record(PERSON, 932, 1700000003);
    source.recorded_turns(&mut [&last, &first].into_iter());
    assert_eq!(
        source.latest(ID).unwrap().unwrap()["ordinal"],
        Value::from(932)
    );
    let wrong = record(PERSON, 890, 1700000003);
    source.recorded_turns(&mut [&first, &wrong].into_iter());
    assert!(source.latest(ID).is_err());
    assert!(source.marker_rows(ID, &marker()).is_err());
    assert!(
        source
            .later_turns_after(ID, &Value::from(900), Some(FAILED), &marker())
            .is_err()
    );
}

#[test]
fn a_later_turn_has_a_status_but_no_storable_identity() {
    let (home, source, fake) = ready();
    home.eligible();
    wait(&fake, || source.latest(ID));
    let first = obj(vec![
        ("thread_id", Value::from(ID)),
        ("turn_id", Value::from(FAILED)),
        ("ordinal", Value::from(900)),
        ("completed_at", Value::from(1700000001)),
    ]);
    source.recorded_turns(&mut [&first].into_iter());
    let latest = source.latest(ID).unwrap().unwrap();
    assert_eq!(latest["turn_id"], Value::from(PERSON));
    assert_eq!(latest["status"], Value::from("completed"));
    assert_eq!(latest["ordinal"], Value::Null);
    assert!(detect(&Value::Object(latest)).unwrap().is_none());
}
