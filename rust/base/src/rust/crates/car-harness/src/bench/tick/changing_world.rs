//! One real engine tick with a deterministic external change after one projection or failure read.
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use car_engine::Source;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use car_store::Store;
use car_watcher::join::codex::CodexSource;

use crate::object;

const SPLIT: &str = "0a1b2c3d-0000-7000-8000-00000000000a";

fn err(why: impl std::fmt::Display) -> String {
    why.to_string()
}

fn field(row: &Map, name: &str) -> Value {
    row.get(name).cloned().unwrap_or(Value::Null)
}

fn answer<T>(result: &Py<T>, convert: impl FnOnce(&T) -> Value) -> Value {
    match result {
        Ok(value) => convert(value),
        Err(class) => object([("raised", Value::from(*class))]),
    }
}

pub(super) struct World {
    writers: super::Writers,
    action: String,
    root: PathBuf,
    store: Rc<Store>,
    clock: f64,
    first: String,
    second: String,
    projections: Cell<usize>,
    applied: Cell<bool>,
    trace: RefCell<Vec<Value>>,
    failure: RefCell<Option<String>>,
    events_before: usize,
}

impl World {
    pub(super) fn new(
        action: &str,
        root: &Path,
        store: Rc<Store>,
        clock: f64,
        threads: &std::collections::HashSet<String>,
        writers: super::Writers,
    ) -> Result<Rc<Self>, String> {
        let mut threads: Vec<_> = threads.iter().cloned().collect();
        threads.sort();
        if threads.len() != 2 {
            return Err("changing-world fixture needs exactly two conversations".into());
        }
        let events_before = store.events(None, None, 500).map_err(err)?.len();
        Ok(Rc::new(Self {
            writers,
            action: action.to_owned(),
            root: root.to_owned(),
            store,
            clock,
            first: threads.remove(0),
            second: threads.remove(0),
            projections: Cell::new(0),
            applied: Cell::new(false),
            trace: RefCell::new(Vec::new()),
            failure: RefCell::new(None),
            events_before,
        }))
    }

    fn push(&self, values: Vec<Value>) {
        self.trace.borrow_mut().push(Value::Array(values));
    }

    pub(super) fn log(&self, thread: Option<&str>, event: &str) {
        self.push(vec![
            Value::from("log"),
            thread.map_or(Value::Null, Value::from),
            Value::from(event),
        ]);
    }

