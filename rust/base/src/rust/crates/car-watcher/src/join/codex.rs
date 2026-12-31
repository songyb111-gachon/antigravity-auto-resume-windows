//! car-engine's adapters over car-codex (B17, seat a1b17): the engine reaches Codex only through the traits of its
//! seam (`car_engine::seam`'s `Source` and `Backend`), and they are implemented here, where the watcher wires the engine,
//! over car-codex's reader ([`CodexSource`] over `LocalSource`) and its `codex queue` backend ([`Transport`] over
//! `transport::Backend`). They were car-engine's `seam::Codex` and `transport::Transport` until seat a1b17 moved them
//! unchanged: car-engine depends on no crate that reads Codex.
//!
//! The backend: the engine reads it as the reference does - a method for each call, and `getattr(backend, name,
//! default)` for the attributes a later version added. car-codex's `Backend` has every one, so each answer is its own:
//! a value where Python reads a value, `None` where its attribute is still unset. Its calls take `&mut self` (they keep
//! what they last saw: the rows, the app's look, the session holder), the engine's `&self`; the backend is held behind a
//! lock - held for one call, and for a send only while it is checked and its start made ready, before the launch guard
//! (car-codex `send_shared`): never inside the guard, which is the state database's write lock, and never while its
//! receipt is waited for (REVRACE F2: a worker that waited there for the tick's App Server call held a Pause past
//! SQLite's busy time).
//!
//! P12 (AUDIT-v0628 :224): the reference's pool sends through core's own backend from a worker (`_pooled`: `sender is
//! self.backend`), so this backend hands a send that leaves the tick thread ([`Backend::worker_send`]): the same send, on
//! the shared lock, and its receipt waited for beside the others'.
//!
//! The launch guard: the reference's `send(..., launch_guard=store.submission_guard(key))` enters the guard around the
//! one `Popen` (`with launch_guard as permitted:`). The engine's [`LaunchGuard`] runs a body inside the store's write
//! lock, so the send is car-codex's `send_within`, whose scope is that guard: the process is started inside the body.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

use car_codex::source::LocalSource;
use car_codex::transport::{Backend as Codex, Raised};
use car_engine::seam::{Backend, LaunchGuard, Source, WorkerSend};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;

fn codex<T>(found: car_codex::errors::Result<T>) -> Py<T> {
    found.map_err(|error| error.class())
}

fn set(words: &[&str]) -> BTreeSet<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

/// car-codex's reader as the engine holds it (a type of this crate, so both traits may be implemented for it).
pub struct CodexSource(pub LocalSource);

impl car_scheduler::Source for CodexSource {
    fn recorded_turns(&self, rows: &mut dyn Iterator<Item = &Map>) {
        self.0.recorded_turns(rows);
    }

    fn queue_fingerprints(&self) -> bool {
        true
    }
    fn marker_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        codex(LocalSource::marker_rows(&self.0, thread_id, marker))
    }
    fn queued_rows(&self, thread_id: &str, marker: &str) -> Py<Vec<Map>> {
        codex(LocalSource::watched_queue(&self.0, thread_id, marker))
    }
    fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Py<Map> {
        codex(LocalSource::queue_row(&self.0, thread_id, queue_id, marker))
    }
    fn later_turns(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
        marker: &str,
    ) -> Py<Vec<Map>> {
        codex(LocalSource::later_turns_after(
            &self.0,
            thread_id,
            after_ordinal,
            after_turn,
            marker,
        ))
    }
    fn foreign_queued(&self, thread_id: &str, marker: &str) -> Py<i64> {
        codex(LocalSource::foreign_queued(&self.0, thread_id, marker))
    }
}

impl Source for CodexSource {
    fn launch_clear(
        &self,
        id: &str,
        proof: &str,
        marker: &str,
        valid: &mut dyn FnMut(&Map) -> bool,
        queued: &mut bool,
    ) -> bool {
        self.0.launch_clear(id, proof, marker, valid, queued) == Ok(true)
    }

    fn discard_snapshot(&self, thread: &str) {
        self.0.discard_snapshot(thread);
    }
    fn watch_rollout(&self, thread: &str) {
        self.0.watch_rollout(thread);
    }
    fn begin_last_look(&self) {
        self.0.begin_last_look();
    }
    fn begin_next_part(&self) {
        self.0.begin_next_part();
    }
    fn queue_read_only(&self) -> bool {
        self.0.queue_read_only()
    }

    fn deferred_watch(&self) -> Option<bool> {
        self.0.deferred_watch()
    }

