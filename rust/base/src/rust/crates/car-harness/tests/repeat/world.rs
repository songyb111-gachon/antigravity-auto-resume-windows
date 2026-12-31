//! The repeat check's scratch Codex: the three databases and the rollout files (tests/codexsim.py's `CodexHome`, the
//! same tables and the same writes), a backend that answers as `SimBackend`, and the product's Engine over them on a
//! clock the test turns. No process, no network, no real Codex; every write is in one scratch folder.
#![allow(dead_code)]

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use car_engine::{Backend, Engine, Given, LaunchGuard};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use car_policy::plug::Guarded;
use car_store::Store;
use car_watcher::join::codex::CodexSource;
use rusqlite::{Connection, params};

use crate::meter::passed;

/// Realistic unix seconds, inside the source's bounds (codexsim.BASE).
pub const BASE: f64 = 1_788_628_000.0;

/// The clock every part of one world reads.
#[derive(Clone)]
pub struct Clock(Arc<AtomicU64>);

impl Clock {
    fn at(seconds: f64) -> Clock {
        Clock(Arc::new(AtomicU64::new(seconds.to_bits())))
    }
    pub fn now(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::SeqCst))
    }
    pub fn turn(&self, seconds: f64) {
        self.0
            .store((self.now() + seconds).to_bits(), Ordering::SeqCst);
    }
}

/// The n-th identifier of a world: a UUID's shape, never a real one.
fn identifier(number: u64) -> String {
    format!("00000000-0000-4000-8000-{number:012x}")
}

/// Codex's side of a scratch home.
pub struct CodexHome {
    pub root: PathBuf,
    made: u64,
}

