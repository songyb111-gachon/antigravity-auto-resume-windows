//! `runtime.py` (seat S7.2a): the registry's capabilities, asked at the plug's points, each in the state a person put
//! it in.
//! At every point the plug is asked at, each capability whose code answers there is taken in the registry's order, and
//! what it may do depends only on where it stands (`crate::arming`): off, it is not asked; watched, its answer is
//! journalled as what it would have done and never taken; on, its answer is taken - a restriction (HOLD) at once, any
//! other from the first that gives one, and where it leads to a send of the record it was given only while its ceilings
//! have a unit left (the unit is spent at the claim, `crate::ledger`). The module's docstring at the tag is the
//! specification; every function below names the part it ports.
//!
//! | here | `runtime.py` |
//! |---|---|
//! | this module | `Runtime.__init__`, `states`, `_rearmed_silent`, `_code_of`, `action`, `_tripped`, `_said_raised`, `wants`, `_once`, `_paired`, the module's helpers |
//! | [`ask`] | `ask` and what it calls (`_takes`, `_ceiling`, `_conflict`, `_send_again`, `_alone`, `_remember`, `_first`, ...) |
//! | [`claim`] | `claim` (P11) and `partition` (P12) |
//! | [`records`] | `records` (P2), `_holders`, `_watched_records`, `conversation_off`, `_own_record_answer`, `_pictured_answer` |
//! | [`tick`] | `tick` (P8), `resident` (P22), `_auto_check`, `_Errands` |
//! | [`moved`] | `moved` (P14) and its tripwires, `_record_moved` |
//! | [`start`] | `start_route` (P9), `supervise` (P13), `_held_start` |
//! | [`lists`] | `eligibility` (P19), `sessions` (P18) |
//! | [`measurement`] | `run_measurement`, `complete_measurement` (seat S7.4) |
//!
//! # How it is held
//!
//! Each runtime has a reentrant turn. A hook holds only its own code cell while calling back in through Scoped.
pub(crate) mod agent_host;
pub mod ask;
pub mod claim;
pub mod faults;
pub mod lists;
pub mod measurement;
pub mod moved;
#[cfg(test)]
#[path = "../../tests/r8/mod.rs"]
mod r8;
pub mod records;
pub mod start;
pub mod tick;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, TryLockError, Weak};
use std::thread::ThreadId;

use car_config::Paths;
use car_machine::json::{Map, Value};
use car_machine::textset::TextSet;
use car_policy::plug::Point;

use crate::arming::{Arming, CoreView, Lent, Memo, States};
use crate::capabilities::{Binding, Code, Maker, Raised, Said};
use crate::kept::Kept;
use crate::registry::{CapabilityDef, Registry};
use crate::seam::{Edges, Unavailable};
use crate::state::scoped::Scoped;
use crate::state::seam::Tokens;
use crate::state::{AdvancedState, Error as StateError};
use crate::statement::Catalogs;
use crate::vocabulary::{ArmingState, CapabilityKind, JournalCode, OffReason};

mod values;
pub use values::*;

/// `REFRESH_SECONDS`: how long what every capability stands at is taken as read, between ticks.
pub const REFRESH_SECONDS: f64 = 5.0;
/// `NOTED_LIMIT`: journal lines written once per capability, point, answer and record in a process; forgotten, all at
/// once, past this many.
pub const NOTED_LIMIT: usize = 4096;
/// `KNOWN_FAILURE`: the gate a record taken up at P17 is put to the plug again at.
pub const KNOWN_FAILURE: &str = "known_failure";
/// `SUBMISSION_UNKNOWN`.
pub const SUBMISSION_UNKNOWN: &str = "submission_unknown";
/// `WITHDRAWN_UNCONFIRMED`, `NOT_DELIVERED_ON_OPEN`.
pub const WITHDRAWN_UNCONFIRMED: &str = "withdrawn_unconfirmed";
pub const NOT_DELIVERED_ON_OPEN: &str = "not_delivered_on_open";
/// `KEEP_GOING`.
pub const KEEP_GOING: &str = "keep_going";
/// `HELD_WORDS`: the reasons a start route was not named that nothing else in the journal says.
pub const HELD_WORDS: &[&str] = &[
    "compat_unknown",
    "engine_unknown",
    "policy",
    "refused",
    "off",
];
/// `SPLIT`.
pub const SPLIT: &str = "split";
/// `SUBMITTING`.
pub const SUBMITTING: &str = "submitting";
/// `TENDED`: what is tended while off or watched - the run kinds' clean-up (`state.schema.HEADLESS_CAPABILITIES`) and
/// the automatic account switch's put-back.
pub fn tended(capability: &str) -> bool {
    crate::state::schema::HEADLESS_CAPABILITIES.contains(&capability)
        || capability == "account_auto_switch"
}