    fn documented_service(&self) -> (Option<String>, bool) {
        self.0.documented_service()
    }
    fn page_limit(&self, thread: &str) -> Option<&'static str> {
        self.0.page_limit(thread)
    }

    fn history_fallback(&self) -> bool {
        self.0.history_fallback()
    }

    fn latest(&self, thread_id: &str) -> Py<Option<Map>> {
        codex(LocalSource::latest(&self.0, thread_id))
    }
    fn gone(&self, thread_id: &str) -> Option<bool> {
        LocalSource::gone(&self.0, thread_id).ok()
    }
    fn progress(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
    ) -> Py<Map> {
        codex(LocalSource::progress_after(
            &self.0,
            thread_id,
            after_ordinal,
            after_turn,
        ))
    }
    fn latest_failures(
        &self,
        since: f64,
        needs_you: &[&str],
        admissible: bool,
        shapes: bool,
    ) -> Py<Vec<Map>> {
        codex(LocalSource::latest_failures(
            &self.0,
            &Value::Float(since),
            &set(needs_you),
            admissible,
            shapes,
        ))
    }
    fn passed_over(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map> {
        codex(LocalSource::passed_over(
            &self.0,
            &Value::Float(since),
            &Value::Float(before),
            false,
            known,
            None,
            None,
        ))
    }
    fn passed_over_remembered(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map> {
        codex(LocalSource::watch_skips(
            &self.0,
            &Value::Float(since),
            &Value::Float(before),
            known,
        ))
    }
    fn reset_hint(&self, thread_id: &str, turn_id: &str) -> Py<Map> {
        codex(LocalSource::reset_hint(&self.0, thread_id, turn_id))
    }
    fn failure_snapshot(&self, thread_id: &str, turn_id: &str) -> Py<Map> {
        codex(LocalSource::failure_snapshot(&self.0, thread_id, turn_id))
    }
    fn corroborates(&self) -> bool {
        true
    }
    fn turn_markers(&self, thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>> {
        codex(LocalSource::turn_markers(
            &self.0, thread_id, turn_id, markers,
        ))
    }
    fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Py<Option<bool>> {
        codex(LocalSource::turn_progress(&self.0, thread_id, turn_id))
    }
    fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Py<Map> {
        codex(LocalSource::turn_observation(
            &self.0, thread_id, turn_id, marker,
        ))
    }
    fn marker_presence(&self, thread_id: &str, marker: &str) -> Py<Map> {
        codex(LocalSource::marker_presence(&self.0, thread_id, marker))
    }
    fn projections<'a>(&'a self, ids: &'a [String]) -> car_engine::Projections<'a> {
        Box::new(self.0.projections(ids).map(codex))
    }
    fn projection(&self, thread_id: &str) -> Py<Map> {
        codex(LocalSource::projection(&self.0, thread_id))
    }
    fn project_key(&self, thread_id: &str) -> Py<Option<String>> {
        codex(LocalSource::project_key(&self.0, thread_id))
    }
    fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map> {
        codex(LocalSource::task_facts(
            &self.0,
            thread_id,
            fingerprint,
            tokens,
        ))
    }
    fn stalled_turns(&self, since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>> {
        codex(LocalSource::stalled_turns(
            &self.0,
            &Value::Float(since),
            &Value::Float(quiet_seconds),
            &Value::Float(now),
        ))
    }
    fn activity(&self, threads: &[String], now: f64, booted: &Value) -> Py<Map> {
        codex(LocalSource::activity(
            &self.0,
            threads,
            &Value::Float(now),
            &Value::Float(3600.0),
            booted,
        ))
    }
    fn newer_than_engine(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        engine_version: &Value,
    ) -> Py<bool> {
        codex(LocalSource::newer_than_engine(
            &self.0,
            thread_id,
            kinds,
            engine_version,
        ))
    }
    fn taken(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        widened: &BTreeSet<String>,
    ) -> Py<bool> {
        codex(LocalSource::taken(&self.0, thread_id, kinds, Some(widened)))
    }
    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>) {
        self.0.session_kinds = kinds.clone();
        self.0.widened = widened.clone();
    }
    fn detect(&self, row: &Value) -> Py<Option<Map>> {
        car_codex::payload::detect(row)
    }
    fn admissible(&self, row: &Value) -> Py<Option<Map>> {
        car_codex::payload::admissible(row)
    }
    fn needing(&self, row: &Value, kinds: &[&str]) -> Py<Option<Map>> {
        car_codex::payload::needing(row, kinds)
    }
}

/// car-codex's backend as the engine holds it: shared with the sends its P12 workers make.
pub struct Transport(pub Arc<Mutex<Codex>>);

impl Transport {
    pub fn new(backend: Codex) -> Transport {
        Transport(Arc::new(Mutex::new(backend)))
    }

    /// The backend again, as it was left; None while a worker's send still holds it.
    pub fn into_inner(self) -> Option<Codex> {
        Arc::try_unwrap(self.0).ok().map(|held| {
            held.into_inner()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        })
    }

    fn held(&self) -> MutexGuard<'_, Codex> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn word(found: Option<&str>) -> Value {
    found.map_or(Value::Null, Value::from)
}

/// `{method: (code, sequence)}`, as `_note` keeps it on the backend; None before the helper met anything (the
/// attribute is set by the first note).
fn results(kept: &[(String, (String, u64))]) -> Value {
    if kept.is_empty() {
        return Value::Null;
    }
    let mut map = Map::with_capacity(kept.len());
    for (method, (code, sequence)) in kept {
        map.insert(
            Str::from(method.as_str()),
            Value::Array(vec![Value::from(code.as_str()), Value::from(*sequence)]),
        );
    }
    Value::Object(map)
}

impl Backend for Transport {
    fn usage_image(&self) -> Option<car_engine::seam::UsageImage> {
        // Consent can hold the store lock here. Contention cannot grant permission.
        self.0
            .try_lock()
            .ok()?
            .usage_image()
            .map(car_engine::seam::UsageImage::File)
    }

    fn queue_ready(&self) -> bool {
        self.held().queue_ready()
    }

    fn app_identity(&self) -> Py<Value> {
        self.held()
            .recovery_identity(None)
            .map_err(|error| error.class())
    }

    fn seek_writer(&self, thread_id: &str) -> Py<()> {
        self.held().seek_writer(thread_id);
        Ok(())
    }

    fn app_for_thread(&self, thread_id: &str) -> Py<Value> {
        self.held()
            .recovery_identity(Some(thread_id))
            .map_err(|error| error.class())
    }

    fn app_with_writer(&self, thread_id: &str) -> Py<(Value, bool)> {
        self.held()
            .app_with_writer(Some(thread_id))
            .map_err(|error| error.class())
    }

    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value> {
        self.held()
            .loaded(thread_id, app_identity)
            .map(Value::from)
            .map_err(|error| error.class())
    }

    fn usage(&self) -> Py<Value> {
        self.held()
            .usage()
            .map(Value::Object)
            .map_err(|error| error.class())
    }

    fn send(&self, thread_id: &str, prompt: &Str, launch_guard: &dyn LaunchGuard) -> Py<Value> {
        shared_send(&self.0, thread_id, prompt, launch_guard)
    }

    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value> {
        self.held()
            .delete_queue(thread_id, queue_id)
            .map(Value::Bool)
            .map_err(|error| error.class())
    }

    fn app_look(&self) -> Value {
        word(self.held().app_look)
    }

    fn app_unmatched_reason(&self) -> Value {
        Value::from(self.held().app_unmatched_reason())
    }

    fn protocol_results(&self) -> Value {
        results(&self.held().protocol_results)
    }

    fn session_holder(&self) -> Value {
        let backend = self.held();
        let Some((pid, created)) = &backend.session_holder else {
            return Value::Null;
        };
        let mut identity = vec![pid.clone(), created.clone()];
        // The very inventory checked by session_kind. Keep the SDK version
        // beside the identity through the second check under the lock.
        if let Some(version) = backend.rows().into_iter().flatten().find_map(|row| {
            let Value::Object(row) = row else { return None };
            if row.get("pid")? != pid {
                return None;
            }
            let Value::Str(path) = row.get("path")? else {
                return None;
            };
            car_codex::pairing::agent_host_version(backend.system.as_ref(), path.as_str()?)
        }) {
            identity.push(Value::from(version));
        }
        Value::Array(identity)
    }

    fn engine_version(&self) -> Value {
        word(self.held().engine_version.as_deref())
    }

    fn holder(&self, thread_id: &str) -> Option<Py<Value>> {
        Some(
            self.held()
                .holder(thread_id)
                .map(Value::from)
                .map_err(|error| error.class()),
        )
    }

    fn worker_send(&self) -> Option<WorkerSend> {
        let backend = Arc::clone(&self.0);
        Some(Arc::new(
            move |thread_id: &str, prompt: &Str, guard: &dyn LaunchGuard| {
                shared_send(&backend, thread_id, prompt, guard)
            },
        ))
    }
}

/// `backend.send(thread_id, prompt, launch_guard=...)`: the process started inside the guard's body, the backend held
/// for the checks and the start's making ready only, before the guard.
fn shared_send(
    backend: &Mutex<Codex>,
    thread_id: &str,
    prompt: &Str,
    launch_guard: &dyn LaunchGuard,
) -> Py<Value> {
    let mut scope = |body: &mut dyn FnMut(bool)| -> Result<(), Raised> {
        // send_shared has dropped the transport mutex, so the guard can safely ask it again.
        car_codex::pairing::forget_inventory();
        if !launch_guard.prepared() {
            body(false);
            return Ok(());
        }
        launch_guard
            .enter(&mut |permitted| {
                body(permitted);
                Value::Bool(permitted)
            })
            .map(|_| ())
            .map_err(|_| Raised)
    };
    let answer = Codex::send_shared(backend, thread_id, &Value::Str(prompt.clone()), &mut scope);
    Ok(Value::Object(answer))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use car_codex::errors::Result;
    use car_codex::system::System;

    use super::*;

    /// A machine with nothing on it: no process, no engine. Nothing here starts a process.
    #[derive(Debug)]
    struct Empty;

    impl System for Empty {
        fn env(&self, _name: &str) -> Option<String> {
            None
        }
        fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
            Ok(Vec::new())
        }
        fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
            Ok(Vec::new())
        }
        fn process_identity(&self, _pid: &Value) -> Result<Value> {
            Ok(Value::Null)
        }
        fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
            Err(None)
        }
        fn own_pid(&self) -> i64 {
            1
        }
        fn monotonic(&self) -> f64 {
            0.0
        }
        fn resolve(&self, text: &str) -> Option<String> {
            Some(text.to_owned())
        }
        fn restart_manager_available(&self) -> bool {
            false
        }

        fn package_roots(&self, _family: &str) -> car_codex::errors::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }

    struct Counted(std::cell::Cell<u32>);

    impl LaunchGuard for Counted {
        fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
            self.0.set(self.0.get() + 1);
            Ok(body(true))
        }
    }

    fn transport() -> Transport {
        Transport::new(Codex::new(
            Arc::new(Empty),
            r"C:\nowhere\codex-home",
            r"C:\nowhere\codex.exe",
            false,
            "0.0.0",
        ))
    }

    /// The attributes `getattr` reads are None before anything set them, and the reason word is the property's.
    #[test]
    fn the_attributes_read_as_getattr_reads_them() {
        let backend = transport();
        assert_eq!(backend.app_look(), Value::Null);
        assert_eq!(backend.session_holder(), Value::Null);
        assert_eq!(backend.protocol_results(), Value::Null);
        assert_eq!(backend.engine_version(), Value::Null);
        assert_eq!(
            backend.app_unmatched_reason(),
            Value::from("app_server_unmatched")
        );
        backend.held().app_look = Some("unmatched");
        backend.held().session_holder = Some((Value::from(7), Value::from(1.5)));
        backend.held().protocol_results = vec![("initialize".into(), ("ok".into(), 3))];
        assert_eq!(backend.app_look(), Value::from("unmatched"));
        assert_eq!(
            backend.session_holder(),
            Value::Array(vec![Value::from(7), Value::from(1.5)])
        );
        let Value::Object(kept) = &backend.protocol_results() else {
            panic!("a dict of the helper's answers");
        };
        assert_eq!(
            kept.get("initialize"),
            Some(&Value::Array(vec![Value::from("ok"), Value::from(3)]))
        );
    }

    /// P12 (AUDIT-v0628 :224): the real transport hands a send that leaves the tick thread, as the reference's pool
    /// sends through core's own backend; it answers as `send` does, on another thread, and a refused one there never
    /// enters its guard either. While a worker's send is held the backend cannot be taken back.
    #[test]
    fn the_transport_hands_its_send_to_a_worker() {
        let backend = transport();
        let send = backend.worker_send().expect("a send a worker can make");
        let answer = std::thread::spawn(move || {
            let guard = Counted(std::cell::Cell::new(0));
            let answer = send("not-a-uuid", &Str::from("go on"), &guard).unwrap();
            (answer, guard.0.get())
        })
        .join()
        .unwrap();
        let Value::Object(map) = &answer.0 else {
            panic!("a dict");
        };
        assert_eq!(
            map.get("error_code"),
            Some(&Value::from("queue_preflight_failed"))
        );
        assert_eq!(answer.1, 0);
        let held = backend.worker_send();
        assert!(
            backend.into_inner().is_none(),
            "a worker's send still holds it"
        );
        drop(held);
        assert!(transport().into_inner().is_some());
    }

    /// A send its checks refuse never enters the launch guard, as the reference's preflight returns before `with`.
    #[test]
    fn a_refused_send_never_enters_the_guard() {
        let backend = transport();
        let guard = Counted(std::cell::Cell::new(0));
        let answer = backend
            .send("not-a-uuid", &Str::from("go on"), &guard)
            .unwrap();
        let Value::Object(answer) = &answer else {
            panic!("a dict");
        };
        assert_eq!(answer.get("outcome"), Some(&Value::from("not_started")));
        assert_eq!(
            answer.get("error_code"),
            Some(&Value::from("queue_preflight_failed"))
        );
        assert_eq!(guard.0.get(), 0);
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use car_codex::system::PolicyOs;
    use car_store::session::connect;
    use std::{fs, path::PathBuf};

    struct Home(PathBuf);
    impl Drop for Home {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn ordered_readings_match_individual_checks_across_chunks() {
        let path =
            std::env::temp_dir().join(format!("car-v0629-r6-projections-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let home = Home(path);
        let sessions = home.0.join("sessions");
        fs::create_dir(&sessions).unwrap();
        let state = connect(&home.0.join("state_5.sqlite")).unwrap();
        let history = connect(&home.0.join("thread_history_1.sqlite")).unwrap();
        state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path TEXT,source TEXT,thread_source TEXT,archived INTEGER,history_mode TEXT); BEGIN").unwrap();
        history.execute_batch("CREATE TABLE thread_turns(thread_id TEXT,turn_id TEXT,status TEXT,error_json TEXT,started_at INTEGER,completed_at INTEGER,rollout_ordinal INTEGER,first_user_item_id TEXT);
            CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json);
            CREATE TABLE thread_history_projection_state(thread_id TEXT PRIMARY KEY,next_rollout_byte_offset); BEGIN").unwrap();
        let mut ids = Vec::new();
        for i in 1..=130 {
            let id = format!("0a1b2c3d-0001-7000-8000-{i:012x}");
            let file = sessions.join(format!("rollout-{id}.jsonl"));
            let line = format!(
                "{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\",\"originator\":\"Codex Desktop\",\"source\":\"vscode\",\"thread_source\":\"user\"}}}}\n"
            );
            fs::write(&file, &line).unwrap();
            state
                .execute(
                    "INSERT INTO threads VALUES(?,?,'vscode','user',?,'paginated')",
                    (&id, file.to_str().unwrap(), i % 13 == 0),
                )
                .unwrap();
            let offset = if i % 7 == 0 { 0 } else { line.len() as i64 };
            history
                .execute(
                    "INSERT INTO thread_history_projection_state VALUES(?,?)",
                    (&id, offset),
                )
                .unwrap();
            ids.push(id);
        }
        state.execute_batch("COMMIT").unwrap();
        history.execute_batch("COMMIT").unwrap();
        let reader = CodexSource(
            LocalSource::new(Arc::new(PolicyOs), home.0.to_str().unwrap(), None).unwrap(),
        );
        ids[62] = "invalid".into();
        ids[64] = ids[0].clone();
        for n in [0, 1, 2, 65, 130] {
            let scalar: Vec<_> = ids[..n].iter().map(|id| reader.projection(id)).collect();
            assert_eq!(reader.projections(&ids[..n]).collect::<Vec<_>>(), scalar);
        }
        assert_eq!(
            reader.projection(&ids[0]).unwrap().get("fresh"),
            Some(&Value::Bool(true))
        );
        assert_eq!(
            reader.projection(&ids[6]).unwrap().get("fresh"),
            Some(&Value::Bool(false))
        );

        // A change after taking the first answer must be visible in the next.
        let mut batch = reader.projections(&ids[..2]);
        assert_eq!(batch.next(), Some(reader.projection(&ids[0])));
        let file = sessions.join(format!("rollout-{}.jsonl", ids[1]));
        fs::write(file, "x".repeat(1024)).unwrap();
        let changed = reader.projection(&ids[1]).unwrap();
        assert_eq!(changed.get("fresh"), Some(&Value::Bool(false)));
        assert_eq!(batch.next(), Some(Ok(changed)));
    }
}

impl Transport {
    /// The last inventory only. A stale unpaired look cannot by itself
    /// keep the empty-queue warning alive after the app is closed.
    pub(super) fn recent_unmatched(&self) -> Option<&'static str> {
        let backend = self.held();
        let age = backend.system.monotonic() - backend.app_looked_at?;
        (backend.app_look == Some("unmatched")
            && (0.0..=2. * car_engine::impossible::LOOK_EVERY_SECONDS).contains(&age))
        .then(|| backend.app_unmatched_reason())
    }
}
