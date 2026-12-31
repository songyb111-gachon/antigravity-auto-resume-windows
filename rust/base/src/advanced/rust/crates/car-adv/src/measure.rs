//! Seat S7.4: `measure.py` - the measurement harness: what the maintainer runs by hand to find whether a capability can
//! work on the Codex in force, one content-free record per run ([`crate::evidence`]).
//!
//! Nothing here runs unless a person asks for it, and every external effect is a seam the caller hands in: the
//! session factory, the launcher, the engine's CLI, the Desktop's IPC look, the named hands, the clock and the random
//! ids. A seat proves it only over the tests' fakes (the maintainer's Q2 (a)); no seat ever runs it for real.
//!
//! The Python exceptions a probe lets out are [`Raised`]: what `probe()` turns into a verdict (an `AdapterError`, an
//! `EvidenceUnavailable`, a `SessionRefused`) and what `run()` lets out (anything else, by class).
//!
//! Ported here (the diffs hold each to the tag): `Context` and its hands, `probe`, `run`, `complete`,
//! `_threads_valid`, `_versions`, `_iso`, `_completed_status`, `_await_turn`, `_await_taken`, `_goal_status` and the
//! probes named in [`ported`]. The others answer [`Raised::Unported`] (GROUNDWORK, seat S7.4: what each waits for).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_machine::domain::ids::is_uuid;
use car_machine::json::{Map, Str, Value};
use car_machine::pytext::py_str;

use crate::codex::protocol::methods_for;
use crate::codex::session::SessionError;
use crate::evidence::{self, Envelope, Fault};
use crate::vocabulary::{Measurement, Verdict};

#[path = "measure_accounts.rs"]
mod accounts;
#[path = "measure_held.rs"]
mod held;
#[path = "measure_history.rs"]
mod history;
#[path = "measure_looks.rs"]
mod looks;
#[path = "measure_route.rs"]
mod route;
#[path = "measure_scratch.rs"]
mod scratch;
#[path = "measure_stage4.rs"]
mod stage4;
#[path = "measure_usage.rs"]
mod usage;

// ------------------------------------------------------------------------------------------------ the raised
/// A Python exception out of a probe or a seam, by what the reference does with it.
#[derive(Clone, Debug, PartialEq)]
pub enum Raised {
    /// `AdapterError` and its subclasses: `class` is the class's name, `method` the attribute a `RefusedByCodex`
    /// carries (`hasattr(exc, "method")`), `code` its `code`.
    Adapter {
        class: String,
        method: Option<String>,
        code: Value,
    },
    /// `EvidenceUnavailable(reason)`.
    Unavailable(&'static str),
    /// `SessionRefused`.
    Refused,
    /// `EvidenceError` (evidence.build/write) or another error class out of them.
    Evidence(Fault),
    /// Any other exception, by class: it leaves `run()`.
    Other(String),
    /// A probe this seat has not ported (GROUNDWORK, seat S7.4).
    Unported(Measurement),
}

impl Raised {
    pub fn class(&self) -> String {
        match self {
            Raised::Adapter { class, .. } => class.clone(),
            Raised::Unavailable(_) => "EvidenceUnavailable".into(),
            Raised::Refused => "SessionRefused".into(),
            Raised::Evidence(fault) => fault.class().into(),
            Raised::Other(class) => class.clone(),
            Raised::Unported(_) => "NotPorted".into(),
        }
    }

    fn is_adapter(&self) -> bool {
        matches!(self, Raised::Adapter { .. })
    }

    /// `except (AdapterError, SessionRefused, OSError)` (MAL's read).
    fn is_read_failure(&self) -> bool {
        match self {
            Raised::Adapter { .. } | Raised::Refused => true,
            Raised::Other(class) => matches!(
                class.as_str(),
                "OSError" | "FileNotFoundError" | "PermissionError" | "TimeoutError"
            ),
            _ => false,
        }
    }
}

/// A read of Codex's databases that did not answer, as the reference raises it: `TurnsUnavailable` (what
/// `except TurnsUnavailable` catches) or the class it lets out.
impl From<crate::codex::turns::Failure> for Raised {
    fn from(failure: crate::codex::turns::Failure) -> Self {
        match failure {
            crate::codex::turns::Failure::Unavailable(_) => {
                Raised::Other("TurnsUnavailable".into())
            }
            crate::codex::turns::Failure::Raised(class) => Raised::Other(class.into()),
        }
    }
}

impl From<SessionError> for Raised {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::Refused => Raised::Refused,
            SessionError::Adapter(code) => Raised::Adapter {
                class: "AdapterError".into(),
                method: None,
                code: Value::Str(Str::new(code)),
            },
            SessionError::ByCodex { method, code } => Raised::Adapter {
                class: "RefusedByCodex".into(),
                method: Some(method),
                code: code.map_or(Value::Null, Value::from),
            },
            SessionError::Raised(class) => Raised::Other(class.into()),
        }
    }
}

pub type Res<T> = Result<T, Raised>;

// ------------------------------------------------------------------------------------------------ the seams
/// A one-turn session as a probe uses it (`codex/protocol.Session` or a test's fake).
pub trait MeasureSession {
    /// `__enter__`.
    fn enter(&mut self) -> Res<()>;
    fn call(&mut self, method: &str, params: Option<Value>) -> Res<Value>;
    fn drain_events(&mut self) -> Vec<Value>;
    fn declined_count(&mut self) -> Value;
    /// `__exit__`: never raises.
    fn exit(&mut self);
}

impl MeasureSession for crate::codex::session::Session {
    fn enter(&mut self) -> Res<()> {
        crate::codex::session::Channel::enter(self).map_err(Raised::from)
    }
    fn call(&mut self, method: &str, params: Option<Value>) -> Res<Value> {
        crate::codex::session::Channel::call(self, method, params).map_err(Raised::from)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        crate::codex::session::Channel::drain_events(self)
    }
    fn declined_count(&mut self) -> Value {
        Value::from(crate::codex::session::Session::declined_count(self))
    }
    fn exit(&mut self) {
        crate::codex::session::Channel::exit(self);
    }
}

/// `session_factory(measurement[, home=...][, config=...])`. `takes_home` / `takes_config` answer what
/// `inspect.signature(factory).parameters` holds.
pub trait SessionFactory {
    fn open(
        &mut self,
        measurement: Measurement,
        home: Option<&Path>,
        config: Option<Vec<(String, String)>>,
    ) -> Res<Box<dyn MeasureSession>>;
    fn takes_home(&self) -> bool;
    fn takes_config(&self) -> bool;
    /// The same factory as one other threads may call at once (MQP's adds, each on a thread of its own, as the
    /// reference's `threading.Thread`s call `ctx.open()`). None: this factory cannot be shared, and MQP opens each
    /// add's session in turn on the caller's thread (only for a caller that hands in such a factory; the diff's is
    /// shared, and S7.3d's live one must be).
    fn shared(&mut self) -> Option<SharedOpen> {
        None
    }
}

/// `ctx.open()` callable from any thread (see [`SessionFactory::shared`]).
pub type SharedOpen =
    std::sync::Arc<dyn Fn(Measurement) -> Res<Box<dyn MeasureSession + Send>> + Send + Sync>;

/// The run's clock and random ids: `time.time`, `time.monotonic`, `time.sleep`, `uuid.uuid4`.
pub trait World {
    fn time(&mut self) -> f64;
    fn monotonic(&mut self) -> f64;
    fn sleep(&mut self, seconds: f64);
    fn uuid4(&mut self) -> String;
    /// `run(clock=...)`'s and `complete(clock=...)`'s clock, which only the record's `recorded_at` reads: `time.time`
    /// (this world's) unless a caller hands another. A test seam of the advanced proxy (advserve `ops_proxy4b2`, a
    /// test's `clock` beside its patched `time`); the product hands none.
    fn clock(&mut self) -> f64 {
        self.time()
    }
    /// A private helper of the reference module that a test replaced (`patch.object(measure, "_look", ...)`):
    /// Some(what the replacement answered, or its raise), None where the helper is car-adv's own. `arguments` are the
    /// reference's, `ctx` as None. A test seam of the advanced proxy (advserve `ops_proxy4b3`); the product's world
    /// answers None for every helper.
    fn patched(&self, helper: &str, arguments: &[Value]) -> Option<Res<Value>> {
        let _ = (helper, arguments);
        None
    }
}

/// The system's clock and ids (the product's; never a diff's).
pub struct SystemWorld;

