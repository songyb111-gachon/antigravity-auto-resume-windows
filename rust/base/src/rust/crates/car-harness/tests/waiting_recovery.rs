//! A real store and SQLite home. The simulated Desktop keeps writing its old tables
//! when the newest schema no longer matches. The reader sees only reduced rows.
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use car_codex::{
    Error, Result,
    documented::{self, Scope, Tables},
    paths::Kind,
    source::LocalSource,
    system::PolicyOs,
};
use car_engine::{Backend, LaunchGuard};
use car_machine::json::{Str, Value};
use car_machine::pyval::Py;
use car_policy::plug::Guarded;
use car_watcher::join::codex::CodexSource;
use rusqlite::Connection;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering::SeqCst},
    },
};
use world::{BASE, World};

#[path = "waiting_recovery/fixture.rs"]
mod fixture;
use fixture::*;
const MISSING: &str = "moved.sqlite";

type Hook = Box<dyn FnOnce() + Send>;

struct Reads {
    root: PathBuf,
    deletes: AtomicUsize,
    claimed: AtomicUsize,
    calls: Mutex<Vec<(String, String)>>,
    fault: Mutex<Option<(usize, Fault)>>,
    bad: Mutex<String>,
    after: Mutex<Option<(usize, Hook)>>,
    usage: Mutex<Option<Hook>>,
}
#[derive(Clone, Copy)]
enum Fault {
    Dead,
    Late,
    Half,
    Pages,
}

impl Reads {
    fn move_file(&self, from: &str, to: &str) {
        fs::rename(self.root.join(from), self.root.join(to)).unwrap();
    }
    fn repair(&self) {
        for (from, to) in [(MISSING, HISTORY), (H, "old_history"), (Q, "old_queue")] {
            if self.root.join(from).exists() {
                self.move_file(from, to)
            }
        }
    }
    fn clear(&self) {
        self.calls.lock().unwrap().clear()
    }
    fn calls(&self) -> Vec<(String, String)> {
        self.calls.lock().unwrap().clone()
    }
}