use crate::registry::sending;

/// `VOUCHED_BY`: the points whose answer carries the send a VERIFIED_RESET at known_failure was answered for.
pub fn vouched_by(point: Point) -> bool {
    matches!(point, Point::Sender | Point::Unloaded)
}

/// `OWN_RECORD_POINTS`: the points core never asks a record of this edition's own at.
pub fn own_record_point(point: Point) -> bool {
    matches!(
        point,
        Point::Text | Point::Sender | Point::Delivery | Point::Unloaded
    )
}

/// A Python exception that escapes a runtime method (and so the plug's hook, which `Guarded` counts as failed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raise(pub &'static str);

/// What a runtime method returns where the reference could raise.
pub type Py<T> = Result<T, Raise>;

/// `except StateError:` - a refusal of the state is caught (None); any other exception goes on.
pub(crate) fn caught<T>(result: Result<T, StateError>) -> Py<Option<T>> {
    match result {
        Ok(found) => Ok(Some(found)),
        Err(StateError::Python(class, _)) => Err(Raise(class)),
        Err(_) => Ok(None),
    }
}

use car_adv_machine::Gil;
use car_adv_machine::outside_the_gil;

// ------------------------------------------------------------------ the runtime

/// A view or a measurement table as `Arming` is handed one (`view=`, `live=`, `measured=`).
pub type ViewSource = Arc<dyn Fn() -> Result<Value, Unavailable> + Send + Sync>;
pub type PolicySource = Arc<dyn Fn() -> Result<crate::policy::Policy, Unavailable> + Send + Sync>;
pub type MeasuredSource =
    Arc<dyn Fn() -> Result<crate::measured::Table, Unavailable> + Send + Sync>;
pub type ClockSource = Arc<dyn Fn() -> f64 + Send + Sync>;
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

/// Every keyword `Runtime.__init__` takes, and what `Arming` takes through `**arming`.
pub struct Options {
    pub registry: Arc<Registry>,
    pub clock: ClockSource,
    pub policy: PolicySource,
    pub view: Option<ViewSource>,
    pub measured: Option<MeasuredSource>,
    pub live: Option<ViewSource>,
    pub catalogs: Catalogs,
    pub edges: Box<dyn Edges + Send + Sync>,
    /// `definition.make(paths)`: the shipped table (`capabilities::make`) or a test's own.
    pub maker: Arc<Maker>,
    pub tokens: Arc<dyn Tokens>,
    /// The watcher's log (core's logbook at INFO), for `_said_raised`; None writes nothing, as a process with no log.
    pub log: Option<LogSink>,
    /// `autocheck.tend(paths, clock=...)`, the tick's; None asks nothing (a runtime of the tests', S7.2c's seam).
    pub auto_check: Option<Arc<dyn Fn() + Send + Sync>>,
}

/// One capability's code. Only try to take it under the turn. A busy slot
/// needs the runtime's calling list to distinguish recursion from contention.
pub struct Slot(Mutex<Box<dyn Code>>);

pub type CodeCell = Arc<Slot>;

impl Slot {
    pub fn try_borrow_mut(&self) -> Option<MutexGuard<'_, Box<dyn Code>>> {
        match self.0.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }
}

thread_local! {
    /// What the `make` being asked on this thread raised (see [`make_raised`]).
    static MAKE_RAISED: RefCell<Option<Raised>> = const { RefCell::new(None) };
}