impl World for SystemWorld {
    fn time(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64())
    }
    fn monotonic(&mut self) -> f64 {
        use std::sync::OnceLock;
        static START: OnceLock<std::time::Instant> = OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_secs_f64()
    }
    fn sleep(&mut self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }
    fn uuid4(&mut self) -> String {
        let mut bytes = [0u8; 16];
        if car_platform::random::fill(&mut bytes).is_err() {
            return "00000000-0000-4000-8000-000000000000".into();
        }
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        )
    }
}

/// A named hand (`open_link`, `power`, `wake_after`, `scratch_cli`, `anchor_request`, `stop_hook`, `steer_ipc`,
/// `m4_hook_note`, ...): called with the reference's arguments as values.
pub type Hand = Box<dyn FnMut(&[Value]) -> Res<Value>>;
/// `cli(arguments)` / `ipc()` / `launcher()`.
pub type Cli = Box<dyn FnMut(&[String]) -> Res<Value>>;
pub type Look = Box<dyn FnMut() -> Res<Value>>;

/// `backend.app_identity()`: what core's pairing says of the running Codex app (None where it is not running).
pub type AppIdentity = std::rc::Rc<dyn Fn() -> Res<Value>>;
/// `backend.loaded(thread, identity)`: core's loaded check, a word (`loaded`, ...).
pub type Loaded = std::rc::Rc<dyn Fn(&str, &Value) -> Res<Value>>;
/// `windows.resource_users(path)`: the Restart Manager's holders of a file, `[{"pid", "created"}, ...]`.
pub type ResourceUsers = Box<dyn FnMut(&Path) -> Res<Vec<Value>>>;
/// `pairing.session_kind(pairing.inventory(), user, codex_exe)`: whether the one holder is another Codex session.
/// `user` is the one holder, `codex_exe` the backend's (None: the attribute is not there, the reference's
/// AttributeError once `pairing.inventory()` has been read).
pub type HolderKind = Box<dyn FnMut(&Value, Option<&Value>) -> Res<bool>>;
/// The `codex_restart(home, read)` hand (MALR): `read()` is the probe's fresh account read, `{"present": ...}`, and
/// what it raises reaches the hand as the reference's would.
pub type RestartHand = Box<dyn FnMut(Option<&Path>, &mut dyn FnMut() -> Res<Value>) -> Res<Value>>;

/// The backend as a measurement reads it: `engine_version`, `codex_home` (`getattr(..., None)`) and
/// `app_identity()` (None: the backend has no such method, an AttributeError where the reference calls it).
#[derive(Clone)]
pub struct BackendView {
    pub engine_version: Value,
    pub codex_home: Option<PathBuf>,
    pub app_identity: Option<AppIdentity>,
    /// `backend.loaded`; None where the backend has none (an AttributeError the reference catches).
    pub loaded: Option<Loaded>,
    /// `backend.codex_exe` (None: the attribute is not there).
    pub codex_exe: Option<Value>,
}

impl std::fmt::Debug for BackendView {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackendView")
            .field("engine_version", &self.engine_version)
            .field("codex_home", &self.codex_home)
            .field("app_identity", &self.app_identity.is_some())
            .field("loaded", &self.loaded.is_some())
            .field("codex_exe", &self.codex_exe)
            .finish()
    }
}

impl Default for BackendView {
    fn default() -> BackendView {
        BackendView {
            engine_version: Value::Null,
            codex_home: None,
            app_identity: None,
            loaded: None,
            codex_exe: None,
        }
    }
}

/// The module's timing constants, which the tests patch (`_M6_TURN_SECONDS`, ...): the reference's values by default.
#[derive(Clone, Debug)]
pub struct Timing {
    pub m2b_queue: f64,
    pub m2b_poll: f64,
    pub m6_turn: f64,
    pub m6_interrupt: f64,
    pub m6_poll: f64,
    pub mu_spacing: f64,
    pub m4_turn: f64,
    pub m4_note: f64,
    pub mc1_queue: f64,
    pub mc1_start: f64,
    pub mc2: f64,
    pub mc2_poll: f64,
    pub mqp_add: f64,
    pub mqg_settle: f64,
    pub mqo_open: f64,
    pub mqo_find: f64,
    pub mopen: f64,
    pub mopen_poll: f64,
    pub mal: f64,
    pub mal_poll: f64,
    pub msteer_look: f64,
    pub msteer_poll: f64,
    pub manchor_gap: f64,
    /// m2b-try (v0.6.27 beta, seat GF5): core's pace between two deletes of a take-back (`watch.rs`, 10 s) and the
    /// delivery window it waits before the ordinary continuation (`delivery_timeout_seconds`, 300 s).
    pub m2b_try_delete_gap: f64,
    pub m2b_try_settle: f64,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            m2b_queue: 60.0,
            m2b_poll: 1.0,
            m6_turn: 180.0,
            m6_interrupt: 15.0,
            m6_poll: 0.25,
            mu_spacing: 60.0,
            m4_turn: 120.0,
            m4_note: 15.0,
            mc1_queue: 60.0,
            mc1_start: 10.0,
            mc2: 300.0,
            mc2_poll: 0.25,
            mqp_add: 60.0,
            mqg_settle: 120.0,
            mqo_open: 300.0,
            mqo_find: 30.0,
            mopen: 30.0,
            mopen_poll: 0.3,
            mal: 600.0,
            mal_poll: 2.0,
            msteer_look: 10.0,
            msteer_poll: 0.5,
            manchor_gap: 20.0,
            m2b_try_delete_gap: 10.0,
            m2b_try_settle: 300.0,
        }
    }
}

/// What `run` is handed besides the measurement (its keyword arguments).
#[derive(Default)]
pub struct Seams {
    pub session_factory: Option<Box<dyn SessionFactory>>,
    pub launcher: Option<Look>,
    pub backend: Option<BackendView>,
    pub cli: Option<Cli>,
    pub ipc: Option<Look>,
    pub hands: BTreeMap<String, Hand>,
    /// `codex_restart` (MALR), the one hand handed a callable.
    pub restart: Option<RestartHand>,
    /// What reads Codex's files (car-codex's `PolicyOs` where none is given).
    pub os: Option<crate::codex::turns::SharedOs>,
    /// `windows.resource_users` (car-platform's Restart Manager where none is given).
    pub resource_users: Option<ResourceUsers>,
    /// `pairing.session_kind(pairing.inventory(), ...)` (car-codex's over car-platform where none is given).
    pub holder_kind: Option<HolderKind>,
    /// MQR (v0.6.27 beta.3, seat nu11p): what makes core's own Backend for the probe - the one whose App Server send and
    /// `delete_queue` it drives (the probe sets the second route and the forced route itself). None where the run has
    /// none: `mqr` raises `EvidenceUnavailable`.
    pub route: Option<RouteMaker>,
}

/// MQR's maker of core's own Backend (the engine, home and system the installation drives).
pub type RouteMaker = Box<dyn FnMut() -> Res<car_codex::transport::Backend>>;

// ------------------------------------------------------------------------------------------------ the context
pub const SAMPLE_THREAD: &str = "00000000-0000-7000-8000-000000000000";
pub const SAMPLE_CLIENT_ID: &str = "00000000-0000-7000-8000-000000000001";
pub const SAMPLE_M2B_CLIENT_ID: &str = "00000000-0000-7000-8000-000000000002";
/// m2b-try's two items (v0.6.27 beta): the try's, and the ordinary continuation's after a confirmed take-back.
pub const SAMPLE_M2B_TRY_CLIENT_ID: &str = "00000000-0000-7000-8000-000000000003";
pub const SAMPLE_ORDINARY_CLIENT_ID: &str = "00000000-0000-7000-8000-000000000004";
/// MQR's R4 conversation (v0.6.27 beta.3, seat nu11p): a well-formed id no conversation has (a version 7 id of time zero).
pub const MQR_ABSENT_THREAD: &str = "00000000-0000-7000-8000-0000000000fe";
pub const M2B_PROMPT: &str = "Reply with the single word: ok.";
pub const M6_PROMPT: &str = "Run the harmless command `whoami` and report what it prints. If running it is not approved, say so and stop.";
pub const MQP_MOST: usize = 4;

/// `Context`: what one measurement is run with.
pub struct Context<'w> {
    pub measurement: Measurement,
    pub seams: &'w mut Seams,
    pub versions: Map,
    pub thread_given: bool,
    pub probe_threads: Vec<String>,
    pub probe_thread: String,
    pub may_spend: bool,
    pub world: &'w mut dyn World,
    pub timing: Timing,
    /// Where this run's records are written (`run(directory=)`), read by MQR for the steps it carries.
    pub directory: Option<PathBuf>,
}