impl CodexHome {
    pub fn new(root: &Path) -> CodexHome {
        for folder in ["sessions", "thread-writer-locks"] {
            std::fs::create_dir_all(root.join(folder)).expect("the Codex home");
        }
        let home = CodexHome {
            root: root.to_path_buf(),
            made: 0,
        };
        home.db("state_5.sqlite")
            .execute_batch(
                "CREATE TABLE threads (id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT,
                 archived INTEGER, history_mode TEXT, name TEXT, cwd TEXT, project_id TEXT, title TEXT,
                 first_user_message TEXT, preview TEXT)",
            )
            .expect("threads");
        home.db("thread_history_1.sqlite")
            .execute_batch(
                "CREATE TABLE thread_turns (thread_id TEXT, turn_id TEXT, rollout_ordinal INTEGER, status TEXT,
                 error_json TEXT, started_at INTEGER, completed_at INTEGER, duration_ms INTEGER, first_user_item_id TEXT,
                 final_agent_item_id TEXT, rollout_byte_offset INTEGER, rollout_end_ordinal INTEGER,
                 rollout_end_byte_offset INTEGER, PRIMARY KEY (thread_id, turn_id));
                 CREATE TABLE thread_items (thread_id TEXT, turn_id TEXT, item_id TEXT, rollout_ordinal INTEGER,
                 created_at_ms INTEGER, item_json TEXT, item_type TEXT, updated_at_ordinal INTEGER,
                 PRIMARY KEY (thread_id, item_id));
                 CREATE TABLE thread_history_projection_state (thread_id TEXT PRIMARY KEY,
                 next_rollout_byte_offset INTEGER, next_rollout_ordinal INTEGER)",
            )
            .expect("history");
        home.db("queue_1.sqlite")
            .execute_batch(
                "CREATE TABLE queued_items (id TEXT PRIMARY KEY, thread_id TEXT, payload_json TEXT, queue_order INTEGER,
                 created_at_ms INTEGER, updated_at_ms INTEGER)",
            )
            .expect("queue");
        home
    }

    /// A home that has lived already, its next identifiers from `made` on.
    pub fn lived(root: &Path, made: u64) -> CodexHome {
        CodexHome {
            root: root.to_path_buf(),
            made,
        }
    }

    fn db(&self, name: &str) -> Connection {
        let db = Connection::open(self.root.join(name)).expect("a scratch Codex database");
        // Scratch files: nobody needs them after a power cut, and a repeat writes thousands of rows.
        db.execute_batch("PRAGMA synchronous=OFF").expect("pragma");
        db
    }

    pub fn new_id(&mut self) -> String {
        self.made += 1;
        identifier(self.made)
    }

    fn rollout(&self, thread: &str) -> PathBuf {
        self.root
            .join("sessions")
            .join(format!("rollout-{thread}.jsonl"))
    }

    fn append(&self, thread: &str, lines: &str) -> i64 {
        let path = self.rollout(thread);
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .expect("the rollout");
        file.write_all(lines.as_bytes()).expect("the rollout");
        file.metadata().expect("the rollout").len() as i64
    }

    fn catch_up(&self, history: &Connection, thread: &str) {
        let size = std::fs::metadata(self.rollout(thread))
            .expect("the rollout")
            .len() as i64;
        history
            .execute(
                "INSERT INTO thread_history_projection_state VALUES (?1,?2,0) ON CONFLICT(thread_id)
                 DO UPDATE SET next_rollout_byte_offset=excluded.next_rollout_byte_offset",
                params![thread, size],
            )
            .expect("projection");
    }

    pub fn add_thread(&self, thread: &str) {
        if self.rollout(thread).exists() {
            return;
        }
        self.append(
            thread,
            &format!(
                "{{\"type\": \"session_meta\", \"payload\": {{\"id\": \"{thread}\", \"originator\": \"Codex Desktop\", \
                 \"source\": \"vscode\", \"thread_source\": \"user\"}}}}\n"
            ),
        );
        self.db("state_5.sqlite")
            .execute(
                "INSERT INTO threads (id, rollout_path, source, thread_source, archived, history_mode, name, cwd)
                 VALUES (?1,?2,'vscode','user',0,'paginated',NULL,?3)",
                params![thread, self.rollout(thread).to_string_lossy(), self.root.to_string_lossy()],
            )
            .expect("thread");
        self.catch_up(&self.db("thread_history_1.sqlite"), thread);
    }

    /// The oldest turns of a conversation go, as Codex's own compaction drops them: a conversation of the check stays
    /// as long as a person's, and a repeat does not read a longer history each time.
    pub fn trim(&self, thread: &str, keep: i64) {
        self.db("thread_history_1.sqlite")
            .execute(
                "DELETE FROM thread_turns WHERE thread_id=?1 AND rollout_ordinal <=
                 (SELECT max(rollout_ordinal) FROM thread_turns WHERE thread_id=?1) - ?2",
                params![thread, keep],
            )
            .expect("trim");
    }

    /// One turn with its items (`add_turn`): `error` is its error_json, `events` the rollout lines before its end.
    #[allow(clippy::too_many_arguments)]
    fn turn(
        &mut self,
        thread: &str,
        status: &str,
        at: f64,
        error: Option<&str>,
        events: &str,
        words: &str,
        client: Option<&str>,
        progress: bool,
    ) -> String {
        self.add_thread(thread);
        let turn = self.new_id();
        let end = if events.is_empty() {
            None
        } else {
            Some(self.append(thread, &events.replace("{turn}", &turn)))
        };
        let history = self.db("thread_history_1.sqlite");
        let ordinal: i64 = history
            .query_row(
                "SELECT coalesce(max(rollout_ordinal), 0) + 1 FROM thread_turns WHERE thread_id=?1",
                params![thread],
                |row| row.get(0),
            )
            .expect("ordinal");
        let first = self.new_id();
        let quoted = serde_json::to_string(words).expect("words");
        let client = client.map_or("null".to_owned(), |id| format!("\"{id}\""));
        history
            .execute(
                "INSERT INTO thread_items (thread_id, turn_id, item_id, rollout_ordinal, item_json, item_type)
                 VALUES (?1,?2,?3,?4,?5,'userMessage')",
                params![
                    thread,
                    turn,
                    first,
                    ordinal * 2,
                    format!(
                        "{{\"type\": \"userMessage\", \"id\": \"{first}\", \"clientId\": {client}, \"content\": \
                         [{{\"type\": \"text\", \"text\": {quoted}}}]}}"
                    )
                ],
            )
            .expect("item");
        let mut last = None;
        if progress {
            let item = self.new_id();
            history
                .execute(
                    "INSERT INTO thread_items (thread_id, turn_id, item_id, rollout_ordinal, item_json, item_type)
                     VALUES (?1,?2,?3,?4,?5,'agentMessage')",
                    params![
                        thread,
                        turn,
                        item,
                        ordinal * 2 + 1,
                        format!("{{\"type\": \"agentMessage\", \"id\": \"{item}\", \"text\": \"work\"}}")
                    ],
                )
                .expect("item");
            last = (status == "completed").then_some(item);
        }
        let size = self.append(
            thread,
            &format!(
                "{{\"type\": \"event_msg\", \"payload\": {{\"type\": \"turn\", \"turn_id\": \"{turn}\"}}}}\n"
            ),
        );
        history
            .execute(
                "INSERT INTO thread_turns (thread_id, turn_id, rollout_ordinal, status, error_json, started_at,
                 completed_at, first_user_item_id, final_agent_item_id, rollout_end_byte_offset)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    thread,
                    turn,
                    ordinal,
                    status,
                    error,
                    at as i64 - 20,
                    (status != "inProgress").then_some(at as i64),
                    first,
                    last,
                    end.unwrap_or(size)
                ],
            )
            .expect("turn");
        self.catch_up(&history, thread);
        turn
    }

    /// A turn that ended at a usage limit whose window resets at `reset`.
    pub fn fail_usage(&mut self, thread: &str, at: f64, reset: f64) {
        let events = format!(
            "{{\"type\": \"event_msg\", \"payload\": {{\"type\": \"token_count\", \"rate_limits\": {{\"limit_id\": \
             \"codex\", \"primary\": {{\"used_percent\": 100, \"resets_at\": {}}}}}}}}}\n{{\"type\": \"event_msg\", \
             \"payload\": {{\"type\": \"task_complete\", \"turn_id\": \"{{turn}}\", \"error\": {{\"codex_error_info\": \
             \"usage_limit_exceeded\"}}}}}}\n",
            reset as i64
        );
        let error = "{\"codexErrorInfo\": \"usageLimitExceeded\"}";
        self.turn(
            thread,
            "failed",
            at,
            Some(error),
            &events,
            "a message from the user",
            None,
            false,
        );
    }

    pub fn fail_with(&mut self, thread: &str, at: f64, code: &str) {
        self.fail_saying(thread, at, &format!("\"{code}\""));
    }

    /// A failed turn whose `codexErrorInfo` is this JSON.
    pub fn fail_saying(&mut self, thread: &str, at: f64, info: &str) {
        let error = format!("{{\"codexErrorInfo\": {info}}}");
        self.turn(
            thread,
            "failed",
            at,
            Some(&error),
            "",
            "a message from the user",
            None,
            false,
        );
    }

    pub fn complete(&mut self, thread: &str, at: f64) {
        self.turn(
            thread,
            "completed",
            at,
            None,
            "",
            "a message from the user",
            None,
            true,
        );
    }

    pub fn archive(&self, thread: &str) {
        self.db("state_5.sqlite")
            .execute("UPDATE threads SET archived=1 WHERE id=?1", params![thread])
            .expect("archive");
    }

    fn enqueue(&mut self, thread: &str, words: &str) -> String {
        let (queue, client) = (self.new_id(), self.new_id());
        let quoted = serde_json::to_string(words).expect("words");
        self.db("queue_1.sqlite")
            .execute(
                "INSERT INTO queued_items (id, thread_id, payload_json, queue_order)
                 VALUES (?1,?2,?3,(SELECT coalesce(max(queue_order), 0) + 1 FROM queued_items))",
                params![
                    queue,
                    thread,
                    format!(
                        "{{\"UserInput\": {{\"content\": [{{\"type\": \"text\", \"text\": {quoted}}}], \"client_id\": \
                         \"{client}\"}}}}"
                    )
                ],
            )
            .expect("queue");
        queue
    }

    fn unqueue(&self, queue: &str) -> bool {
        self.db("queue_1.sqlite")
            .execute("DELETE FROM queued_items WHERE id=?1", params![queue])
            .expect("queue")
            == 1
    }

    /// The app takes the head of `thread`'s queue and runs a turn with it, which ends as `status`.
    fn dispatch(
        &mut self,
        thread: &str,
        at: f64,
        status: &str,
        worked: bool,
        joined: bool,
    ) -> bool {
        let found: Option<(String, String)> = self
            .db("queue_1.sqlite")
            .query_row(
                "SELECT id, payload_json FROM queued_items WHERE thread_id=?1 ORDER BY queue_order LIMIT 1",
                params![thread],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok();
        let Some((queue, payload)) = found else {
            return false;
        };
        self.unqueue(&queue);
        let payload: serde_json::Value = serde_json::from_str(&payload).expect("payload");
        let input = &payload["UserInput"];
        let words = input["content"][0]["text"].as_str().unwrap_or_default();
        let error = (status == "failed").then_some("{\"codexErrorInfo\": \"serverOverloaded\"}");
        let turn = self.turn(
            thread,
            status,
            at,
            error,
            "",
            words,
            input["client_id"].as_str(),
            worked,
        );
        if joined {
            let item = self.new_id();
            self.db("thread_history_1.sqlite")
                .execute(
                    "INSERT INTO thread_items (thread_id, turn_id, item_id, rollout_ordinal, item_json, item_type)
                     VALUES (?1,?2,?3,(SELECT max(rollout_ordinal) FROM thread_items WHERE thread_id=?1),?4,'userMessage')",
                    params![
                        thread,
                        turn,
                        item,
                        format!(
                            "{{\"type\": \"userMessage\", \"id\": \"{item}\", \"clientId\": null, \"content\": \
                             [{{\"type\": \"text\", \"text\": \"a message from the user\"}}]}}"
                        )
                    ],
                )
                .expect("item");
        }
        true
    }
}