/// A `make` that raises in the reference says its class here and answers None: `_code_of` lets that class out (and
/// `_said_raised` names it), as the reference's `definition.make(paths)` raising does. A `make` that answers None and
/// says nothing is the TypeError of a code that is no code.
pub fn make_raised(raised: Raised) {
    MAKE_RAISED.with(|cell| *cell.borrow_mut() = Some(raised));
}

/// An entry of `_acted`: (point, capability, word) - an answer's word, or None where it was none (P12's).
pub(crate) type Acted = (Point, String, Option<String>);

/// `Runtime`: every field the reference keeps, held as cells under the [`Gil`].
pub struct Runtime {
    faulted: faults::Faulted<Arc<AdvancedState>>,
    pub state: Arc<AdvancedState>,
    /// What a test made a state method raise (the advanced proxy's `patch.object`).
    pub faults: Arc<crate::state::faults::Faults>,
    pub registry: Arc<Registry>,
    catalogs: Catalogs,
    edges: Box<dyn Edges + Send + Sync>,
    view: Option<ViewSource>,
    policy: PolicySource,
    measured: Option<MeasuredSource>,
    live: Option<ViewSource>,
    pub(crate) memo: Memo,
    pub paths: Paths,
    pub(crate) clock: ClockSource,
    maker: Arc<Maker>,
    log: Option<LogSink>,
    pub(crate) auto_check: Option<Arc<dyn Fn() + Send + Sync>>,
    pub(crate) states: Kept<States>,
    at: Kept<Option<f64>>,
    pub(crate) since: Kept<Vec<(String, Option<f64>)>>,
    pub(crate) unreadable: Kept<bool>,
    pub(crate) down_at: Kept<BTreeMap<String, f64>>,
    pub(crate) code: Kept<BTreeMap<String, CodeCell>>,
    /// Which thread is in which capability's code now (`Runtime::borrowed`).
    calling: Kept<Vec<(String, ThreadId)>>,
    released: Releases,
    pub(crate) acted: Kept<BTreeMap<String, BTreeSet<Acted>>>,
    pub(crate) pooled: Kept<BTreeMap<String, Vec<String>>>,
    pub(crate) texted: Kept<BTreeMap<String, Vec<String>>>,
    pub(crate) noted: Kept<TextSet>,
    pub(crate) skipped: Kept<HashSet<(String, String)>>,
    pub(crate) records_turn: Kept<usize>,
    pub(crate) start_held: Kept<Value>,
    pub(crate) supervise_held: Kept<Value>,
    pub(crate) refused_tripped: Kept<Option<f64>>,
    pub(crate) me: Kept<Weak<Shared>>,
}

/// A runtime as the plug holds it: the runtime and its lock.
pub struct Shared {
    gil: Gil,
    runtime: Runtime,
}

// Every job, courier and hook may be the last owner on its thread.
const _: fn() = || {
    fn both<T: Send + Sync>() {}
    both::<Shared>();
};

impl Shared {
    /// `Runtime(paths, **options)`.
    pub fn new(paths: Paths, options: Options) -> Arc<Shared> {
        let clock = options.clock;
        let state_clock = clock.clone();
        let state = Arc::new(AdvancedState::new(
            paths.clone(),
            options.registry.clone(),
            Box::new(move || state_clock()),
            options.tokens.clone(),
        ));
        let faults = Arc::new(crate::state::faults::Faults::default());
        let shared = Arc::new(Shared {
            gil: Gil::default(),
            runtime: Runtime {
                faulted: faults::Faulted {
                    inner: state.clone(),
                    faults: faults.clone(),
                },
                state,
                faults,
                registry: options.registry,
                catalogs: options.catalogs,
                edges: options.edges,
                view: options.view,
                policy: options.policy,
                measured: options.measured,
                live: options.live,
                memo: Memo::default(),
                paths,
                clock,
                maker: options.maker,
                log: options.log,
                auto_check: options.auto_check,
                states: Kept::new(States::default()),
                at: Kept::new(None),
                since: Kept::new(Vec::new()),
                unreadable: Kept::new(false),
                down_at: Kept::new(BTreeMap::new()),
                code: Kept::new(BTreeMap::new()),
                calling: Kept::new(Vec::new()),
                released: Releases::default(),
                acted: Kept::new(BTreeMap::new()),
                pooled: Kept::new(BTreeMap::new()),
                texted: Kept::new(BTreeMap::new()),
                noted: Kept::new(TextSet::new()),
                skipped: Kept::new(HashSet::new()),
                records_turn: Kept::new(0),
                start_held: Kept::new(Value::Null),
                supervise_held: Kept::new(Value::Null),
                refused_tripped: Kept::new(None),
                me: Kept::new(Weak::new()),
            },
        });
        *shared.runtime.me.borrow_mut() = Arc::downgrade(&shared);
        shared
    }