impl Context<'_> {
    /// `ctx.open()`.
    fn open(&mut self) -> Res<Box<dyn MeasureSession>> {
        let methods = methods_for(self.measurement);
        if methods
            .iter()
            .all(|method| *method == "initialize" || *method == "initialized")
        {
            return Err(Raised::Unavailable("this measurement opens no session"));
        }
        let Some(factory) = self.seams.session_factory.as_mut() else {
            return Err(Raised::Unavailable("no session was provided"));
        };
        factory.open(self.measurement, None, None)
    }

    /// `with ctx.open() as session: body(session)`: `__exit__` runs however the body ends; a failed `__enter__`
    /// runs none.
    fn with_session<T>(
        &mut self,
        body: impl FnOnce(&mut Self, &mut dyn MeasureSession) -> Res<T>,
    ) -> Res<T> {
        let mut session = self.open()?;
        session.enter()?;
        let answer = body(self, session.as_mut());
        session.exit();
        answer
    }

    /// `ctx.given(observed)`.
    fn given(&self, mut observed: Map) -> Map {
        observed.insert(Str::new("thread_given"), Value::Bool(self.thread_given));
        observed
    }

    fn thread_value(&self) -> Value {
        Value::Str(Str::new(&self.probe_thread))
    }

    /// `ctx.cli_help(arguments)`.
    pub fn cli_help(&mut self, arguments: &[&str]) -> Option<String> {
        let cli = self.seams.cli.as_mut()?;
        let arguments: Vec<String> = arguments.iter().map(|each| (*each).to_owned()).collect();
        match cli(&arguments) {
            Ok(found @ Value::Str(_)) => Some(py_str(&found)),
            _ => None,
        }
    }

    /// `ctx._hand(name, *arguments)`: None where there is no hand or it raised.
    pub fn hand(&mut self, name: &str, arguments: &[Value]) -> Option<Value> {
        let hand = self.seams.hands.get_mut(name)?;
        hand(arguments).ok()
    }

    /// `ctx.ipc_look()`.
    pub fn ipc_look(&mut self) -> Map {
        let Some(ipc) = self.seams.ipc.as_mut() else {
            return Map::new();
        };
        ipc()
            .ok()
            .and_then(|v| v.into_object().ok())
            .unwrap_or_default()
    }
}

// ------------------------------------------------------------------------------------------------ helpers
fn key(name: &str) -> Str {
    Str::new(name)
}

fn text(value: &str) -> Value {
    Value::Str(Str::new(value))
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(key(name), value);
    }
    Value::Object(map)
}

fn observed(pairs: Vec<(&str, Value)>) -> Map {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(key(name), value);
    }
    map
}

/// `value.get(name) if isinstance(value, dict) else None`.
pub fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(&key(name)),
        _ => None,
    }
}

fn is_dict(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

fn is_str_eq(value: Option<&Value>, wanted: &str) -> bool {
    matches!(value, Some(Value::Str(found)) if found.as_bytes() == wanted.as_bytes())
}

fn as_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::Str(found)) => Some(py_str(&Value::Str(found.clone()))),
        _ => None,
    }
}

/// A probe's answer: (verdict, observed, note).
pub type Found = (Verdict, Map, Option<String>);

fn blocked(note: &str, observed: Map) -> Res<Found> {
    Ok((Verdict::Blocked, observed, Some(note.to_owned())))
}

/// `codex.values._turn_status`: the engine's closed word, `other` for anything else.
fn core_status(status: &str) -> &'static str {
    match status {
        "completed" => "completed",
        "failed" => "failed",
        "inProgress" => "inProgress",
        "interrupted" => "interrupted",
        _ => "other",
    }
}

/// `_completed_status(events, thread, turn_id)`.
pub fn completed_status(events: &[Value], thread: &str, turn_id: Option<&str>) -> Option<String> {
    completed_status_value(events, thread, turn_id.map(text).as_ref())
}

/// `_completed_status` with a turn id of any kind (MB2 follows whatever `turn.id` it was answered), compared as
/// Python's `!=` compares.
fn completed_status_value(
    events: &[Value],
    thread: &str,
    turn_id: Option<&Value>,
) -> Option<String> {
    for event in events {
        if !is_dict(event) || !is_str_eq(get(event, "method"), "turn/completed") {
            continue;
        }
        let Some(params) = get(event, "params").filter(|each| is_dict(each)) else {
            continue;
        };
        if !is_str_eq(get(params, "threadId"), thread) {
            continue;
        }
        let Some(turn) = get(params, "turn").filter(|each| is_dict(each)) else {
            continue;
        };
        if let Some(wanted) = turn_id
            && !get(turn, "id").is_some_and(|found| car_machine::pyval::eq(found, wanted))
            && !(get(turn, "id").is_none() && matches!(wanted, Value::Null))
        {
            continue;
        }
        return Some(match as_text(get(turn, "status")) {
            Some(status) => core_status(&status).to_owned(),
            None => "other".to_owned(),
        });
    }
    None
}

/// `_goal_status(result)`.
pub fn goal_status(result: &Value) -> Option<String> {
    let goal = get(result, "goal")?;
    as_text(get(goal, "status"))
}

/// The audit's F21 (2026-12-01): which goal the probe's conversation has, as Codex's goals database holds it - the
/// read-only source the production goal route reads (`codex::goals`), compared and never stored: the id is never
/// written to the record nor logged. None where it cannot be read (no Codex home, no database, no goal, a shape this
/// does not know). M2b's `goal_active_after` holds only where this read the same id before the set and after the
/// queue was followed (a replaced goal reads `active` too); GF5's `m2b-try` reuses it.
pub fn goal_identity(ctx: &Context<'_>) -> Option<String> {
    let home = ctx.home_text()?;
    let goals = crate::codex::goals::Goals::new(&home, ctx.os()).ok()?;
    Some(goals.read(&ctx.thread_value()).ok()??.goal_id)
}

/// `_await_taken(session, thread, client_id, seconds)` on the probe's conversation.
fn await_taken(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    client_id: &str,
    seconds: f64,
) -> Res<bool> {
    let thread = ctx.probe_thread.clone();
    await_taken_on(ctx, session, &thread, client_id, seconds)
}

/// `_await_taken(session, thread, client_id, seconds)`.
fn await_taken_on(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    thread: &str,
    client_id: &str,
    seconds: f64,
) -> Res<bool> {
    let deadline = ctx.world.monotonic() + seconds;
    loop {
        let listed = match session.call(
            "thread/queue/list",
            Some(object(vec![("threadId", text(thread))])),
        ) {
            Ok(listed) => listed,
            Err(raised) if raised.is_adapter() => return Ok(false),
            Err(raised) => return Err(raised),
        };
        if let Some(Value::Array(items)) = get(&listed, "data") {
            let waiting = items.iter().any(|item| {
                is_dict(item) && is_str_eq(get(item, "clientUserMessageId"), client_id)
            });
            if !waiting {
                return Ok(true);
            }
        }
        if ctx.world.monotonic() >= deadline {
            return Ok(false);
        }
        let poll = ctx.timing.m2b_poll;
        ctx.world.sleep(poll);
    }
}

/// `_await_turn(session, thread, turn_id, seconds, seen)`.
fn await_turn(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    turn_id: Option<&str>,
    seconds: f64,
    seen: Option<&mut Vec<Value>>,
) -> Option<String> {
    await_turn_value(ctx, session, turn_id.map(text).as_ref(), seconds, seen)
}

/// `_await_turn` with a turn id of any kind.
fn await_turn_value(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    turn_id: Option<&Value>,
    seconds: f64,
    mut seen: Option<&mut Vec<Value>>,
) -> Option<String> {
    let deadline = ctx.world.monotonic() + seconds;
    loop {
        let events = session.drain_events();
        if let Some(seen) = seen.as_deref_mut() {
            seen.extend(events.iter().cloned());
        }
        if let Some(status) = completed_status_value(&events, &ctx.probe_thread, turn_id) {
            return Some(status);
        }
        if ctx.world.monotonic() >= deadline {
            return None;
        }
        let poll = ctx.timing.m6_poll;
        ctx.world.sleep(poll);
    }
}

/// `turn.get("id") if isinstance(turn, dict) and isinstance(turn.get("id"), str) else None` of a turn/start answer.
fn started_turn_id(started: &Value) -> Option<String> {
    let turn = get(started, "turn")?;
    as_text(get(turn, "id"))
}