impl Tables for Reads {
    fn tables(&self, kind: &'static Kind, scope: &Scope) -> Result<Connection> {
        let [id] = scope.threads.as_slice() else {
            return Err(Error::unavailable());
        };
        let state =
            Connection::open(self.root.parent().unwrap().join("home/config/state.sqlite")).unwrap();
        state.busy_timeout(std::time::Duration::ZERO).unwrap();
        state
            .execute_batch("BEGIN IMMEDIATE;ROLLBACK")
            .expect("no store writer during documented IO");
        if state.query_row("SELECT EXISTS(SELECT 1 FROM interruptions WHERE thread_id=? AND state='submitting')",[id],|r|r.get::<_,bool>(0)).unwrap() {
            self.claimed.fetch_add(1,SeqCst);
        }
        assert!(scope.after.is_none(), "no partial marker proofs");
        let n = {
            let mut calls = self.calls.lock().unwrap();
            calls.push((id.clone(), kind.name.into()));
            calls.len()
        };
        if *id == *self.bad.lock().unwrap() {
            return Err(Error::unavailable());
        }
        let db = Connection::open_in_memory()?;
        if let Some((at, fault)) = *self.fault.lock().unwrap()
            && at == n
        {
            match fault {
                Fault::Pages => return Err(Error::Adapter("page_budget")),
                Fault::Dead => return Err(Error::Os),
                Fault::Late => return Err(Error::unavailable()),
                Fault::Half => {
                    db.execute_batch(
                        "CREATE TABLE thread_turns(thread_id); CREATE TABLE queued_items(id)",
                    )?;
                    return Ok(db);
                }
            }
        }
        let file = match kind.name {
            "history" if self.root.join(MISSING).exists() => MISSING,
            "history" => HISTORY,
            "queue" => QUEUE,
            _ => panic!("state must stay on disk"),
        };
        db.execute(
            "ATTACH ? AS desktop",
            [self.root.join(file).to_str().unwrap()],
        )?;
        if file == QUEUE {
            db.execute_batch("CREATE TABLE queued_items(id,thread_id,payload_json)")?;
            db.execute("INSERT INTO queued_items SELECT CASE WHEN instr(payload_json,?2)>0 THEN id END,thread_id,
            CASE WHEN instr(payload_json,?2)>0 THEN json_set(payload_json,'$.UserInput.content[0].text',
            substr(json_extract(payload_json,'$.UserInput.content[0].text'),instr(json_extract(payload_json,'$.UserInput.content[0].text'),?2))) ELSE '{}' END
            FROM desktop.queued_items WHERE thread_id=?1",(id,car_machine::vocab_gen::domain_ids::MARKER_PREFIX))?;
        } else {
            db.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
                CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json)")?;
            db.execute("INSERT INTO thread_turns SELECT thread_id,turn_id,status,error_json,started_at,completed_at,
                CAST(row_number() OVER (ORDER BY rollout_ordinal) AS REAL),first_user_item_id
                FROM desktop.thread_turns WHERE thread_id=?1",[id])?;
            if let Some(at) = &scope.after {
                db.execute("UPDATE thread_turns SET rollout_ordinal=CASE WHEN turn_id=?1 THEN ?2 ELSE
                  rollout_ordinal-(SELECT rollout_ordinal FROM thread_turns WHERE turn_id=?1)+?2 END",(&at.turn_id,at.ordinal))?;
            }
            db.execute("INSERT INTO thread_items SELECT thread_id,turn_id,item_id,item_type,
                CASE WHEN instr(item_json,?2)>0 THEN json_set(item_json,'$.content[0].text',substr(json_extract(item_json,'$.content[0].text'),instr(json_extract(item_json,'$.content[0].text'),?2)))
                ELSE json_remove(item_json,'$.text','$.content') END
                FROM desktop.thread_items WHERE thread_id=?1 ORDER BY rollout_ordinal",(id,car_machine::vocab_gen::domain_ids::MARKER_PREFIX))?;
        }
        db.execute_batch("DETACH desktop; PRAGMA query_only=ON")?;
        let mut hook = self.after.lock().unwrap();
        if hook.as_ref().is_some_and(|(at, _)| *at == n) {
            hook.take().unwrap().1();
        }
        Ok(db)
    }
}

struct Desktop(world::Sim, Arc<Reads>);
impl Backend for Desktop {
    fn app_identity(&self) -> Py<Value> {
        self.0.app_identity()
    }
    fn loaded(&self, id: &str, app: &Value) -> Py<Value> {
        self.0.loaded(id, app)
    }
    fn usage(&self) -> Py<Value> {
        if let Some(hook) = self.1.usage.lock().unwrap().take() {
            hook();
        }
        self.0.usage()
    }
    fn delete_queue(&self, id: &str, key: &str) -> Py<Value> {
        self.1.deletes.fetch_add(1, SeqCst);
        self.0.delete_queue(id, key)
    }
    fn send(&self, id: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        if !guard.prepared() {
            return Ok(Value::Object(car_engine::py::row(vec![(
                "outcome",
                "not_started".into(),
            )])));
        }
        let moved = self.1.root.join(MISSING).exists();
        if moved {
            self.1.move_file(MISSING, HISTORY)
        }
        let answer = self.0.send(id, prompt, guard);
        if moved {
            self.1.move_file(HISTORY, MISSING)
        }
        answer
    }
}

struct Day {
    world: World,
    thread: String,
    key: String,
    source: LocalSource,
    reads: Arc<Reads>,
}
impl Day {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        documented::set_on(true);
        let mut world = World::new(
            &format!("waiting-{}", NEXT.fetch_add(1, SeqCst)),
            &|_, _, _| Arc::new(Guarded::null()),
        );
        let thread = world.new_conversation();
        let root = seed(&world, &thread, RESET);
        let reads = Arc::new(Reads {
            root,
            deletes: AtomicUsize::new(0),
            claimed: AtomicUsize::new(0),
            calls: Mutex::default(),
            fault: Mutex::default(),
            bad: Mutex::default(),
            after: Mutex::default(),
            usage: Mutex::default(),
        });
        let source = fixture::source(&world, &reads.root, reads.clone());
        world.engine.source = Box::new(CodexSource(source.clone()));
        world.engine.backend = Box::new(Desktop(world.sim.clone(), reads.clone()));
        source.begin_documented_look(false);
        world.tick(1.);
        let key = world.record(&thread);
        assert!(!key.is_empty(), "{:?}", world.state(&thread));
        assert_eq!(world.state(&thread).0, "waiting_reset");
        Self {
            world,
            thread,
            key,
            source,
            reads,
        }
    }
    fn broken(files: &[&str]) -> Self {
        let mut day = Self::new();
        for file in files {
            match *file {
                MISSING => day.reads.move_file(HISTORY, MISSING),
                file => break_file(&day.reads.root, file),
            }
        }
        for _ in 0..3 {
            day.tick(30.);
        }
        assert_eq!(day.sends(), 0);
        day
    }
    fn tick(&mut self, by: f64) {
        self.world.clock.turn(by);
        self.source.begin_documented_look(false);
        self.world.tick(0.);
    }
    fn due(&mut self) {
        self.tick(3700.);
        for _ in 0..3 {
            if self.sends() == 0 {
                self.tick(60.)
            }
        }
    }
    fn sends(&self) -> u64 {
        self.world.sim.sends.load(SeqCst)
    }
    fn state(&self) -> String {
        self.world.state(&self.thread).0
    }
    fn once(&mut self) {
        assert_eq!(
            self.sends(),
            1,
            "{:?}, {:?}",
            self.world.state(&self.thread),
            self.reads.calls()
        );
        for _ in 0..3 {
            self.tick(65.);
        }
        assert_eq!(self.state(), "recovered");
        assert_eq!(self.world.record(&self.thread), self.key);
        assert_eq!(self.world.store.all_records().unwrap().len(), 1);
        assert_eq!(self.sends(), 1);
    }
}

#[test]
fn ordinary_day() {
    let mut d = Day::new();
    d.due();
    d.once();
    assert_eq!(d.world.engine.detection_failed, Some(false));
    assert_eq!(d.source.documented_wait(), None);
    assert!(d.reads.calls().is_empty());
}
#[test]
fn gone_history() {
    let mut d = Day::broken(&[MISSING]);
    d.due();
    d.once();
}
#[test]
fn history_column() {
    let mut d = Day::broken(&[H]);
    d.due();
    d.once();
}
#[test]
fn queue_column() {
    let mut d = Day::broken(&[Q]);
    d.due();
    d.once();
}
#[test]
fn both_columns() {
    let mut d = Day::broken(&[H, Q]);
    d.due();
    d.once();
}
#[test]
fn later_person() {
    let mut d = Day::broken(&[H]);
    d.world.codex(|db| db.complete(&d.thread, BASE + 100.));
    launch::age(&d.source.rollout_path(&d.thread).unwrap().unwrap());
    d.due();
    assert_eq!(d.sends(), 0);
    assert_eq!(d.state(), "superseded_by_user");
}
#[test]
fn queue_occupied() {
    let mut d = Day::broken(&[H, Q]);
    let q = Connection::open(d.reads.root.join(QUEUE)).unwrap();
    q.execute(
        "INSERT INTO queued_items(id,thread_id,payload_json) VALUES('other',?,'{}')",
        [&d.thread],
    )
    .unwrap();
    d.due();
    assert_eq!(d.sends(), 0);
    assert_eq!(
        d.world.store.all_records().unwrap()[0]["last_error"],
        Value::from("user_input_queued")
    );
    q.execute("DELETE FROM queued_items", []).unwrap();
    d.tick(61.);
    d.once();
}
#[test]
fn one_bad_conversation() {
    let mut d = Day::new();
    let other = d.world.new_conversation();
    d.world.codex(|db| db.fail_usage(&other, BASE + 1., RESET));
    d.tick(1.);
    assert_eq!(d.world.store.all_records().unwrap().len(), 2);
    *d.reads.bad.lock().unwrap() = other.clone();
    d.reads.move_file(HISTORY, MISSING);
    d.due();
    assert_eq!(d.sends(), 1);
    d.tick(65.);
    assert_eq!(d.state(), "turn_completed");
    d.tick(65.);
    assert_eq!(d.state(), "recovered");
    assert_ne!(d.world.state(&other).0, "recovered");
}
#[test]
fn detection_still_reports_failure() {
    let d = Day::broken(&[H]);
    assert_eq!(d.world.engine.detection_failed, Some(true));
    assert_eq!(d.world.store.all_records().unwrap().len(), 1);
    assert!(d.reads.calls().iter().all(|(id, _)| id == &d.thread));
}
#[test]
fn helper_dies() {
    fault(Fault::Dead)
}
#[test]
fn helper_late() {
    fault(Fault::Late)
}
#[test]
fn helper_half() {
    fault(Fault::Half)
}
fn fault(fault: Fault) {
    for n in 1..=7 {
        let mut d = Day::warm();
        d.reads.clear();
        *d.reads.fault.lock().unwrap() = Some((n, fault));
        d.tick(3700.);
        assert_eq!(d.sends(), 0, "fault at {n}");
        assert!(d.reads.calls().len() >= n, "unreached read {n}");
        d.tick(65.);
        d.once();
    }
}
#[test]
fn repaired_before_due() {
    let mut d = Day::broken(&[H]);
    d.reads.repair();
    d.due();
    d.once();
    assert_eq!(d.source.documented_wait(), None);
}
#[test]
fn repaired_after_send() {
    let mut d = Day::broken(&[H, Q]);
    d.due();
    d.reads.repair();
    d.once();
}

#[test]
fn only_a_sustained_history_break_can_pass_detection() {
    let mut d = Day::new();
    let looks = Arc::new(AtomicUsize::new(0));
    let count = looks.clone();
    d.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "checking_eligibility" {
            count.fetch_add(1, SeqCst);
        }
    });
    d.reads.move_file(HISTORY, MISSING);
    for _ in 0..2 {
        d.tick(3700.);
        assert_eq!(looks.load(SeqCst), 0);
        assert_eq!(d.world.engine.detection_failed, Some(true));
    }
    d.tick(61.);
    assert_eq!(looks.load(SeqCst), 1);
    assert_eq!(d.world.engine.detection_failed, Some(true));
}
#[test]
fn no_candidate_search() {
    let d = Day::broken(&[H]);
    d.reads.clear();
    let result = d
        .source
        .latest_failures(&Value::Float(BASE), &Default::default(), false, false);
    assert!(result.is_err());
    assert!(d.reads.calls().is_empty());
}
#[test]
fn refused_state_never_asks_the_reader() {
    let mut d = Day::new();
    Connection::open(d.reads.root.join("state_6.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE threads(id)")
        .unwrap();
    d.due();
    assert!(d.reads.calls().is_empty());
    assert_eq!(d.sends(), 0);
}
#[test]
fn an_unrecorded_ordinal_never_replaces_the_anchor() {
    let d = Day::broken(&[H]);
    let latest = d.source.latest(&d.thread).unwrap().unwrap();
    assert_eq!(latest["ordinal"], Value::from(900));
}
#[test]
fn ordered_work_after_our_message() {
    let mut d = Day::new();
    d.due();
    let latest = d.source.latest(&d.thread).unwrap().unwrap();
    let id = car_engine::py::text_of(&latest, "turn_id").unwrap();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    d.reads.move_file(HISTORY, MISSING);
    for _ in 0..3 {
        d.tick(31.);
    }
    let observed = d.source.turn_observation(&d.thread, id, proof).unwrap();
    assert_eq!(observed["progress"], Value::Bool(true));
}

#[test]
fn changed_completion_is_not_an_anchor() {
    let mut d = Day::broken(&[H]);
    Connection::open(d.reads.root.join(HISTORY))
        .unwrap()
        .execute(
            "UPDATE thread_turns SET completed_at=completed_at+1 WHERE thread_id=?",
            [&d.thread],
        )
        .unwrap();
    d.due();
    assert_eq!(d.sends(), 0);
    assert!(d.source.latest(&d.thread).is_err());
}

#[test]
fn receipt_position_matches_the_later_list() {
    let mut d = Day::new();
    d.due();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    let turn = car_engine::py::text_of(&row, "turn_id").unwrap();
    d.reads.move_file(HISTORY, MISSING);
    for _ in 0..3 {
        d.tick(31.);
    }
    let rows = d.source.marker_rows(&d.thread, proof).unwrap();
    let later = d
        .source
        .later_turns_after(&d.thread, &row["ordinal"], Some(turn), proof)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["first_unset"], Value::Bool(false));
    assert_eq!(rows[0]["ordinal"], later[0]["ordinal"]);
}

