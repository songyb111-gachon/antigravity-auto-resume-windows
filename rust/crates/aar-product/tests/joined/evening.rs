//! One evening: the made-up Antigravity's folder, a clock that moves, and the base's engine over them.
use crate::app::*;
use crate::store::EngineStore;
use antigravity_io::clock::Clock;
use antigravity_io::meter::Reading;
use app_antigravity::relay::document::{REQUEST_FORMAT, RESULT_FORMAT};
use app_contract::ids::Time;
use app_contract::traits::Undo;
use car_appjoin::hands::{Answering, Did, Hands, Reply};
use car_appjoin::{Filled, Join};
use car_engine::{Engine, Given, Row};
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use car_policy::classify::clock::{LocalClock, Tm};
use car_policy::plug::Guarded;
use car_policy::settings::os::Os;
use car_store::{Options, Store};
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const RESET: f64 = EVENING + 3600.0;

pub const OTHER_RESET: f64 = RESET + 3600.0;

pub struct Moving(AtomicU64);
impl Moving {
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::SeqCst))
    }
    pub fn set(&self, at: f64) {
        self.0.store(at.to_bits(), Ordering::SeqCst);
    }
}
impl Clock for Moving {
    fn wall(&self) -> f64 {
        self.get()
    }
    fn steady(&self) -> Duration {
        Duration::from_secs_f64(self.get() - EVENING + 100_000.0)
    }
    fn sleep(&self, time: Duration) {
        self.set(self.get() + time.as_secs_f64().max(0.001));
    }
}

/// What the made-up relay does with a request.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Relay {
    Sends,
    Refuses,
    Expired,
    /// It is alive and takes nothing: the caller waits for nothing and takes the request back.
    Silent,
    /// It sends, and the turn stops at the limit once more.
    StopsAgain,
    Fails,
    Lost,
    Crash,
}

pub struct Evening {
    pub files: App,
    pub clock: Arc<Moving>,
    pub talk: RefCell<Talk>,
    pub relay: Cell<Relay>,
    pub beats: Cell<bool>,
    pub native: Cell<bool>,
    /// The engine is told no key of the folder. The shipped one always is.
    pub keyless: Cell<bool>,
    /// The relay of 0.1.4 goes on inside Antigravity until it is started again: it takes requests from the older folder.
    pub old: Cell<bool>,
    /// The words of every request the relay took.
    pub sent: RefCell<Vec<String>>,
    /// What is left of each pool's 5 hours, as `agy` would say it. None: `agy` gave nothing.
    pub other: RefCell<Option<Talk>>,
    pub requests: RefCell<Vec<String>>,
    pub left: Cell<Option<f64>>,
    pub third_left: Cell<Option<f64>>,
    pub reads: Cell<usize>,
    /// `agy` was started and has not answered yet.
    pub asked: Cell<bool>,
    /// The limit is over before its written reset: `agy` says so.
    pub lifted: Cell<bool>,
}