    fn mutate(&self) -> Result<(), String> {
        let home = self.root.join("codex-home");
        let history = home.join("thread_history_1.sqlite");
        let state = home.join("state_5.sqlite");
        let second = self.second.as_str();
        let rollout = home
            .join("sessions")
            .join(format!("rollout-{second}.jsonl"));
        let action = self
            .action
            .strip_suffix("-after-failures")
            .unwrap_or(&self.action);
        match action {
            "generation" | "replacement" => {
                let next = home.join(if self.action == "generation" {
                    "thread_history_2.sqlite"
                } else {
                    "replacement.sqlite"
                });
                self.writers.checkpoint(&history)?;
                std::fs::copy(&history, &next).map_err(err)?;
                let db = self.writers.connection(&next)?;
                db.execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=-1 WHERE thread_id=?", [second]).map_err(err)?;
                db.execute(
                    "UPDATE thread_turns SET status='completed' WHERE thread_id=?",
                    [second],
                )
                .map_err(err)?;
                drop(db);
                if self.action == "replacement" {
                    self.writers.close(&history);
                    self.writers.close(&next);
                    std::fs::rename(&history, home.join("replaced.sqlite")).map_err(err)?;
                    std::fs::rename(&next, &history).map_err(err)?;
                    self.writers.hold(&history)?;
                }
            }
            "column" | "table" => {
                let db = self.writers.connection(&history)?;
                let sql = if self.action == "column" {
                    "ALTER TABLE thread_turns DROP COLUMN error_json"
                } else {
                    "DROP TABLE thread_history_projection_state"
                };
                db.execute_batch(sql).map_err(err)?;
            }
            "split" => {
                let split = rollout.with_file_name(format!("rollout-{second}_{SPLIT}.jsonl"));
                std::fs::copy(&rollout, &split).map_err(err)?;
                let db = self.writers.connection(&state)?;
                db.execute(
                    "UPDATE threads SET rollout_path=? WHERE id=?",
                    [split.to_string_lossy().as_ref(), second],
                )
                .map_err(err)?;
                drop(db);
                let db = self.writers.connection(&history)?;
                for table in [
                    "thread_turns",
                    "thread_items",
                    "thread_history_projection_state",
                ] {
                    db.execute(
                        &format!("UPDATE {table} SET thread_id=? WHERE thread_id=?"),
                        [SPLIT, second],
                    )
                    .map_err(err)?;
                }
            }
            "owner" => {
                let other = home
                    .join("sessions")
                    .join(format!("rollout-{}.jsonl", self.first));
                let db = self.writers.connection(&state)?;
                db.execute(
                    "UPDATE threads SET rollout_path=? WHERE id=?",
                    [other.to_string_lossy().as_ref(), second],
                )
                .map_err(err)?;
            }
            "growth" => {
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(rollout)
                    .map_err(err)?
                    .write_all(b"{}\n")
                    .map_err(err)?;
            }
            "pause" => self.store.set_enabled(false, self.clock).map_err(err)?,
            "retry" | "retry-usage" | "cancel" => {
                let row = self
                    .store
                    .all_records()
                    .map_err(err)?
                    .into_iter()
                    .find(|r| field(r, "thread_id") == Value::from(second))
                    .ok_or("second record missing")?;
                let id = field(&row, "interruption_id");
                let Value::Str(id) = &id else {
                    return Err("missing interruption ID".into());
                };
                let id = id.as_str().ok_or("invalid interruption ID")?;
                if action != "cancel" {
                    let (accepted, why) = self
                        .store
                        .request_retry_now(id, self.clock, "gui")
                        .map_err(err)?;
                    self.push(vec![
                        Value::from("retry-answer"),
                        Value::Bool(accepted),
                        why,
                    ]);
                    if action == "retry-usage" {
                        let asked = self
                            .store
                            .ask_usage_check(id, self.clock, car_store::schedule::USAGE_BY_RETRY)
                            .map_err(err)?;
                        self.push(vec![Value::from("usage-asked"), Value::Bool(asked)]);
                    }
                } else {
                    let answer = self
                        .store
                        .cancel_interruption(id, self.clock, "gui")
                        .map_err(err)?;
                    self.push(vec![
                        Value::from("cancel-answer"),
                        Value::Bool(answer.is_some()),
                    ]);
                }
            }
            other => return Err(format!("unknown changing-world action {other}")),
        }
        Ok(())
    }

    fn change_once(&self) {
        if !self.applied.replace(true) {
            self.push(vec![
                Value::from("change"),
                Value::from(self.action.as_str()),
            ]);
            if let Err(error) = self.mutate() {
                *self.failure.borrow_mut() = Some(error);
            }
        }
    }

    fn projection(&self, thread: &str, result: &Py<Map>) {
        self.push(vec![
            Value::from("projection"),
            Value::from(thread),
            answer(result, |m| Value::Object(m.clone())),
        ]);
        let observed = self.projections.get();
        self.projections.set(observed + 1);
        if observed == 0 {
            if thread != self.first {
                *self.failure.borrow_mut() =
                    Some("first projection was not the first thread".into());
                return;
            }
            if !self.action.ends_with("-after-failures") {
                self.change_once();
            }
        } else if observed == 1 && thread != self.second {
            *self.failure.borrow_mut() = Some("second projection was not the second thread".into());
        }
    }

    pub(super) fn finish(&self, calls: u64, sends: u64) -> Result<Value, String> {
        if let Some(error) = self.failure.borrow_mut().take() {
            return Err(error);
        }
        if self.projections.get() < 2 {
            return Err("changing world did not reach both projections".into());
        }
        if !self.applied.get() {
            return Err("changing world did not reach its mutation boundary".into());
        }
        let mut records = self.store.all_records().map_err(err)?;
        records.sort_by_key(|row| {
            car_machine::json::to_string(
                &field(row, "thread_id"),
                &car_machine::json::Options::wire(),
            )
            .unwrap_or_default()
        });
        let select = |row: &Map, names: &[&str]| {
            Value::Array(names.iter().map(|name| field(row, name)).collect())
        };
        let rows = records
            .iter()
            .map(|r| {
                select(
                    r,
                    &[
                        "thread_id",
                        "state",
                        "last_error",
                        "cancel_requested",
                        "next_retry_at",
                        "retry_now_count",
                        "usage_probe_at",
                        "attempt_count",
                    ],
                )
            })
            .collect();
        let events = self
            .store
            .events(None, None, 500)
            .map_err(err)?
            .iter()
            .skip(self.events_before)
            .map(|r| {
                select(
                    r,
                    &[
                        "interruption_id",
                        "code",
                        "from_state",
                        "to_state",
                        "reason",
                        "actor",
                    ],
                )
            })
            .collect();
        let enabled = field(&self.store.settings().map_err(err)?, "enabled");
        Ok(object([
            ("trace", Value::Array(self.trace.borrow().clone())),
            ("records", Value::Array(rows)),
            ("events", Value::Array(events)),
            ("enabled", enabled),
            ("calls", Value::from(calls as i64)),
            ("sends", Value::from(sends as i64)),
        ]))
    }
}