    /// Run `body` with the runtime, under its GIL.
    pub fn enter<R>(&self, body: impl FnOnce(&Runtime) -> R) -> R {
        self.gil.enter(|| body(&self.runtime))
    }
}

/// `f(state.scoped(capability, on=..., verdict=self.arming.verdict, armed=...))` for a code's [`Binding`]. Public as a
/// **test seam** (seat proxy5a3): the advanced proxy reaches a shipped code's own `Scoped` by it (`code._scoped`, advserve
/// `code_scoped`); the product calls it through `Binding::with` alone.
pub fn scoped_for<R>(shared: &Shared, capability: &str, f: impl FnOnce(&Scoped<'_>) -> R) -> R {
    shared.enter(|runtime| {
        let on = || runtime.states.borrow().state_of(capability) == ArmingState::Armed;
        let verdict = |measurement: &Value| -> Value {
            match measurement
                .as_text()
                .map(|text| runtime.arming().verdict(text))
            {
                Some(Ok(Some(word))) => Value::Str(word.into()),
                _ => Value::Null,
            }
        };
        let armed = |other: &Value| -> bool {
            other
                .as_text()
                .is_some_and(|other| runtime.states.borrow().state_of(other) == ArmingState::Armed)
        };
        let scoped = Scoped {
            state: &runtime.state,
            capability: Value::Str(capability.into()),
            on: Some(&on),
            verdict: Some(&verdict),
            armed: Some(&armed),
        };
        f(&scoped)
    })
}

/// A text of a Python-model value.
pub(crate) trait AsText {
    fn as_text(&self) -> Option<&str>;
}

impl AsText for Value {
    fn as_text(&self) -> Option<&str> {
        match self {
            Value::Str(text) => text.as_str(),
            _ => None,
        }
    }
}

/// The engine's view as `Arming.sweep` reads it: `view.get(key)`.
pub(crate) struct Swept<'a>(pub &'a dyn car_policy::plug::View);

impl CoreView for Swept<'_> {
    fn get(&self, key: &str) -> Result<Value, Unavailable> {
        self.0.get(key).map_err(|_| Unavailable)
    }
}

impl Runtime {
    pub fn now(&self) -> f64 {
        (self.clock)()
    }

    /// A state method a test made raise (`faults`), as the state's own refusal.
    pub(crate) fn faulted(&self, method: &str) -> Result<(), StateError> {
        if self.faults.raises(method) {
            return Err(StateError::state("locked"));
        }
        Ok(())
    }