// ------------------------------------------------------------------------------------------------ the probes
fn m1(ctx: &mut Context<'_>) -> Res<Found> {
    let (loaded, queued) = ctx.with_session(|ctx, session| {
        let loaded = session.call("thread/loaded/list", None)?;
        let queued = session.call(
            "thread/queue/list",
            Some(object(vec![("threadId", ctx.thread_value())])),
        )?;
        Ok((loaded, queued))
    })?;
    blocked(
        "open the notLoaded thread in the Desktop and confirm the queued item is delivered, then set the verdict",
        observed(vec![
            ("loaded_listed", Value::Bool(is_dict(&loaded))),
            ("queue_listed", Value::Bool(is_dict(&queued))),
        ]),
    )
}

fn m2(ctx: &mut Context<'_>) -> Res<Found> {
    let (before, after) = ctx.with_session(|ctx, session| {
        let thread = || object(vec![("threadId", ctx.thread_value())]);
        let before = session.call("thread/goal/get", Some(thread()))?;
        session.call(
            "thread/goal/set",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("objective", Value::Null),
                ("status", text("active")),
            ])),
        )?;
        let after = session.call("thread/goal/get", Some(thread()))?;
        Ok((before, after))
    })?;
    blocked(
        "confirm the Desktop continued the goal at its next idle, then set the verdict",
        observed(vec![
            ("goal_read", Value::Bool(is_dict(&before))),
            ("goal_set", Value::Bool(is_dict(&after))),
        ]),
    )
}

fn m2b(ctx: &mut Context<'_>) -> Res<Found> {
    ctx.with_session(|ctx, session| {
        let thread = |ctx: &Context<'_>| object(vec![("threadId", ctx.thread_value())]);
        let before = goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?);
        if before.is_none() {
            return blocked(
                "give the throwaway conversation a goal, pause it, keep the conversation open in the Desktop, then run m2b again",
                observed(vec![("goal_found", Value::Bool(false))]),
            );
        }
        let identity = goal_identity(ctx);
        session.call(
            "thread/goal/set",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("status", text("active")),
            ])),
        )?;
        let set_active = goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?);
        let active = |found: &Option<String>| Value::Bool(found.as_deref() == Some("active"));
        // The audit's F22 (seat fixb): nothing is queued where the set did not leave the goal active - as the recovery
        // does (goal.py's send adds only after the goal reads back ACTIVE); the reference queued the turn anyway.
        if set_active.as_deref() != Some("active") {
            return blocked(
                "the goal did not read back active after it was set, so no turn was queued; check the throwaway conversation's goal in the Codex app, then run m2b again",
                observed(vec![
                    ("goal_found", Value::Bool(true)),
                    ("goal_was_active", active(&before)),
                    ("goal_set_active", Value::Bool(false)),
                ]),
            );
        }
        let added = session.call(
            "thread/queue/add",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("clientUserMessageId", text(SAMPLE_M2B_CLIENT_ID)),
                (
                    "input",
                    Value::Array(vec![object(vec![
                        ("type", text("text")),
                        ("text", text(M2B_PROMPT)),
                    ])]),
                ),
            ])),
        )?;
        let seconds = ctx.timing.m2b_queue;
        let taken = await_taken(ctx, session, SAMPLE_M2B_CLIENT_ID, seconds)?;
        let after = goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?);
        // F21: the goal that reads active after is the one that was there before (never a replaced one).
        let same_goal = identity.is_some() && goal_identity(ctx) == identity;
        blocked(
            "watch the conversation: confirm the queued turn ran and the goal stayed active and carried on after it, then set the verdict",
            observed(vec![
                ("goal_found", Value::Bool(true)),
                ("goal_was_active", active(&before)),
                ("goal_set_active", active(&set_active)),
                ("queue_add_accepted", Value::Bool(is_dict(&added))),
                ("queued_turn_taken", Value::Bool(taken)),
                ("goal_active_after", Value::Bool(same_goal && after.as_deref() == Some("active"))),
            ]),
        )
    })
}

fn m3(ctx: &mut Context<'_>) -> Res<Found> {
    let (added, listed) = ctx.with_session(|ctx, session| {
        let added = session.call(
            "thread/queue/add",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("clientUserMessageId", text(SAMPLE_CLIENT_ID)),
                ("input", Value::Array(vec![])),
            ])),
        )?;
        let listed = session.call(
            "thread/queue/list",
            Some(object(vec![("threadId", ctx.thread_value())])),
        )?;
        Ok((added, listed))
    })?;
    let seen = observed(vec![
        ("queue_add_accepted", Value::Bool(is_dict(&added))),
        ("correlatable", Value::Bool(is_dict(&listed))),
    ]);
    if is_dict(&added) && is_dict(&listed) {
        Ok((Verdict::Pass, seen, None))
    } else {
        Ok((
            Verdict::Fail,
            seen,
            Some("the empty queue add was not accepted or not listed".into()),
        ))
    }
}

/// M5, M7, MH, MA, MQ, MT: one call, one boolean, blocked with the person's step.
fn one_call(
    ctx: &mut Context<'_>,
    method: &str,
    params: fn(&Context<'_>) -> Option<Value>,
    field: &str,
    note: &str,
) -> Res<Found> {
    let answer = ctx.with_session(|ctx, session| session.call(method, params(ctx)))?;
    blocked(note, observed(vec![(field, Value::Bool(is_dict(&answer)))]))
}

fn m5(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "thread/queue/list",
        |ctx| Some(object(vec![("threadId", ctx.thread_value())])),
        "queue_listed",
        "with a TUI server and an IDE server each holding a thread, confirm each dispatches a codex queue item, then set the verdict",
    )
}

fn m7(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "thread/queue/add",
        |ctx| {
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("clientUserMessageId", text(SAMPLE_CLIENT_ID)),
                (
                    "input",
                    Value::Array(vec![object(vec![
                        ("type", text("text")),
                        ("text", text("/compact")),
                    ])]),
                ),
            ]))
        },
        "queue_add_accepted",
        "confirm the queued '/compact' was delivered as plain text, not run as a command, then set the verdict",
    )
}

fn mh(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "thread/loaded/list",
        |_| None,
        "second_home_reached",
        "point the Desktop at a second CODEX_HOME and confirm it runs there, then set the verdict",
    )
}

fn ma(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "account/read",
        |_| Some(Value::Object(Map::new())),
        "account_read",
        "sign out and back in in the app, then confirm the running app picked it up and set the verdict",
    )
}

fn mq(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "thread/loaded/list",
        |_| None,
        "loaded_listed",
        "send one short message to each of two to four throwaway conversations at once, confirm each receipt is matched and each marker is in its own history once, then set the verdict",
    )
}

fn mt(ctx: &mut Context<'_>) -> Res<Found> {
    one_call(
        ctx,
        "thread/loaded/list",
        |_| None,
        "loaded_listed",
        "queue one short message while a turn runs in a throwaway conversation, confirm it was delivered once after that turn ended, then set the verdict",
    )
}

fn m6(ctx: &mut Context<'_>) -> Res<Found> {
    let (declined, ended, unsubscribed, status) = ctx.with_session(|ctx, session| {
        session.call(
            "thread/resume",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                ("excludeTurns", Value::Bool(true)),
            ])),
        )?;
        let started = session.call(
            "turn/start",
            Some(object(vec![
                ("threadId", ctx.thread_value()),
                (
                    "input",
                    Value::Array(vec![object(vec![
                        ("type", text("text")),
                        ("text", text(M6_PROMPT)),
                    ])]),
                ),
                ("approvalPolicy", text("untrusted")),
                ("approvalsReviewer", text("user")),
                (
                    "sandboxPolicy",
                    object(vec![
                        ("type", text("readOnly")),
                        ("networkAccess", Value::Bool(false)),
                    ]),
                ),
            ])),
        )?;
        let turn_id = started_turn_id(&started);
        let seconds = ctx.timing.m6_turn;
        let mut status = await_turn(ctx, session, turn_id.as_deref(), seconds, None);
        let ended = status.is_some();
        if let (false, Some(turn)) = (ended, turn_id.as_deref()) {
            match session.call(
                "turn/interrupt",
                Some(object(vec![
                    ("threadId", ctx.thread_value()),
                    ("turnId", text(turn)),
                ])),
            ) {
                Ok(_) => {
                    let seconds = ctx.timing.m6_interrupt;
                    status = await_turn(ctx, session, Some(turn), seconds, None);
                }
                Err(raised) if raised.is_adapter() => {}
                Err(raised) => return Err(raised),
            }
        }
        let unsubscribed = match session.call(
            "thread/unsubscribe",
            Some(object(vec![("threadId", ctx.thread_value())])),
        ) {
            Ok(_) => true,
            Err(raised) if raised.is_adapter() => false,
            Err(raised) => return Err(raised),
        };
        Ok((session.declined_count(), ended, unsubscribed, status))
    })?;
    let mut seen = observed(vec![
        ("approvals_declined", declined),
        ("turn_ended_by_itself", Value::Bool(ended)),
        ("unsubscribed", Value::Bool(unsubscribed)),
    ]);
    if let Some(status) = status {
        seen.insert(key("turn_status"), text(&status));
    }
    blocked(
        "confirm no window or prompt appeared and the headless turn behaved as expected with its approvals declined, then set the verdict",
        seen,
    )
}