impl Evening {
    pub fn new(name: &str) -> Rc<Self> {
        let files = App::new(name);
        let talk = Talk::stopped(1);
        files.write(&talk);
        Rc::new(Self {
            files,
            clock: Arc::new(Moving(AtomicU64::new((EVENING + 60.0).to_bits()))),
            talk: RefCell::new(talk),
            relay: Cell::new(Relay::Sends),
            beats: Cell::new(true),
            native: Cell::new(false),
            keyless: Cell::new(false),
            old: Cell::new(false),
            sent: RefCell::default(),
            requests: RefCell::default(),
            other: RefCell::default(),
            left: Cell::new(Some(1.0)),
            third_left: Cell::new(None),
            reads: Cell::new(0),
            asked: Cell::new(false),
            lifted: Cell::new(false),
        })
    }
    fn reading(&self) -> Option<Reading> {
        let now = self.clock.get();
        self.reads.set(self.reads.get() + 1);
        if self.asked.get() {
            let why = app_antigravity::quota::QuotaReason::AgyReadingPending;
            return Some(Reading::missing(why, Time::new(now)?));
        }
        let used_up = now < RESET && !self.lifted.get();
        let left = if used_up { 0.0 } else { self.left.get()? };
        let next = iso(if used_up { RESET } else { now + 18_000.0 });
        let bucket = |id: &str, window: &str, left: f64, reset: &str| json!({"id": id, "window": window, "remaining_fraction": left, "reset_time": reset});
        let week = iso(EVENING + 5.0 * 86_400.0);
        let output = json!({"command": {"data": {"groups": [{"buckets": [
            bucket("gemini-5h", "5h", left, &next), bucket("gemini-weekly", "weekly", 0.8, &week),
            bucket("3p-5h", "5h", self.third_left.get().unwrap_or(if now < OTHER_RESET {0.0} else {1.0}), &iso(OTHER_RESET.max(now + 60.0))),
            bucket("3p-weekly", "weekly", 0.8, &week)]}]}}});
        Some(Reading::from_output(
            output.to_string().as_bytes(),
            Time::new(now)?,
        ))
    }
    /// The folder as a record names it.
    pub fn key(&self) -> String {
        let kind = app_antigravity::relay::name::HomeKind::Record;
        antigravity_io::home::key(kind, &self.files.home()).unwrap()
    }
    pub fn beat(&self) {
        if self.beats.get() {
            use app_antigravity::relay::document::{Identity, beat_document};
            let own = Identity {
                pid: 7,
                started_at: EVENING - 60.,
            };
            let mut beat = if self.native.get() {
                let now = self.clock.get();
                beat_document(
                    Identity {
                        pid: std::process::id().into(),
                        started_at: now,
                    },
                    now,
                    "1",
                )
            } else {
                beat_document(own, self.clock.get() - 1., "1")
            }
            .unwrap();
            if self.old.get() {
                beat["takes"] = json!(["record_claim", "model"]);
            }
            std::fs::write(self.files.scene.at("heartbeat.json"), beat.to_string()).unwrap();
        }
    }
    /// A message as the relay's child leaves it: the words stand in the person's place.
    pub fn arrives(&self, words: &str, error: Option<Error>) {
        let mut talk = self.talk.borrow_mut();
        self.append(&mut talk, words, error);
    }
    pub fn append(&self, talk: &mut Talk, words: &str, error: Option<Error>) {
        let from = talk.steps.len();
        talk.turn(self.clock.get(), words, error);
        self.files
            .put_steps(&self.files.steps(&talk.id), &talk.steps[from..]);
        self.files.put_lines(talk, &talk.steps[from..]);
        self.files.put_summary(&self.files.summaries(), talk);
    }

    pub fn parts(self: &Rc<Self>) -> car_appjoin::Parts {
        let held = self.clone();
        aar_product::desktop_parts(
            &self.files.home(),
            &self.files.scene.root,
            self.clock.clone(),
            // The app of this PC is not asked for: only the relay's own word says that one runs.
            || Some(Vec::new()),
            move |_, _| held.reading(),
        )
        .unwrap()
    }
}

struct Interrupted(PathBuf);
impl Answering for Interrupted {
    fn reply(self: Box<Self>, _: Duration) -> Option<Reply> {
        // Snapshot the committed claim before this process can record any
        // answer. The restarted engine sees only what was durable here.
        let restart = self.0.join("restart");
        std::fs::create_dir(&restart).unwrap();
        let db = rusqlite::Connection::open(self.0.join("state/state.sqlite")).unwrap();
        db.execute(
            "VACUUM INTO ?1",
            [restart.join("state.sqlite").to_str().unwrap()],
        )
        .unwrap();
        None
    }
}