pub(super) struct ChangingSource(pub CodexSource, pub Rc<World>);

macro_rules! forward {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) -> $result:ty;)+) => {
        $(fn $name(&self, $($arg: $ty),*) -> $result { self.0.$name($($arg),*) })+
    };
}

impl car_scheduler::Source for ChangingSource {
    forward! {
        fn marker_rows(thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queued_rows(thread_id: &str, marker: &str) -> Py<Vec<Map>>;
        fn queue_row(thread_id: &str, queue_id: &str, marker: &str) -> Py<Map>;
        fn later_turns(thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>, marker: &str) -> Py<Vec<Map>>;
        fn foreign_queued(thread_id: &str, marker: &str) -> Py<i64>;
    }
}

impl Source for ChangingSource {
    forward! {
        fn latest(thread_id: &str) -> Py<Option<Map>>;
        fn gone(thread_id: &str) -> Option<bool>;
        fn progress(thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>) -> Py<Map>;
        fn passed_over(since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map>;
        fn passed_over_remembered(since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map>;
        fn reset_hint(thread_id: &str, turn_id: &str) -> Py<Map>;
        fn failure_snapshot(thread_id: &str, turn_id: &str) -> Py<Map>;
        fn turn_markers(thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>>;
        fn turn_progress(thread_id: &str, turn_id: &str) -> Py<Option<bool>>;
        fn turn_observation(thread_id: &str, turn_id: &str, marker: &str) -> Py<Map>;
        fn marker_presence(thread_id: &str, marker: &str) -> Py<Map>;
        fn project_key(thread_id: &str) -> Py<Option<String>>;
        fn task_facts(thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map>;
        fn stalled_turns(since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>>;
        fn activity(threads: &[String], now: f64, booted: &Value) -> Py<Map>;
        fn newer_than_engine(thread_id: &str, kinds: &BTreeSet<String>, engine_version: &Value) -> Py<bool>;
        fn taken(thread_id: &str, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) -> Py<bool>;
        fn detect(row: &Value) -> Py<Option<Map>>;
        fn admissible(row: &Value) -> Py<Option<Map>>;
        fn needing(row: &Value, kinds: &[&str]) -> Py<Option<Map>>;
    }

    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) {
        self.0.set_kinds(kinds, widened);
    }
    fn corroborates(&self) -> bool {
        self.0.corroborates()
    }
    fn projections<'a>(&'a self, ids: &'a [String]) -> car_engine::Projections<'a> {
        Box::new(
            ids.iter()
                .zip(self.0.projections(ids))
                .map(move |(id, result)| {
                    self.1.projection(id, &result);
                    result
                }),
        )
    }
    fn projection(&self, thread: &str) -> Py<Map> {
        let result = self.0.projection(thread);
        self.1.projection(thread, &result);
        result
    }
    fn latest_failures(
        &self,
        since: f64,
        needs_you: &[&str],
        admissible: bool,
        shapes: bool,
    ) -> Py<Vec<Map>> {
        let result = self.0.latest_failures(since, needs_you, admissible, shapes);
        self.1.push(vec![
            Value::from("latest_failures"),
            answer(&result, |rows| {
                Value::Array(
                    rows.iter()
                        .map(|r| {
                            Value::Array(vec![
                                field(r, "thread_id"),
                                field(r, "turn_id"),
                                field(r, "ordinal"),
                            ])
                        })
                        .collect(),
                )
            }),
        ]);
        if self.1.action.ends_with("-after-failures") {
            self.1.change_once();
        }
        result
    }
}