/// What the next sends come to.
pub const ACCEPTED: u8 = 0;
pub const QUEUED: u8 = 1;
pub const NOT_STARTED: u8 = 2;
pub const UNKNOWN: u8 = 3;
pub const RAISED: u8 = 4;
pub const TURN_FAILS: u8 = 5;
/// The continuation's turn ends with nothing done, is stopped by the person, or goes on and never says it ended.
pub const NO_PROGRESS: u8 = 6;
pub const STOPPED: u8 = 7;
pub const RUNS_ON: u8 = 8;
/// The person's own message joins the continuation's turn before it did anything.
pub const JOINED: u8 = 9;
/// The continuation's turn does some work and then fails.
pub const FAILS_LATE: u8 = 10;

/// `SimBackend`: every conversation loaded while the app is open.
#[derive(Clone)]
pub struct Sim {
    clock: Clock,
    home: Arc<Mutex<CodexHome>>,
    /// The app's process: 0 is closed, each opening a new one.
    pub app: Arc<AtomicU64>,
    pub outcome: Arc<AtomicU8>,
    pub usage_out: Arc<AtomicU8>,
    pub sends: Arc<AtomicU64>,
    pub unloaded: Arc<Mutex<HashSet<String>>>,
}

fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(key), value);
    }
    Value::Object(map)
}