/// The product publishes the request. Play the relay before the caller waits.
struct Played(Rc<Evening>, Box<dyn Hands>);
impl Hands for Played {
    fn act(&self, what: &Filled) -> Did {
        let did = self.1.act(what);
        let (
            Did::Done(_),
            Filled::Publish {
                file, answer_at, ..
            },
        ) = (&did, what)
        else {
            return did;
        };
        if self.0.relay.get() == Relay::Silent {
            self.0.requests.borrow_mut().push("left alone".into());
            return did;
        }
        let root = self.0.files.scene.root.join("relay");
        let raw = std::fs::read(root.join(file)).expect("the request is whole");
        let row: serde_json::Value = serde_json::from_slice(&raw).expect("a request");
        assert_eq!(row["format"], REQUEST_FORMAT);
        let claim = root
            .join("claims")
            .join(row["request_id"].as_str().unwrap());
        std::fs::File::create_new(claim).expect("taken once");
        std::fs::remove_file(root.join(file)).expect("taken");
        let words = row["text"].as_str().expect("words").to_owned();
        let id = row["conversation_id"].as_str().unwrap();
        self.0.requests.borrow_mut().push(id.to_owned());
        assert!(row.get("model").is_none());
        assert!(words.contains(product_names::MARKER));
        let outcome = match self.0.relay.get() {
            Relay::Refuses => "refused:launch",
            Relay::Expired => "expired",
            _ => "sent",
        };
        let sends = outcome == "sent";
        if sends {
            let error = match self.0.relay.get() {
                Relay::StopsAgain => Some(Error::Limit(GEMINI, self.0.clock.get() + 18_000.0)),
                Relay::Fails => Some(Error::Server(GEMINI)),
                _ => None,
            };
            if self.0.relay.get() == Relay::Crash {
                // No transcript proof yet when the watcher restarts.
            } else if id == self.0.talk.borrow().id.as_str() {
                self.0.arrives(&words, error);
            } else {
                let mut other = self.0.other.borrow_mut();
                let talk = other.as_mut().expect("a second conversation");
                assert_eq!(talk.id.as_str(), id);
                self.0.append(talk, &words, error);
            }
            self.0.sent.borrow_mut().push(words);
        }
        match self.0.relay.get() {
            Relay::Lost => {
                let Did::Done(answer) = did else {
                    unreachable!()
                };
                assert!(answer.reply(Duration::ZERO).is_none());
                return Did::Unclear("lost_after_write");
            }
            Relay::Crash => {
                return Did::Done(Box::new(Interrupted(self.0.files.scene.root.clone())));
            }
            _ => {}
        }
        let answer = json!({"format": RESULT_FORMAT, "request_id": row["request_id"],
            "outcome": outcome, "relay_identity": row["relay_identity"],
            "target_home_key": row["target_home_key"], "finished_at": self.0.clock.get() + 1.0});
        std::fs::write(root.join(answer_at), answer.to_string()).expect("an answer");
        did
    }
    fn undo(&self, undo: &Undo, wait: Duration) {
        self.1.undo(undo, wait);
    }
}