#[test]
fn queue_proof_is_never_a_hash_of_the_marker_alone() {
    let mut d = Day::broken(&[Q]);
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    assert_eq!(d.source.queued_rows(&d.thread, proof).unwrap().len(), 1);
    assert!(d.source.queued_fingerprints(&d.thread, proof).is_err());
}
#[test]
fn edited_away_id_cannot_prove_absence() {
    let mut d = Day::broken(&[Q]);
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    let key = car_engine::py::text_of(&row, "queue_id").unwrap();
    Connection::open(d.reads.root.join(QUEUE))
        .unwrap()
        .execute("UPDATE queued_items SET payload_json='{}'", [])
        .unwrap();
    d.tick(61.);
    assert!(d.source.queue_row(&d.thread, key, proof).is_err());
}
#[test]
fn a_client_uuid_is_not_negative_marker_proof() {
    let d = Day::broken(&[H]);
    let proof = "00000000-0000-4000-8000-ffffffffffff";
    assert!(d.source.marker_presence(&d.thread, proof).is_err());
}

impl Day {
    fn warm() -> Self {
        let mut d = Self::broken(&[H, Q]);
        let row = d.world.store.all_records().unwrap().pop().unwrap();
        let marker = car_engine::py::text_of(&row, "marker").unwrap();
        for _ in 0..3 {
            d.tick(60.);
            let _ = d.source.foreign_queued(&d.thread, marker);
        }
        d.reads.clear();
        d
    }
}
#[test]
fn final_check_reads_history_between_two_queues() {
    let mut d = Day::warm();
    d.tick(3700.);
    assert_eq!(d.sends(), 1);
    assert_eq!(
        d.reads
            .calls()
            .iter()
            .map(|x| x.1.as_str())
            .collect::<Vec<_>>(),
        [
            "history", "queue", "history", "queue", "queue", "history", "queue"
        ]
    );
    assert_eq!(d.reads.claimed.load(SeqCst), 5);
    d.once();
}