impl Sim {
    fn identity(&self) -> Value {
        let pid = self.app.load(Ordering::SeqCst) as i64;
        if pid == 0 {
            return Value::Null;
        }
        object([
            ("pid", Value::from(pid)),
            ("created", Value::from(pid * 10)),
            ("path", Value::from("app")),
            (
                "server",
                object([
                    ("pid", Value::from(pid + 1)),
                    ("created", Value::from(pid * 10 + 1)),
                    ("path", Value::from("codex")),
                ]),
            ),
        ])
    }

    pub fn home(&self) -> std::sync::MutexGuard<'_, CodexHome> {
        self.home
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Backend for Sim {
    fn app_identity(&self) -> Py<Value> {
        passed("backend.app_identity");
        Ok(self.identity())
    }

    fn loaded(&self, thread: &str, app: &Value) -> Py<Value> {
        passed("backend.loaded");
        if *app == Value::Null || *app != self.identity() {
            return Ok(Value::from("unknown"));
        }
        let away = self.unloaded.lock().expect("unloaded").contains(thread);
        Ok(Value::from(if away { "notLoaded" } else { "loaded" }))
    }

    fn usage(&self) -> Py<Value> {
        passed("backend.usage");
        let out = self.usage_out.load(Ordering::SeqCst) != 0;
        Ok(object([
            ("available", Value::Bool(!out)),
            (
                "reset_at",
                if self.usage_out.load(Ordering::SeqCst) == 1 {
                    Value::from(self.clock.now() + 1800.0)
                } else {
                    Value::Null
                },
            ),
            ("limit_type", Value::from("exposed_windows")),
            (
                "reason",
                Value::from(if out { "usage_limit_reached" } else { "ok" }),
            ),
        ]))
    }

    fn send(&self, thread: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Py<Value> {
        let mut allowed = false;
        guard.enter(&mut |permitted| {
            allowed = permitted;
            Value::Null
        })?;
        if !allowed {
            return Ok(object([
                ("outcome", Value::from("not_started")),
                ("error_code", Value::from("queue_consent_refused")),
            ]));
        }
        passed("backend.send");
        self.sends.fetch_add(1, Ordering::SeqCst);
        let refused = |outcome: &str, code: &str| {
            Ok(object([
                ("outcome", Value::from(outcome)),
                ("error_code", Value::from(code)),
            ]))
        };
        let wanted = self.outcome.load(Ordering::SeqCst);
        match wanted {
            NOT_STARTED => return refused("not_started", "queue_spawn_failed"),
            UNKNOWN => return refused("unknown", "queue_timeout"),
            RAISED => return Err("OSError"),
            _ => {}
        }
        let mut home = self.home();
        let queue = home.enqueue(thread, prompt.as_str().unwrap_or_default());
        if wanted != QUEUED {
            let status = match wanted {
                TURN_FAILS | FAILS_LATE => "failed",
                STOPPED => "interrupted",
                RUNS_ON | JOINED => "inProgress",
                _ => "completed",
            };
            home.dispatch(
                thread,
                self.clock.now(),
                status,
                matches!(wanted, ACCEPTED | FAILS_LATE),
                wanted == JOINED,
            );
        }
        Ok(object([
            ("outcome", Value::from("accepted")),
            ("queue_id", Value::from(queue.as_str())),
        ]))
    }

    fn delete_queue(&self, _thread: &str, queue: &str) -> Py<Value> {
        passed("backend.delete_queue");
        Ok(Value::Bool(self.home().unqueue(queue)))
    }
}

/// Codex's side of a world, and the clock both sides read: its files, the app, the conversations that were there.
pub struct Side {
    pub base: PathBuf,
    pub clock: Clock,
    pub sim: Sim,
    pub own: Vec<String>,
}

impl Side {
    pub fn at(base: &Path, start: f64) -> Side {
        let mut home = CodexHome::new(&base.join("codex"));
        let own: Vec<String> = (0..CONVERSATIONS).map(|_| home.new_id()).collect();
        for thread in &own {
            home.complete(thread, start - 60.0);
        }
        Side::over(base, start, home, own)
    }

    pub fn over(base: &Path, start: f64, home: CodexHome, own: Vec<String>) -> Side {
        let clock = Clock::at(start);
        Side {
            base: base.to_path_buf(),
            sim: Sim {
                clock: clock.clone(),
                home: Arc::new(Mutex::new(home)),
                app: Arc::new(AtomicU64::new(10)),
                outcome: Arc::new(AtomicU8::new(ACCEPTED)),
                usage_out: Arc::new(AtomicU8::new(0)),
                sends: Arc::new(AtomicU64::new(0)),
                unloaded: Arc::default(),
            },
            clock,
            own,
        }
    }

    pub fn codex(&self) -> PathBuf {
        self.base.join("codex")
    }

    /// The product's engine over this side, on its clock.
    pub fn engine(
        &self,
        store: &Rc<Store>,
        plug: Arc<Guarded>,
        log: car_engine::Log,
        notify: car_engine::Notify,
    ) -> Engine {
        let source = car_codex::source::LocalSource::new(
            Arc::new(car_control::host::PlatformOs),
            &self.codex().to_string_lossy(),
            None,
        )
        .unwrap_or_else(|why| panic!("the source: {}", why.class()));
        let mut set = Map::new();
        for (key, value) in [
            ("reset_grace_seconds", Value::from(60)),
            ("state_poll_seconds", Value::from(60)),
            ("conservative_poll_seconds", Value::from(900)),
            // A limit that names no reset is given up on after this long, not a week: five looks (event-limit-without-a-reset).
            ("usage_never_available_seconds", Value::from(5400)),
            ("delivery_timeout_seconds", Value::from(180)),
        ] {
            set.insert(Str::from(key), value);
        }
        let ticking = self.clock.clone();
        let given = Given {
            dispatch_lock: None,
            clock: Box::new(move || ticking.now()),
            log: Some(log),
            options: set,
            notify: Some(notify),
            language: None,
            home_lock: Some(Box::new(|| {
                passed("home_lock");
                Ok(true)
            })),
            engine_state: Some(Box::new(|| Ok(Value::from("verified")))),
            plug,
            connectivity: Some(Box::new(|| {
                passed("connectivity");
                Ok(Value::Null)
            })),
            home_key: String::new(),
            open_store: false,
            once_words: None,
            draw: Box::new(|| 0.0),
            local: Box::new(car_control::localclock::UtcClock),
            environ: Box::new(|_name| None),
            windows_languages: Box::new(Vec::new),
            os: Arc::new(car_control::host::PlatformOs),
        };
        Engine::new(
            Box::new(car_watcher::join::store::EngineStore(store.clone(), None)),
            Box::new(CodexSource(source)),
            Box::new(self.sim.clone()),
            given,
        )
    }
}

/// One engine over one scratch Codex, as the watch loop drives it.
pub struct World {
    /// Every state and category a record had after a tick, where CAR_REPEAT_SAY asks: the coverage list's evidence.
    pub met: std::collections::BTreeSet<String>,
    pub engine: Engine,
    pub store: Rc<Store>,
    pub clock: Clock,
    pub sim: Sim,
    base: PathBuf,
    /// Whether the folder goes with the world.
    owned: bool,
    conversations: Vec<String>,
    pub turn: usize,
}

impl Drop for World {
    fn drop(&mut self) {
        if self.owned {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }
}

/// How many conversations take turns at an action: a person's, not a new one for each event.
const CONVERSATIONS: usize = 4;

impl World {
    /// `plug` is the edition's: NULL, or the advanced edition's over the world's own folder.
    pub fn new(name: &str, plug: &dyn Fn(&Path, &Path, Clock) -> Arc<Guarded>) -> World {
        let base = std::env::temp_dir().join(format!("car-repeat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut world = World::at(&base, BASE, plug);
        world.owned = true;
        world
    }

    /// A world in a scratch installation somebody else made: its state is `base/home/config`, its Codex `base/codex`.
    pub fn at(
        base: &Path,
        start: f64,
        plug: &dyn Fn(&Path, &Path, Clock) -> Arc<Guarded>,
    ) -> World {
        let side = Side::at(base, start);
        let ticking = side.clock.clone();
        let store = Rc::new(
            Store::open_with(
                &side.base.join("home").join("config"),
                car_store::Options {
                    migrate: true,
                    check: true,
                    clock: Box::new(move || ticking.now()),
                    links: Arc::new(car_control::host::Probe),
                },
            )
            .unwrap_or_else(|why| panic!("the store: {}", why.message())),
        );
        store
            .set_enabled(true, start)
            .unwrap_or_else(|why| panic!("{}", why.message()));
        let plug = plug(&side.base, &side.codex(), side.clock.clone());
        let engine = side.engine(
            &store,
            plug,
            Box::new(|_thread, _event, _detail| passed("log")),
            Box::new(|_event, _payload| {
                passed("notify");
                Ok(())
            }),
        );
        World {
            met: std::collections::BTreeSet::new(),
            engine,
            store,
            clock: side.clock,
            sim: side.sim,
            base: side.base,
            owned: false,
            conversations: side.own,
            turn: 0,
        }
    }

    /// What the store's connection holds in its page cache, which car-store caps (`cap_page_cache`): no leak's number.
    pub fn cache(&self) -> Box<dyn Fn() -> i64> {
        let store = self.store.clone();
        Box::new(move || store.cache_used().unwrap_or(0))
    }

    /// The conversation whose turn it is.
    pub fn conversation(&mut self) -> String {
        self.turn += 1;
        self.conversations[self.turn % self.conversations.len()].clone()
    }

    pub fn new_conversation(&mut self) -> String {
        self.sim.home().new_id()
    }

    pub fn codex<T>(&self, act: impl FnOnce(&mut CodexHome) -> T) -> T {
        act(&mut self.sim.home())
    }

    pub fn tick(&mut self, seconds: f64) {
        self.clock.turn(seconds);
        passed("tick");
        self.engine
            .tick()
            .unwrap_or_else(|class| panic!("a tick raised {class}"));
        if std::env::var_os("CAR_REPEAT_SAY").is_some() {
            for row in self.store.all_records().unwrap_or_default() {
                let word = |key: &str| match row.get(key) {
                    Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
                    _ => String::new(),
                };
                self.met.insert(format!("failure {}", word("category")));
            }
            // Each state as the journal wrote it, so that one passed through inside a tick is there too.
            for row in self.store.events(None, None, 200).unwrap_or_default() {
                if let Some(Value::Str(state)) = row.get("to_state") {
                    self.met
                        .insert(format!("state {}", state.as_str().unwrap_or_default()));
                }
            }
        }
    }

    pub fn watch(&mut self, seconds: f64) {
        self.clock.turn(seconds);
        passed("watch");
        self.engine
            .watch()
            .unwrap_or_else(|class| panic!("a watch raised {class}"));
    }

    /// `thread`'s newest record: its state and its reason.
    pub fn state(&self, thread: &str) -> (String, String) {
        let rows = self.store.all_records().unwrap_or_default();
        let word = |row: &Map, key: &str| match row.get(key) {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        rows.iter()
            .rfind(|row| word(row, "thread_id") == thread)
            .map_or_else(Default::default, |row| {
                (word(row, "state"), word(row, "reason"))
            })
    }

    /// The id of `thread`'s newest record.
    pub fn record(&self, thread: &str) -> String {
        let rows = self.store.all_records().unwrap_or_default();
        let word = |row: &Map, key: &str| match row.get(key) {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        };
        rows.iter()
            .rfind(|row| word(row, "thread_id") == thread)
            .map(|row| word(row, "interruption_id"))
            .unwrap_or_default()
    }

    /// The app is closed: every question about it answers nothing.
    pub fn close_app(&self) {
        self.sim.app.store(0, Ordering::SeqCst);
    }

    /// The app is opened as a new process.
    pub fn open_app(&mut self) {
        self.turn += 1;
        self.sim
            .app
            .store(1000 + 4 * self.turn as u64, Ordering::SeqCst);
    }
}