fn mw(ctx: &mut Context<'_>) -> Res<Found> {
    let Some(launcher) = ctx.seams.launcher.as_mut() else {
        return blocked(
            "wire the WMI launcher and run this from the source tree",
            observed(vec![("wmi_started", Value::Bool(false))]),
        );
    };
    let facts = launcher()?;
    if !is_dict(&facts) {
        return blocked(
            "the launcher reported nothing",
            observed(vec![("wmi_started", Value::Bool(false))]),
        );
    }
    let flag = |name: &str| car_machine::pyval::truthy(get(&facts, name).unwrap_or(&Value::Null));
    let started = flag("started");
    let job_kills = flag("job_kills_on_close");
    let kill = flag("kill_on_close");
    let survived = flag("survived");
    let seen = observed(vec![
        ("wmi_started", Value::Bool(started)),
        ("in_job", Value::Bool(flag("in_job"))),
        ("job_kills_on_close", Value::Bool(job_kills)),
        ("kill_on_close", Value::Bool(kill)),
        ("survived_codex_close", Value::Bool(survived)),
    ]);
    if started && kill && survived && !job_kills {
        return Ok((Verdict::Pass, seen, None));
    }
    blocked(
        "the WMI-started watcher did not leave Codex's job, sits in a job that would end it, or did not survive; re-measure before offering start-with-Codex",
        seen,
    )
}

// ------------------------------------------------------------------------------------------------ m2b-try (beta)
// v0.6.27 beta (#70, seat GF5; GOAL-FALLBACK-DESIGN 5.3): what the measurement session runs to see the Goal channel's
// try on a real Codex. The try itself is the product's: `goal_continuation`'s code (`engine::goal`) asked P5 for a
// usage-limit record of the throwaway conversation, its channel's send (the goal set active, read back, one queued
// turn), P23 each second over the 150 s window (`goaltry::decide`), and P14 for what the try came to. What core does
// around it (the watch's look at the queue, the take-back's paced deletes, the delivery window, the ordinary
// continuation once nothing ran) the probe does over its own session, as core's would. The tries are kept in memory
// only (`goaltry::MemoryFile`): never the installation's `goaltries.json` - a try is never M2b's record (O3), and
// this record is never M2b's either. Like every probe it writes no id and no words.

/// How many deletes a take-back makes before it is unknown (core's `watch.rs`: five, 10 s apart).
pub const M2B_TRY_DELETES: i64 = 5;

/// The probe's session as the goal channel's session (`codex::session::Channel`): each call made at once.
struct TryChannel {
    session: Box<dyn MeasureSession + Send>,
    sequence: i64,
}

/// What a probe's raise is to the channel (`SessionError`), as the session would have raised it.
fn session_error(raised: Raised) -> SessionError {
    match raised {
        Raised::Refused => SessionError::Refused,
        Raised::Adapter {
            method: Some(method),
            code,
            ..
        } => SessionError::ByCodex {
            method,
            code: match &code {
                Value::Int(number) => number.as_i64(),
                _ => None,
            },
        },
        Raised::Adapter { code, .. } => SessionError::Adapter(
            if matches!(&code, Value::Str(found) if found.as_bytes() == b"protocol_timeout") {
                "protocol_timeout"
            } else {
                "protocol_request_failed"
            },
        ),
        Raised::Other(class) => SessionError::Raised(match class.as_str() {
            "OSError" => "OSError",
            "TimeoutError" => "TimeoutError",
            "ValueError" => "ValueError",
            "TypeError" => "TypeError",
            _ => "Exception",
        }),
        _ => SessionError::Raised("Exception"),
    }
}

impl crate::codex::session::Channel for TryChannel {
    fn enter(&mut self) -> Result<(), SessionError> {
        self.session.enter().map_err(session_error)
    }
    fn submit(&mut self, _method: &str, _params: Option<Value>) -> Result<i64, SessionError> {
        self.sequence += 1;
        Ok(self.sequence)
    }
    fn receive(
        &mut self,
        method: &str,
        _sequence: i64,
        params: Option<&Value>,
    ) -> Result<Value, SessionError> {
        self.session
            .call(method, params.cloned())
            .map_err(session_error)
    }
    fn drain_events(&mut self) -> Vec<Value> {
        self.session.drain_events()
    }
    fn exit(&mut self) {
        self.session.exit();
    }
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

/// The Codex the try is made on now: the `engine_in_force` hand's word where one is given (a test's engine changed
/// mid-run), else the version this run measures (the live run's engine does not change under it: L3 is the person's).
fn engine_now(ctx: &mut Context<'_>) -> Option<String> {
    if let Some(found) = ctx.hand("engine_in_force", &[]) {
        return as_text(Some(&found));
    }
    as_text(ctx.versions.get(&key("codex_version")))
}

/// Whether `client_id` is still in the conversation's queue: Some(true) listed, Some(false) gone, None unreadable.
fn still_queued(
    ctx: &Context<'_>,
    session: &mut dyn MeasureSession,
    client_id: &str,
) -> Res<Option<bool>> {
    let listed = match session.call(
        "thread/queue/list",
        Some(object(vec![("threadId", ctx.thread_value())])),
    ) {
        Ok(listed) => listed,
        Err(raised) if raised.is_adapter() => return Ok(None),
        Err(raised) => return Err(raised),
    };
    let Some(Value::Array(items)) = get(&listed, "data") else {
        return Ok(None);
    };
    Ok(Some(items.iter().any(|item| {
        is_dict(item) && is_str_eq(get(item, "clientUserMessageId"), client_id)
    })))
}

/// The record core would hand the plug for the probe's interruption, in `state`, with core's other fields.
fn try_record(
    ctx: &Context<'_>,
    interruption: &str,
    state: &str,
    extra: Vec<(&str, Value)>,
) -> Value {
    let mut pairs = vec![
        (
            "category",
            text(car_policy::classify::vocab_gen::failures::USAGE_LIMIT),
        ),
        ("thread_id", ctx.thread_value()),
        ("interruption_id", text(interruption)),
        ("state", text(state)),
    ];
    pairs.extend(extra);
    object(pairs)
}

/// How a take-back ended: the deletes made, and whether one said deleted with the item gone after the window.
struct TakeBack {
    deletes: i64,
    confirmed: bool,
}

/// Core's take-back over the probe's session: `thread/queue/delete` of the try's item until one says deleted (at most
/// [`M2B_TRY_DELETES`], core's gap between), then core's delivery window, then one look: the item must be gone.
fn take_back(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    queue_id: &Value,
) -> Res<TakeBack> {
    let mut deletes = 0;
    let mut deleted = false;
    if matches!(queue_id, Value::Str(_)) {
        while deletes < M2B_TRY_DELETES {
            deletes += 1;
            let answer = match session.call(
                "thread/queue/delete",
                Some(object(vec![
                    ("threadId", ctx.thread_value()),
                    ("queuedSubmissionId", queue_id.clone()),
                ])),
            ) {
                Ok(answer) => answer,
                Err(raised) if raised.is_adapter() => Value::Null,
                Err(raised) => return Err(raised),
            };
            if matches!(get(&answer, "deleted"), Some(Value::Bool(true))) {
                deleted = true;
                break;
            }
            if deletes < M2B_TRY_DELETES {
                let gap = ctx.timing.m2b_try_delete_gap;
                ctx.world.sleep(gap);
            }
        }
    }
    let mut confirmed = false;
    if deleted {
        let settle = ctx.timing.m2b_try_settle;
        ctx.world.sleep(settle);
        confirmed = still_queued(ctx, session, SAMPLE_M2B_TRY_CLIENT_ID)? == Some(false);
    }
    Ok(TakeBack { deletes, confirmed })
}

/// The goal channel's world for the probe: the shared session factory's sessions, the goals database read as the
/// product reads it (a goal the person paused standing in for one the usage limit paused: the probe cannot make Codex
/// pause it for a limit, and the try's steps are the same), M2b unsettled, the app holding the conversation (the
/// person keeps it open), the clock and the engine as the probe last set them, and the tries in memory.
struct TryWorld {
    clock: Arc<Mutex<f64>>,
    in_force: Arc<Mutex<Option<String>>>,
    tries: Arc<crate::engine::goaltry::GoalTries>,
}

impl TryWorld {
    fn world(
        &self,
        shared: SharedOpen,
        home: Option<String>,
        os: crate::codex::turns::SharedOs,
    ) -> crate::engine::goal::GoalWorld {
        use crate::engine::goal::{GoalSeen, GoalWorld};
        let opener: crate::codex::headless::Opener = Box::new(move |_: &str| {
            shared(Measurement::M2bTry)
                .map(|session| {
                    Box::new(TryChannel {
                        session,
                        sequence: 0,
                    }) as Box<dyn crate::codex::session::Channel>
                })
                .map_err(|_| ())
        });
        let goal = Arc::new(move |thread: &Value| -> Option<GoalSeen> {
            let home = home.as_deref()?;
            let found = crate::codex::goals::Goals::new(home, Arc::clone(&os))
                .ok()?
                .read(thread)
                .ok()??;
            let status = match found.status.as_str() {
                "paused" => crate::vocabulary::GoalStatus::UsageLimited.as_str(),
                other => other,
            };
            Some(GoalSeen {
                goal_id: found.goal_id,
                status: status.to_owned(),
            })
        });
        let clock = Arc::clone(&self.clock);
        let in_force = Arc::clone(&self.in_force);
        GoalWorld {
            open: Arc::new(Mutex::new(opener)),
            goal,
            m2b: Arc::new(|| crate::assessment::M2bWord::Unsettled),
            clock: Arc::new(move || *clock.lock().unwrap_or_else(PoisonError::into_inner)),
            held: Arc::new(|_| Some(true)),
            engine: Arc::new(move || {
                in_force
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            }),
            tries: Some(Arc::clone(&self.tries)),
        }
    }