#[test]
fn repair_between_claim_and_send() {
    let mut d = Day::warm();
    let home = d.reads.clone();
    d.world.engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            home.repair()
        }
    });
    d.tick(3700.);
    assert!(!d.reads.root.join(H).exists());
    d.once();
    assert_eq!(d.source.documented_wait(), None);
}

#[test]
fn marker_before_the_failed_turn_still_blocks() {
    let mut d = Day::broken(&[H]);
    let row = d.world.store.all_records().unwrap().pop().unwrap();
    let proof = car_engine::py::text_of(&row, "marker").unwrap();
    let db = Connection::open(d.reads.root.join(HISTORY)).unwrap();
    db.execute("INSERT INTO thread_turns(thread_id,turn_id,status,started_at,completed_at,rollout_ordinal,first_user_item_id)
        VALUES(?,'10000000-0000-4000-8000-000000000123','completed',1788627000,1788627010,10,'prior')",[&d.thread]).unwrap();
    db.execute("INSERT INTO thread_items(thread_id,turn_id,item_id,rollout_ordinal,item_type,item_json)
        VALUES(?,'10000000-0000-4000-8000-000000000123','prior',1,'userMessage',?)",(&d.thread,
            format!(r#"{{"id":"prior","type":"userMessage","content":[{{"type":"text","text":"{proof}"}}]}}"#))).unwrap();
    d.due();
    assert_eq!(d.sends(), 0);
    assert_eq!(
        d.world.store.all_records().unwrap()[0]["last_error"],
        Value::from("duplicate_owner")
    );
}

#[test]
fn consent_gates_still_apply() {
    for gate in ["paused", "held", "quiet", "disabled"] {
        let mut d = Day::broken(&[H]);
        match gate {
            "paused" => d
                .world
                .store
                .set_enabled(false, d.world.clock.now())
                .unwrap(),
            "held" => assert_eq!(
                d.world
                    .store
                    .hold_waiting(
                        std::slice::from_ref(&d.key),
                        "after_sleep",
                        d.world.clock.now(),
                        "gui"
                    )
                    .unwrap(),
                1
            ),
            "quiet" => {
                for (key, value) in [("quiet_hours_start", "00:00"), ("quiet_hours_end", "23:59")] {
                    d.world
                        .engine
                        .policy_values
                        .insert(key.into(), Value::from(value));
                }
            }
            _ => d.world.engine.managed.disable_auto_resume = true,
        }
        d.due();
        assert_eq!(d.sends(), 0, "{gate}");
        assert_eq!(d.world.record(&d.thread), d.key);
    }
}

#[test]
fn no_deletion_without_original_words() {
    let mut d = Day::warm();
    d.world.sim.outcome.store(world::QUEUED, SeqCst);
    d.due();
    assert_eq!(d.sends(), 1);
    d.world
        .store
        .set_enabled(false, d.world.clock.now())
        .unwrap();
    for _ in 0..3 {
        d.tick(61.);
    }
    let db = Connection::open(d.reads.root.join(QUEUE)).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM queued_items", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(d.sends(), 1);
}

#[path = "waiting_recovery/restart.rs"]
mod restart;

#[path = "waiting_recovery/review.rs"]
mod review;

#[path = "waiting_recovery/launch.rs"]
mod launch;