    /// `self.arming`.
    pub fn arming(&self) -> Arming<'_> {
        Arming::over(
            &self.faulted,
            self.edges.as_ref(),
            &self.registry,
            &self.catalogs,
            Lent {
                view: self.view.as_deref().map(|read| read as &_),
                policy: self.policy.as_ref(),
                measured: self.measured.as_deref().map(|read| read as &_),
                clock: self.clock.as_ref(),
                live: self.live.as_deref().map(|read| read as &_),
            },
            &self.memo,
        )
    }

    /// `self.ledger`.
    pub fn ledger(&self) -> crate::ledger::ClaimLedger<'_> {
        crate::ledger::ClaimLedger { state: &self.state }
    }

    /// `states(fresh=False, live=())`: what every capability stands at, read again past REFRESH_SECONDS.
    pub fn states(&self, fresh: bool, live: &[&str]) -> States {
        let now = self.now();
        let stale = match self.at.get() {
            None => true,
            Some(at) => !(0.0 <= now - at && now - at < REFRESH_SECONDS),
        };
        if fresh || stale {
            let read = self.arming().read(None, None, live);
            *self.states.borrow_mut() = read.states;
            *self.since.borrow_mut() = read.since;
            self.unreadable.set(read.failed);
            self.at.set(Some(now));
            if !read.failed {
                let since: Vec<String> = self
                    .since
                    .borrow()
                    .iter()
                    .map(|(id, _)| id.clone())
                    .collect();
                for capability in since {
                    if self.states.borrow().state_of(&capability) != ArmingState::Armed {
                        self.down_at.borrow_mut().insert(capability, now);
                    }
                }
                self.rearmed_silent();
            }
        }
        self.states.borrow().clone()
    }

    /// `self._states.get(capability, OFF)`, as the last read left it.
    pub(crate) fn standing(&self, capability: &str) -> ArmingState {
        self.states.borrow().state_of(capability)
    }

    /// `self._since.get(capability)`: Some(since) for one not stored off (since itself may be None).
    pub(crate) fn since_of(&self, capability: &str) -> Option<Option<f64>> {
        self.since
            .borrow()
            .iter()
            .find(|(id, _)| id == capability)
            .map(|(_, since)| *since)
    }

    /// `_rearmed_silent()`: silent_continuation turned on again since REFUSED_BY_CODEX turned it off is asked again.
    fn rearmed_silent(&self) {
        let Some(tripped) = self.refused_tripped.get() else {
            return;
        };
        let since = self.since_of(crate::engine::silent::CAPABILITY).flatten();
        if self.standing(crate::engine::silent::CAPABILITY) == ArmingState::Armed
            && since.is_some_and(|since| since >= tripped)
        {
            crate::codex::headless::EMPTY_REFUSED.store(false, std::sync::atomic::Ordering::SeqCst);
            self.refused_tripped.set(None);
        }
    }

    /// `_code_of(definition)`: a capability's code, made once, and bound to its own view of the state. A `make` that
    /// gives none is one that raised.
    pub(crate) fn code_of(&self, definition: &CapabilityDef) -> Result<CodeCell, Raised> {
        if let Some(code) = self.code.borrow().get(&definition.id) {
            return Ok(code.clone());
        }
        MAKE_RAISED.with(|cell| cell.borrow_mut().take());
        let Some(mut code) = (self.maker)(definition, &self.paths) else {
            let raised = MAKE_RAISED.with(|cell| cell.borrow_mut().take());
            return Err(raised.unwrap_or_else(|| Raised::new("TypeError")));
        };
        let binding = Binding {
            runtime: self.me.borrow().clone(),
            capability: definition.id.clone(),
            scope: None,
        };
        if let Some(bound) = code.bind(binding) {
            bound?;
        }
        let code = Arc::new(Slot(Mutex::new(code)));
        self.code
            .borrow_mut()
            .insert(definition.id.clone(), code.clone());
        Ok(code)
    }

    /// `_code_of(self.registry.get(capability))`, for a caller that only needs the code made (the advanced proxy's
    /// `_code_of`): an id the registry lacks is Python's AttributeError on None, a `make` that gives none a raise.
    pub fn make(&self, capability: &str) -> Result<(), Raised> {
        let definition = self
            .registry
            .get(capability)
            .ok_or_else(|| Raised::new("AttributeError"))?;
        self.code_of(definition).map(|_| ())
    }

    /// `_code_of(self.registry.get(capability))` itself: the code made once (the advanced proxy's `RustCode` reaches
    /// a shipped code's own methods through it - the stop's `notices`, the pause's `holding`).
    pub fn code(&self, capability: &str) -> Result<CodeCell, Raised> {
        let definition = self
            .registry
            .get(capability)
            .ok_or_else(|| Raised::new("AttributeError"))?;
        self.code_of(definition)
    }

    /// `action(definition)`: the code of an action, made once, for the surface a person starts what it does from.
    pub fn action(&self, capability: &str) -> Result<CodeCell, &'static str> {
        match self.registry.get(capability) {
            Some(definition) if definition.kind == CapabilityKind::Action => self
                .code_of(definition)
                .map_err(|_| "the action's code raised"),
            _ => Err("not an action of this registry"),
        }
    }

    /// `_said_raised(definition)`: one line in the watcher's log for a hook that raised - the capability, the
    /// exception's type (and the type it came from) and this edition's frames it passed. Never its message.
    fn said_raised(&self, definition: &CapabilityDef, raised: &Raised) {
        let Some(log) = &self.log else {
            return;
        };
        let cause = raised
            .cause
            .as_ref()
            .map(|cause| format!(" (from {cause})"))
            .unwrap_or_default();
        let at = raised
            .at
            .as_ref()
            .filter(|at| !at.is_empty())
            .map(|at| format!(" at {at}"))
            .unwrap_or_default();
        log(&format!(
            "advanced {}: a hook raised {}{}{}",
            definition.id, raised.class, cause, at
        ));
    }

    /// `_tripped(definition, record=None)`: a hook raised - off from here on, or, kept on (K8), passed over for
    /// `record` alone; a point with no record skips only the call it raised in.
    pub(crate) fn tripped(
        &self,
        definition: &CapabilityDef,
        record: Option<&Value>,
        raised: &Raised,
    ) {
        self.said_raised(definition, raised);
        let turned = self
            .arming()
            .trip(&definition.id, OffReason::HookException)
            .unwrap_or(false);
        if turned || !self.arming().kept(&definition.id) {
            let mut states = self.states.borrow_mut();
            match states.0.iter_mut().find(|(id, _)| id == &definition.id) {
                Some(held) => held.1 = ArmingState::Off,
                None => states.0.push((definition.id.clone(), ArmingState::Off)),
            }
            return;
        }
        if let Some(key @ Value::Str(_)) = record.map(|record| field(record, "interruption_id")) {
            let mut skipped = self.skipped.borrow_mut();
            if skipped.len() >= NOTED_LIMIT {
                skipped.clear();
            }
            skipped.insert((definition.id.clone(), key_value(key)));
        }
    }

    /// Whether `(capability, record)` is passed over (K8).
    pub(crate) fn is_skipped(&self, capability: &str, key: &str) -> bool {
        self.skipped
            .borrow()
            .contains(&(capability.to_owned(), key.to_owned()))
    }

    /// `wants(point)`: whether a capability registered at `point` is on or watched now.
    pub fn wants(&self, point: Point) -> bool {
        let definitions = self.registry.at(point);
        if definitions.is_empty() {
            return false;
        }
        let states = self.states(false, &[]);
        definitions
            .iter()
            .any(|definition| states.state_of(&definition.id) != ArmingState::Off)
    }

    fn noted_once(&self, key: String) -> bool {
        let mut noted = self.noted.borrow_mut();
        if noted.contains(&key) {
            return false;
        }
        if noted.len() >= NOTED_LIMIT {
            noted.clear();
        }
        noted.insert(&key)
    }

    /// `_once(code, definition, point, answer, record)`: one journal line per capability, point, answer and record in a
    /// process. `word` is `_word(answer, point)`.
    pub(crate) fn once(
        &self,
        code: JournalCode,
        definition: &CapabilityDef,
        point: Point,
        word: &str,
        record: Option<&Value>,
    ) -> Py<()> {
        let key = record.map_or_else(|| "None".to_owned(), key_of);
        let noted = format!(
            "o{}\u{0}{}\u{0}{}\u{0}{}\u{0}{}",
            code.as_str(),
            definition.id,
            point.as_str(),
            word,
            key
        );
        if !self.noted_once(noted) {
            return Ok(());
        }
        caught(self.state.note(
            &Value::Str(code.as_str().into()),
            &Value::Str(definition.id.as_str().into()),
            &Value::Null,
            &Value::Null,
            &Value::Str(point.as_str().into()),
            &Value::Str(word.into()),
            &Value::Float(self.now()),
        ))?;
        Ok(())
    }

    /// `_paired(code, definition, point, other, record, reason=None)`: once per record, about the capability `other`.
    pub(crate) fn paired(
        &self,
        code: JournalCode,
        definition: &CapabilityDef,
        point: Point,
        other: &str,
        record: &Value,
        reason: Option<&str>,
    ) -> Py<()> {
        let noted = format!(
            "p{}\u{0}{}\u{0}{}\u{0}{}\u{0}{}",
            code.as_str(),
            definition.id,
            point.as_str(),
            other,
            key_of(record)
        );
        if !self.noted_once(noted) {
            return Ok(());
        }
        caught(self.state.note(
            &Value::Str(code.as_str().into()),
            &Value::Str(definition.id.as_str().into()),
            &reason.map_or(Value::Null, |reason| Value::Str(reason.into())),
            &Value::Null,
            &Value::Str(point.as_str().into()),
            &Value::Str(other.into()),
            &Value::Float(self.now()),
        ))?;
        Ok(())
    }

    /// The code of `definition` called with `call`, its cell borrowed for the call alone (a code made here if it is
    /// not yet; one that cannot be made, or is already being called on this thread, is one that raised).
    pub(crate) fn call<R>(
        &self,
        definition: &CapabilityDef,
        call: impl FnOnce(&mut dyn Code) -> Result<R, Raised>,
    ) -> Result<R, Raised> {
        let code = self.code_of(definition)?;
        let mut borrowed = self.borrowed(&definition.id, &code)?;
        call(borrowed.code.as_mut())
    }

    /// An optional hook of `definition`'s code (`_own(code, name)`): None where the code has none. Making the code
    /// raises as `_own(self._code_of(definition), ...)` does.
    pub(crate) fn call_own<R>(
        &self,
        definition: &CapabilityDef,
        call: impl FnOnce(&mut dyn Code) -> Option<Result<R, Raised>>,
    ) -> Result<Option<Result<R, Raised>>, Raised> {
        let code = self.code_of(definition)?;
        let mut borrowed = self.borrowed(&definition.id, &code)?;
        Ok(call(borrowed.code.as_mut()))
    }

    /// `code` borrowed for one call. A call of the same code already on this thread is Python's RecursionError; one on
    /// another thread - which let the GIL go while SQLite or the state's lock made it wait ([`outside_the_gil`]) - is
    /// waited for, outside the GIL, where Python would run the two interleaved: never a raise that trips the capability
    /// for a call that merely waits.
    fn borrowed<'a>(&'a self, capability: &str, code: &'a CodeCell) -> Result<Calling<'a>, Raised> {
        let me = std::thread::current().id();
        loop {
            if let Some(found) = code.try_borrow_mut() {
                self.calling.borrow_mut().push((capability.to_owned(), me));
                return Ok(Calling {
                    code: found,
                    calling: &self.calling,
                    released: &self.released,
                    capability: capability.to_owned(),
                });
            }
            let elsewhere = self
                .calling
                .borrow()
                .iter()
                .rev()
                .find(|(id, _)| id == capability)
                .is_some_and(|(_, thread)| *thread != me);
            if !elsewhere {
                return Err(Raised::new("RecursionError"));
            }
            self.released.wait();
        }
    }
}