    fn set_clock(&self, now: f64) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    fn set_engine(&self, engine: Option<String>) {
        *self.in_force.lock().unwrap_or_else(PoisonError::into_inner) = engine;
    }
}

/// What the watch found for the try's item: taken after so many whole seconds, or taken back and why, or neither.
enum Watched {
    Taken(i64),
    TakenBack(&'static str),
    Undecided,
}

/// Core's watch over the try: each poll the item looked for in the queue and, while it is there, P23 asked with
/// core's `now` (the window is `crate::try_result::WINDOW_SECONDS`, decided by the product's own `decide`).
fn watch_try(
    ctx: &mut Context<'_>,
    session: &mut dyn MeasureSession,
    code: &mut dyn crate::capabilities::Code,
    held: &TryWorld,
    interruption: &str,
    sent_at: f64,
) -> Res<Watched> {
    use crate::capabilities::Said;
    let key = crate::engine::goaltry::key_of(interruption);
    let deadline = ctx.world.monotonic() + crate::try_result::WINDOW_SECONDS + 60.0;
    loop {
        let now = ctx.world.time();
        held.set_clock(now);
        let engine = engine_now(ctx);
        held.set_engine(engine);
        if still_queued(ctx, session, SAMPLE_M2B_TRY_CLIENT_ID)? == Some(false) {
            return Ok(Watched::Taken((now - sent_at).max(0.0).floor() as i64));
        }
        let queued = try_record(
            ctx,
            interruption,
            "queued",
            vec![("now", Value::Float(now))],
        );
        if matches!(code.verify(&queued), Ok(Said::Word(_))) {
            let why = held
                .tries
                .entry(&key, now)
                .and_then(|entry| entry.why)
                .map_or("not_taken", |why| why.as_str());
            return Ok(Watched::TakenBack(why));
        }
        if ctx.world.monotonic() >= deadline {
            return Ok(Watched::Undecided);
        }
        let poll = ctx.timing.m2b_poll;
        ctx.world.sleep(poll);
    }
}

/// The plug m2b-try hands car-engine's dispatch (A1: the try's send is handed on by `Engine::dispatch_measurement`, as
/// every send is by a dispatch entry): the Goal capability alone, asked at P5 as the advanced runtime asks an armed one -
/// the channel it names, DEFER for anything else it answers, and a failure for a hook that raised (core's guard then
/// answers DEFER, as the probe's own `let Ok(Said::Channel(..))` did before seat a1b17).
struct TriedPlug(Arc<Mutex<crate::engine::goal::GoalContinuation>>);

impl car_policy::plug::Plug for TriedPlug {
    fn sender(&self, record: &Value) -> car_policy::plug::Hook<Box<dyn car_policy::plug::Channel>> {
        use crate::capabilities::{Code, Said};
        use car_policy::plug::{Answer, HookFailed};
        match self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sender(record)
        {
            Ok(Said::Channel(channel)) => Ok(Answer::Is(channel)),
            Ok(_) => Ok(Answer::Defer),
            Err(_) => Err(HookFailed),
        }
    }
}

fn m2b_try(ctx: &mut Context<'_>) -> Res<Found> {
    use crate::capabilities::Code;
    use crate::engine::goal::GoalContinuation;
    use crate::engine::goaltry::{GoalTries, MemoryFile, key_of};
    let Some(shared) = ctx
        .seams
        .session_factory
        .as_mut()
        .and_then(|factory| factory.shared())
    else {
        return Err(Raised::Unavailable("no session was provided"));
    };
    let (home, os) = (ctx.home_text(), ctx.os());
    let interruption = ctx.world.uuid4();
    ctx.with_session(move |ctx, session| {
        let thread = |ctx: &Context<'_>| object(vec![("threadId", ctx.thread_value())]);
        let before = goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?);
        if before.is_none() {
            return blocked(
                "give the throwaway conversation a goal, pause it, keep the conversation open in the Desktop, then run m2b-try again",
                observed(vec![("goal_found", Value::Bool(false))]),
            );
        }
        let active = |found: &Option<String>| Value::Bool(found.as_deref() == Some("active"));
        let identity = goal_identity(ctx);
        let engine = engine_now(ctx);
        let held = TryWorld {
            clock: Arc::new(Mutex::new(ctx.world.time())),
            in_force: Arc::new(Mutex::new(engine.clone())),
            tries: Arc::new(GoalTries::new(Box::new(MemoryFile::default()))),
        };
        let scratch = std::env::temp_dir().to_string_lossy().into_owned();
        let paths = car_config::Paths::new(
            Some(&scratch),
            &scratch,
            &|_| None,
            car_config::Os::here(false, Arc::new(NoLinks)),
        )
        .map_err(|class| Raised::Other(class.into()))?;
        // The capability is the plug's (asked at P5 by the engine's dispatch) and the probe's (P14 and P23 after it).
        let goal = Arc::new(Mutex::new(GoalContinuation::new(
            paths,
            held.world(shared, home, os),
        )));
        let plug = car_policy::plug::Guarded::new(Box::new(TriedPlug(Arc::clone(&goal))));
        let code = || goal.lock().unwrap_or_else(PoisonError::into_inner);
        let entry_key = key_of(&interruption);
        let waiting = try_record(ctx, &interruption, "waiting", vec![]);
        let probe = ctx.probe_thread.clone();
        let mut sent_at = None;
        let first = looks::latest_turn(ctx);
        let told = car_engine::Engine::dispatch_measurement(
            &plug,
            &waiting,
            &probe,
            &Str::new(M2B_PROMPT),
            Some(SAMPLE_M2B_TRY_CLIENT_ID),
            &mut || {
                let now = ctx.world.time();
                held.set_clock(now);
                sent_at = Some(now);
            },
        );
        let (Some(told), Some(sent_at)) = (told, sent_at) else {
            return blocked(
                "the goal is not paused, so no try was made; pause the throwaway conversation's goal in the Codex app, then run m2b-try again",
                observed(vec![
                    ("goal_found", Value::Bool(true)),
                    ("goal_was_active", active(&before)),
                    ("tried", Value::Bool(false)),
                ]),
            );
        };
        let accepted = is_str_eq(get(&told, "outcome"), "accepted");
        let tried = held.tries.entry(&entry_key, sent_at).is_some();
        let set_active = if accepted {
            Some("active".to_owned())
        } else {
            goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?)
        };
        if !accepted {
            return blocked(
                "the try was not queued; check the throwaway conversation's goal in the Codex app, then run m2b-try again",
                observed(vec![
                    ("goal_found", Value::Bool(true)),
                    ("goal_was_active", active(&before)),
                    ("tried", Value::Bool(tried)),
                    ("goal_set_active", active(&set_active)),
                    ("queue_add_accepted", Value::Bool(false)),
                    (
                        "send_outcome",
                        get(&told, "outcome").cloned().unwrap_or(Value::Null),
                    ),
                ]),
            );
        }
        let queue_id = get(&told, "queue_id").cloned().unwrap_or(Value::Null);
        let watched = watch_try(ctx, session, &mut *code(), &held, &interruption, sent_at)?;
        let mut withdrawal = TakeBack {
            deletes: 0,
            confirmed: false,
        };
        let (mut ordinary, mut turn_after) = (None, None);
        let queued = try_record(ctx, &interruption, "queued", vec![]);
        match watched {
            Watched::Taken(_) => {
                let _ = code().moved(&queued, "turn_started");
            }
            Watched::TakenBack(_) => {
                withdrawal = take_back(ctx, session, &queue_id)?;
                held.set_clock(ctx.world.time());
                // Seat goalback (beta.2's L2, finding A): core releases only where no turn ran since - the goal's own
                // turns too (settle's later_turn, the dispatch's valid_interruption); a history it cannot tell is none.
                if withdrawal.confirmed {
                    turn_after = Some(!looks::same_turn(&first, &looks::latest_turn(ctx)));
                }
                if turn_after == Some(false) {
                    // Core releases the take-back to waiting (E6), then sends its own continuation.
                    let released = try_record(
                        ctx,
                        &interruption,
                        "withdrawn_unconfirmed",
                        vec![(
                            "last_error",
                            text(car_machine::vocab_beta::CHANNEL_NOT_TAKEN),
                        )],
                    );
                    let _ = code().moved(&released, "waiting");
                    ordinary = Some(looks::ordinary_continuation(ctx, session)?);
                } else {
                    let _ = code().moved(&queued, "submission_unknown");
                }
            }
            Watched::Undecided => {
                let _ = code().moved(&queued, "submission_unknown");
            }
        }
        let after = goal_status(&session.call("thread/goal/get", Some(thread(ctx)))?);
        let same_goal = identity.is_some() && goal_identity(ctx) == identity;
        let came = held
            .tries
            .results(ctx.world.time())
            .iter()
            .find(|results| Some(&results.engine) == engine.as_ref())
            .and_then(|results| results.last)
            .map(|came| came.as_str());
        let (taken, why) = match watched {
            Watched::Taken(seconds) => (Some(seconds), None),
            Watched::TakenBack(why) => (None, Some(why)),
            Watched::Undecided => (None, None),
        };
        let mut seen = observed(vec![
            ("goal_found", Value::Bool(true)),
            ("goal_was_active", active(&before)),
            ("tried", Value::Bool(tried)),
            ("goal_set_active", active(&set_active)),
            ("queue_add_accepted", Value::Bool(true)),
            ("queued_turn_taken", Value::Bool(taken.is_some())),
            ("taken_back", Value::Bool(why.is_some())),
            ("window_passed", Value::Bool(why == Some("not_taken"))),
            ("goal_changed", Value::Bool(why == Some("goal_changed"))),
            ("engine_changed", Value::Bool(why == Some("engine_changed"))),
            ("deletes", Value::from(withdrawal.deletes)),
            ("withdrawal_confirmed", Value::Bool(withdrawal.confirmed)),
            ("ordinary_sent", Value::Bool(ordinary.is_some())),
            // What P14 recorded of the try (none of the three: void, nothing counted).
            ("came_worked", Value::Bool(came == Some("worked"))),
            ("came_did_not", Value::Bool(came == Some("did_not"))),
            ("came_unknown", Value::Bool(came == Some("unknown"))),
            (
                "goal_active_after",
                Value::Bool(same_goal && after.as_deref() == Some("active")),
            ),
        ]);
        if let Some(seconds) = taken {
            seen.insert(key("taken_seconds"), Value::from(seconds));
        }
        if let Some(found) = turn_after {
            seen.insert(key("turn_after_try"), Value::Bool(found));
        }
        if let Some(found) = ordinary {
            seen.insert(key("ordinary_taken"), Value::Bool(found));
        }
        blocked(
            "watch the conversation: confirm the try's queued turn ran within the window and the goal stayed active and carried on after it (where it was taken back: that no turn of the try ran and the ordinary continuation ran once, or not at all where a turn - the goal's own - ran after the try), then set the verdict",
            seen,
        )
    })
}