pub struct NoLinks;
impl car_store::session::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}
pub struct Noon;
impl LocalClock for Noon {
    fn localtime(&self, _: f64) -> Py<Tm> {
        Ok(Tm {
            year: 2026,
            mon: 12,
            mday: 20,
            hour: 12,
            min: 0,
            sec: 0,
            wday: 6,
        })
    }
    fn mktime(&self, _: i64, _: i64, _: i64, _: i64, _: i64, _: i64) -> Py<f64> {
        Ok(EVENING)
    }
}
pub struct Paths;
impl Os for Paths {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

pub struct Rig {
    pub evening: Rc<Evening>,
    pub engine: Engine,
    pub store: Rc<Store>,
    pub join: Rc<Join>,
    pub log: Rc<RefCell<Vec<String>>>,
}
impl Rig {
    pub fn new(evening: &Rc<Evening>) -> Self {
        Self::open(evening, "state")
    }
    pub fn open(evening: &Rc<Evening>, directory: &str) -> Self {
        Self::with_hands(evening, directory, |hands, _| {
            Box::new(Played(evening.clone(), hands))
        })
    }
    pub fn with_hands(
        evening: &Rc<Evening>,
        directory: &str,
        wrap: impl FnOnce(Box<dyn Hands>, Rc<Store>) -> Box<dyn Hands>,
    ) -> Self {
        let state: PathBuf = evening.files.scene.root.join(directory);
        std::fs::create_dir_all(&state).expect("a folder");
        let clock = evening.clock.clone();
        let options = Options {
            migrate: true,
            check: true,
            clock: Box::new(move || clock.get()),
            links: Arc::new(NoLinks),
        };
        let store = Store::open_with(&state, options);
        let store = Rc::new(
            store
                .map_err(|error| error.message().to_string())
                .expect("a store"),
        );
        store
            .set_enabled(true, EVENING - 100.0)
            .expect("switched on");
        let mut parts = evening.parts();
        parts.hands = wrap(parts.hands, store.clone());
        let (source, backend) = aar_product::joined(parts).unwrap();
        let join = source.0.clone();
        assert!(Rc::ptr_eq(&join, &backend.0));
        let log = Rc::new(RefCell::new(Vec::new()));
        let (clock, told) = (evening.clone(), log.clone());
        // The key the shipped engine has too (`maker.rs`): some of the core's rules only hold where there is one.
        let key = if evening.keyless.get() {
            String::new()
        } else {
            evening.key()
        };
        let given = Given {
            dispatch_lock: None,
            clock: Box::new(move || clock.clock.get()),
            log: Some(Box::new(move |_, event, _| {
                told.borrow_mut().push(event.to_owned())
            })),
            options: Map::new(),
            notify: Some(Box::new(|_, _| Ok(()))),
            language: Some("en".into()),
            home_lock: Some(Box::new(|| Ok(true))),
            engine_state: Some(Box::new(|| Ok(Value::from("verified")))),
            plug: Arc::new(Guarded::null()),
            connectivity: Some(Box::new(|| Ok(Value::Null))),
            home_key: key.clone(),
            open_store: false,
            once_words: None,
            draw: Box::new(|| 0.0),
            local: Box::new(Noon),
            environ: Box::new(|_| None),
            windows_languages: Box::new(Vec::new),
            os: Arc::new(Paths),
        };
        let mut engine = Engine::new(
            Box::new(EngineStore(store.clone(), None)),
            Box::new(source),
            Box::new(backend),
            given,
        );
        let clock = evening.clone();
        engine.monotonic = Box::new(move || clock.clock.get());
        engine.default_home_key = key;
        Self {
            evening: evening.clone(),
            engine,
            store,
            join,
            log,
        }
    }
    pub fn tick(&mut self) {
        self.evening.beat();
        let ticked = self.engine.tick();
        assert_eq!(ticked, Ok(()), "log: {:?}", self.log.borrow());
    }
    pub fn run(&mut self, until: f64, step: f64) {
        while self.evening.clock.get() < until {
            self.evening.clock.set(self.evening.clock.get() + step);
            self.tick();
        }
    }
    pub fn records(&self) -> Vec<Row> {
        let states: Vec<String> = car_machine::domain::states::RecordState::ALL
            .iter()
            .map(|state| state.as_str().to_owned())
            .collect();
        self.store.records_in(&states, None).expect("records")
    }
    /// The state of the only record, or how many there are.
    pub fn state(&self) -> String {
        match &self.records()[..] {
            [one] => text(one, "state"),
            all => format!("{} records", all.len()),
        }
    }
    /// The log's events, each once, in the order they came.
    pub fn told(&self) -> Vec<String> {
        let mut told: Vec<String> = Vec::new();
        for event in self.log.borrow().iter() {
            if !told.contains(event) {
                told.push(event.clone());
            }
        }
        told
    }
}
pub fn text(row: &Row, name: &str) -> String {
    match row.get(name) {
        Some(Value::Str(text)) => text.as_str().expect("text").to_owned(),
        other => format!("{other:?}"),
    }
}