/// A code's cell borrowed for one call, and which thread is in it (`Runtime::borrowed`).
struct Calling<'a> {
    code: MutexGuard<'a, Box<dyn Code>>,
    calling: &'a Kept<Vec<(String, ThreadId)>>,
    released: &'a Releases,
    capability: String,
}

impl Drop for Calling<'_> {
    fn drop(&mut self) {
        let me = std::thread::current().id();
        let mut calling = self.calling.borrow_mut();
        if let Some(at) = calling
            .iter()
            .rposition(|(id, thread)| *id == self.capability && *thread == me)
        {
            calling.remove(at);
        }
        drop(calling);
        self.released.signal();
    }
}

/// A single generation for the runtime. A release of a different slot
/// also wakes waiters, which retry their own slot under the turn.
#[derive(Default)]
struct Releases {
    generation: Mutex<u64>,
    changed: Condvar,
}

impl Releases {
    fn wait(&self) {
        // Still under the turn, so no call can finish between the failed
        // try and this snapshot. Never take the slot while outside the turn.
        let seen = *self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        outside_the_gil(|| {
            let mut now = self
                .generation
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            while *now == seen {
                now = self
                    .changed
                    .wait(now)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        });
    }

    fn signal(&self) {
        let mut generation = self
            .generation
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *generation = generation.wrapping_add(1);
        drop(generation);
        self.changed.notify_all();
    }
}