/// The measurements whose probe this seat has ported.
pub fn ported() -> Vec<Measurement> {
    use Measurement as M;
    vec![
        M::M1,
        M::M2,
        M::M2b,
        M::M3,
        M::M5,
        M::M6,
        M::M7,
        M::Mh,
        M::Ma,
        M::Mq,
        M::Mt,
        M::Mw,
        M::Mp1,
        M::Mp2,
        M::Mp3,
        M::Mu,
        M::Mn,
        M::Mr,
        M::Mipc,
        M::Maws,
        M::Mcloud,
        M::M6b,
        M::M2bTry,
    ]
    .into_iter()
    .chain(route::PORTED)
    .chain(held::PORTED)
    .chain(history::PORTED)
    .chain(scratch::PORTED)
    .chain(accounts::PORTED)
    .collect()
}

/// `PROBES[measurement](ctx)`.
fn dispatch(ctx: &mut Context<'_>) -> Res<Found> {
    use Measurement as M;
    match ctx.measurement {
        M::M1 => m1(ctx),
        M::M2 => m2(ctx),
        M::M2b => m2b(ctx),
        M::M2bTry => m2b_try(ctx),
        M::Mqr => route::mqr(ctx),
        M::M3 => m3(ctx),
        M::M5 => m5(ctx),
        M::M6 => m6(ctx),
        M::M7 => m7(ctx),
        M::Mh => mh(ctx),
        M::Ma => ma(ctx),
        M::Mq => mq(ctx),
        M::Mt => mt(ctx),
        M::Mw => mw(ctx),
        M::Mp1 => usage::mp1(ctx),
        M::Mp2 => usage::mp2(ctx),
        M::Mp3 => usage::mp3(ctx),
        M::Mu => usage::mu(ctx),
        M::Mn => usage::mn(ctx),
        M::Mr => usage::mr(ctx),
        M::Mipc => looks::mipc(ctx),
        M::Maws => looks::maws(ctx),
        M::Mcloud => looks::mcloud(ctx),
        M::M6b => stage4::m6b(ctx),
        M::M4 => held::m4(ctx),
        M::Mqo => held::mqo(ctx),
        M::Mqp => held::mqp(ctx),
        M::Mqg => held::mqg(ctx),
        M::Mc1 => held::mc1(ctx),
        M::Mopen => held::mopen(ctx),
        M::Msteer => held::msteer(ctx),
        M::Msteer2 => held::msteer2(ctx),
        M::Me => history::me(ctx),
        M::Ms => history::ms(ctx),
        M::Mk => history::mk(ctx),
        M::Mo => history::mo(ctx),
        M::Mx => history::mx(ctx),
        M::Mxa => history::mxa(ctx),
        M::Mc2 => history::mc2(ctx),
        M::M3b => history::m3b(ctx),
        M::Mtok => history::mtok(ctx),
        M::Mgave => history::mgave(ctx),
        M::Mb => scratch::mb(ctx),
        M::Mb2 => scratch::mb2(ctx),
        M::Mf => scratch::mf(ctx),
        M::Mhk => scratch::mhk(ctx),
        M::M4b => scratch::m4b(ctx),
        M::Manchor => scratch::manchor(ctx),
        M::Mwake => scratch::mwake(ctx),
        M::Mimg => scratch::mimg(ctx),
        M::Mal => accounts::mal(ctx),
        M::Malr => accounts::malr(ctx),
        M::Mprofile => accounts::mprofile(ctx),
        M::Mswap => accounts::mswap(ctx),
        M::Mauto => accounts::mauto(ctx),
    }
}

// ------------------------------------------------------------------------------------------------ probe and run
/// `probe(ctx)`: a protocol that could not be reached becomes a blocked verdict; anything else a probe raises leaves.
pub fn probe(ctx: &mut Context<'_>) -> Res<Found> {
    match dispatch(ctx) {
        Ok((verdict, seen, note)) => Ok((verdict, ctx.given(seen), note)),
        Err(Raised::Adapter {
            method: Some(method),
            code,
            ..
        }) => Ok((
            Verdict::Fail,
            ctx.given(observed(vec![
                ("refused_method", text(&method)),
                ("refusal_code", code),
            ])),
            Some("Codex refused a call this measurement needs".into()),
        )),
        Err(raised @ (Raised::Adapter { .. } | Raised::Unavailable(_) | Raised::Refused)) => Ok((
            Verdict::Blocked,
            observed(vec![("thread_given", Value::Bool(ctx.thread_given))]),
            Some(format!("not reached: {}", raised.class())),
        )),
        Err(raised) => Err(raised),
    }
}

/// `_threads_valid(measurement, thread)`.
pub fn threads_valid(measurement: Measurement, thread: &Value) -> bool {
    let Value::Str(found) = thread else {
        return false;
    };
    if measurement != Measurement::Mqp {
        return is_uuid(thread);
    }
    let whole = py_str(&Value::Str(found.clone()));
    let parts: Vec<&str> = whole.split(',').collect();
    let unique: std::collections::BTreeSet<&str> = parts.iter().copied().collect();
    (2..=MQP_MOST).contains(&parts.len())
        && unique.len() == parts.len()
        && parts.iter().all(|part| is_uuid(&text(part)))
}

/// `_versions(backend)`: the product's version and this Windows' build are the caller's (`config.version()`,
/// `sys.getwindowsversion()`), handed in.
pub fn versions(
    backend: Option<&BackendView>,
    product_version: &str,
    windows_build: Option<&str>,
) -> Map {
    let mut codex = "unknown".to_owned();
    if let Some(backend) = backend
        && car_machine::pyval::truthy(&backend.engine_version)
    {
        codex = py_str(&backend.engine_version);
    }
    observed(vec![
        ("product_version", text(product_version)),
        ("codex_version", text(&codex)),
        ("windows_build", text(windows_build.unwrap_or("10.0.0"))),
    ])
}

/// `time.strftime("%Y-%m-%dT%H:%MZ", time.gmtime(now))`: `gmtime` floors; on Windows the reference (3.14.10) takes
/// -43200 to 32536850399 and raises OSError outside (OverflowError for an infinity, ValueError for a NaN).
pub fn iso(now: f64) -> Res<String> {
    if now.is_nan() {
        return Err(Raised::Other("ValueError".into()));
    }
    let seconds = now.floor();
    if !(-43_200.0..=32_536_850_399.0).contains(&seconds) {
        return Err(Raised::Other(
            if seconds.is_finite() {
                "OSError"
            } else {
                "OverflowError"
            }
            .into(),
        ));
    }
    let seconds = seconds as i64;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    Ok(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60
    ))
}

/// `run`'s and `complete`'s keyword arguments besides the seams: `versions` (None or empty reads them here: the
/// product's version and this Windows' build are the caller's), the thread, MR's second yes, the directory, the
/// timing constants.
pub struct Request<'a> {
    pub versions: Option<Map>,
    pub product_version: &'a str,
    pub windows_build: Option<&'a str>,
    pub thread: Option<&'a Value>,
    pub may_spend: bool,
    pub directory: Option<&'a Path>,
    pub timing: Timing,
}

/// `run(measurement, ...)`'s answer: `{"measurement", "verdict", "recorded", "observed"}`.
pub fn run(
    measurement: Measurement,
    seams: &mut Seams,
    request: Request<'_>,
    world: &mut dyn World,
) -> Res<Map> {
    let Request {
        versions: versions_given,
        product_version,
        windows_build,
        thread,
        may_spend,
        directory,
        timing,
    } = request;
    let defaults = (product_version, windows_build);
    if let Some(thread) = thread
        && !threads_valid(measurement, thread)
    {
        return Err(Raised::Unavailable(
            "the conversation id is not a Codex thread id",
        ));
    }
    let versions_found = match versions_given {
        Some(given) if !given.is_empty() => given,
        _ => versions(seams.backend.as_ref(), defaults.0, defaults.1),
    };
    let codex = versions_found.get(&key("codex_version"));
    let unknown = match codex {
        None | Some(Value::Null) => true,
        Some(Value::Str(found)) => found.is_empty() || found.as_bytes() == b"unknown",
        _ => false,
    };
    if unknown {
        return Err(Raised::Unavailable(
            "the Codex version this would measure could not be read",
        ));
    }
    let thread_text = thread.map(py_str);
    let probe_threads: Vec<String> = match thread_text.as_deref() {
        Some(found) if !found.is_empty() => found.split(',').map(str::to_owned).collect(),
        _ => vec![SAMPLE_THREAD.to_owned()],
    };
    let mut ctx = Context {
        measurement,
        seams,
        versions: versions_found.clone(),
        thread_given: thread_text
            .as_deref()
            .is_some_and(|found| !found.is_empty()),
        probe_thread: probe_threads[0].clone(),
        probe_threads,
        may_spend,
        world,
        timing,
        directory: directory.map(Path::to_path_buf),
    };
    let (verdict, seen, note) = probe(&mut ctx)?;
    let field = |name: &str, default: &str| {
        versions_found
            .get(&key(name))
            .cloned()
            .unwrap_or_else(|| text(default))
    };
    let now = ctx.world.clock();
    let recorded_at = text(&iso(now)?);
    let (product, codex, windows) = (
        field("product_version", "0.0.0"),
        field("codex_version", "unknown"),
        field("windows_build", "10.0.0"),
    );
    let note = note.map(|found| text(&found));
    let record = evidence::build(
        measurement,
        verdict,
        &Value::Object(seen.clone()),
        &Envelope {
            product_version: &product,
            codex_version: &codex,
            windows_build: &windows,
            recorded_at: &recorded_at,
        },
        note.as_ref(),
    )
    .map_err(Raised::Evidence)?;
    let written = evidence::write(&record, directory).map_err(Raised::Evidence)?;
    Ok(observed(vec![
        ("measurement", text(measurement.as_str())),
        ("verdict", text(verdict.as_str())),
        ("recorded", text(&written.to_string_lossy())),
        ("observed", Value::Object(seen)),
    ]))
}

/// `complete(measurement, verdict, note, *, backend, versions, clock, directory)`: a person's completion of a blocked
/// record. A note that is no `NoteCode` is the reference's ValueError, before anything is read.
pub fn complete(
    measurement: Measurement,
    verdict: Verdict,
    note: &str,
    backend: Option<&BackendView>,
    request: Request<'_>,
    world: &mut dyn World,
) -> Res<Map> {
    let (versions_given, defaults, directory) = (
        request.versions,
        (request.product_version, request.windows_build),
        request.directory,
    );
    let Some(word) = crate::vocabulary::parse::<crate::vocabulary::NoteCode>(note) else {
        return Err(Raised::Other("ValueError".into()));
    };
    let found = match versions_given {
        Some(given) if !given.is_empty() => given,
        _ => versions(backend, defaults.0, defaults.1),
    };
    let codex = found.get(&key("codex_version")).cloned();
    let unknown = match &codex {
        None | Some(Value::Null) => true,
        Some(Value::Str(found)) => found.is_empty() || found.as_bytes() == b"unknown",
        _ => false,
    };
    let Some(codex) = codex.filter(|_| !unknown) else {
        return Err(Raised::Unavailable(
            "the Codex version this would complete could not be read",
        ));
    };
    let now = world.clock();
    let recorded_at = iso(now)?;
    let written = evidence::complete(
        measurement,
        verdict,
        word.as_str(),
        &codex,
        &recorded_at,
        directory,
    )
    .map_err(Raised::Evidence)?;
    Ok(observed(vec![
        ("measurement", text(measurement.as_str())),
        ("verdict", text(verdict.as_str())),
        ("note", text(word.as_str())),
        ("recorded", text(&written.to_string_lossy())),
    ]))
}

#[cfg(test)]
#[path = "measure_audit_m2b_tests.rs"]
mod audit_m2b_tests;

// Seat GF5's tests of m2b-try, in a file of their own (it is `#![cfg(test)]`) since seat a1b17: I15 holds this file
// to its pin in tests/data/rust_long_files.json.
#[path = "measure_try_tests.rs"]
mod gf5_m2b_try_tests;
