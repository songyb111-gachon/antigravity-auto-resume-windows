//! The worlds of the shipped codes (maintainer Q3 (c), completion part 1): what a code made by car-adv's own `make` reads of
//! the outside world - Codex's home and files, the app's channel, the backend and its sessions, the settings' locale -
//! asked back of the test, each seam by its name (`{"ask": "world", "capability", "seam", "args"}`). The test answers
//! with the reference's own function for it at the time of the ask (tests/rustdiff/advproxy/worlds.py), so what a test
//! patched or set on the code (`code._stop = ...`, `patch.object(inuse, "home", ...)`) is what car-adv meets; what the
//! code decides is car-adv's.
//!
//! A shipped code this module makes no world for is car-adv's `capabilities::make`; the world those reach (the usage
//! family's installed one) is [`refusing`] here, so nothing in this process ever reaches this PC's Codex.

use std::cell::RefCell;
use std::sync::Arc;

use car_adv::capabilities::{Code, Raised};
use car_adv::engine::emptyreply::{LookWorld, Looks, Unreadable};
use car_adv::engine::goal::{GoalSeen, GoalWorld};
use car_adv::engine::markerfree::Open;
use car_adv::engine::promptqueue::TurnRunning;
use car_adv::engine::usage::{self, CodexReads, MeterBackend, TurnSeen};
use car_adv::engine::{credits, resetmessage, usagestop};
use car_adv_codex::codex::inuse::Looked;
use car_adv_codex::codex::ipc::{Gate, GateRaised};
use car_adv_codex::codex::lineage::Child;
use car_adv_codex::codex::session::{Channel, SessionError};
use car_adv_codex::codex::turns::Turn;
use car_adv_policy::assessment::M2bWord;
use car_adv_policy::registry::CapabilityDef;
use car_adv_policy::statement::Catalogs;
use car_config::Paths;
use car_machine::json::Value;

use crate::proxied::int;
use crate::wire::{self, field, text, word};

// ------------------------------------------------------------------ the gates a seam is handed

thread_local! {
    /// The gates of the seams being asked, innermost last: a test's `with gate() as permitted` enters and leaves the
    /// one its ask was handed, by number (`{"call": "gate"}`), while that ask waits.
    static GATES: RefCell<Vec<*mut (dyn Gate + 'static)>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn with_gate<R>(gate: &mut dyn Gate, body: impl FnOnce(i64) -> R) -> R {
    let pointer: *mut (dyn Gate + '_) = gate;
    // SAFETY: the pointer is used only by `gate_call`, from a request read while `body` waits for its answer - inside
    // this call, where `gate` is borrowed - and it is taken off the stack before this returns.
    let pointer: *mut (dyn Gate + 'static) = unsafe { std::mem::transmute(pointer) };
    let number = GATES.with(|gates| {
        let mut gates = gates.borrow_mut();
        gates.push(pointer);
        gates.len() as i64 - 1
    });
    let found = body(number);
    GATES.with(|gates| gates.borrow_mut().truncate(number as usize));
    found
}

/// `{"call": "gate", "gate": n, "method": "enter" | "exit"}`: the gate a waiting seam was handed, entered or left.
pub fn gate_call(number: i64, method: &str) -> Result<Value, String> {
    let pointer = GATES.with(|gates| gates.borrow().get(number as usize).copied());
    let Some(pointer) = pointer else {
        return Err("no such gate".to_owned());
    };
    // SAFETY: see `with_gate` - the gate is alive and borrowed for the ask this request is made inside.
    let gate = unsafe { &mut *pointer };
    match method {
        "enter" => gate.enter().map_err(|GateRaised| "Exception".to_owned()),
        "exit" => gate
            .exit()
            .map(|()| Value::Null)
            .map_err(|GateRaised| "Exception".to_owned()),
        _ => Err("AttributeError".to_owned()),
    }
}

// ------------------------------------------------------------------ asking

#[derive(Clone)]
struct Asker {
    session: i64,
    capability: String,
}

impl Asker {
    fn ask(&self, seam: &str, args: Vec<Value>) -> Result<Value, Raised> {
        wire::ask(
            "world",
            vec![
                ("session", int(self.session)),
                ("capability", text(&self.capability)),
                ("seam", text(seam)),
                ("args", Value::Array(args)),
            ],
        )
    }
}

fn leak(class: &str) -> &'static str {
    Box::leak(class.to_owned().into_boxed_str())
}

fn strings(found: &Value) -> Vec<String> {
    match found {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| word(item).map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn number(found: &Value) -> Option<f64> {
    match found {
        Value::Int(whole) => whole.as_i64().map(|each| each as f64),
        Value::Float(each) => Some(*each),
        _ => None,
    }
}

// ------------------------------------------------------------------ Codex's files: Turns and LocalSource, the test's

struct AskCodex(Asker);

impl CodexReads for AskCodex {
    fn running(&self, home: &str, _paths: &Paths) -> Result<Vec<String>, Raised> {
        Ok(strings(&self.0.ask("running", vec![text(home)])?))
    }
    fn latest(&self, home: &str, thread: &str) -> Result<Option<TurnSeen>, Raised> {
        let found = self.0.ask("latest", vec![text(home), text(thread)])?;
        if matches!(found, Value::Null) {
            return Ok(None);
        }
        Ok(Some(TurnSeen {
            status: word(field(&found, "status")).unwrap_or_default().to_owned(),
            ordinal: field(&found, "ordinal").clone(),
            turn_id: field(&found, "turn_id").clone(),
        }))
    }
    fn between(
        &self,
        home: &str,
        thread: &str,
        after: &Value,
        before: &Value,
    ) -> Result<i64, Raised> {
        let found = self.0.ask(
            "between",
            vec![text(home), text(thread), after.clone(), before.clone()],
        )?;
        Ok(number(&found).map_or(0, |each| each as i64))
    }
    fn source(&self, home: &str) -> Result<(), Raised> {
        self.0.ask("source", vec![text(home)]).map(|_| ())
    }
    fn source_latest(
        &self,
        home: &str,
        thread: &str,
        widened: bool,
    ) -> Result<Option<Value>, Raised> {
        let found = self.0.ask(
            "source_latest",
            vec![text(home), text(thread), Value::Bool(widened)],
        )?;
        Ok((!matches!(found, Value::Null)).then_some(found))
    }
}

// ------------------------------------------------------------------ the app's channel: ipc's stop and start

struct AskIpc(Asker);

impl AskIpc {
    fn turn(
        &self,
        seam: &str,
        one: &Value,
        two: &Value,
        gate: &mut dyn Gate,
    ) -> Result<String, Raised> {
        with_gate(gate, |number| {
            let found = self
                .0
                .ask(seam, vec![one.clone(), two.clone(), int(number)])?;
            Ok(word(&found).unwrap_or_default().to_owned())
        })
    }
}

impl usagestop::Ipc for AskIpc {
    fn stop_turn(
        &self,
        thread: &Value,
        turn_id: &Value,
        gate: &mut dyn Gate,
    ) -> Result<String, Raised> {
        self.turn("stop_turn", thread, turn_id, gate)
    }
    fn start_turn(
        &self,
        thread: &Value,
        text_: &Value,
        gate: &mut dyn Gate,
    ) -> Result<String, Raised> {
        self.turn("start_turn", thread, text_, gate)
    }
}

// ------------------------------------------------------------------ objects the test's world made: a backend, a session

struct AskObject {
    asker: Asker,
    object: i64,
}

impl AskObject {
    fn asked(&self, method: &str, args: Vec<Value>) -> Result<Value, Raised> {
        self.asker.ask(
            "object",
            vec![int(self.object), text(method), Value::Array(args)],
        )
    }
}

fn object_number(found: &Value) -> i64 {
    match field(found, "object") {
        Value::Int(whole) => whole.as_i64().unwrap_or(0),
        _ => 0,
    }
}

impl Looked for AskObject {
    fn codex_exe(&self) -> Option<String> {
        self.asked("codex_exe", Vec::new())
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }
    fn served_elsewhere(&self) -> Vec<String> {
        self.asked("served_elsewhere", Vec::new())
            .map(|found| strings(&found))
            .unwrap_or_default()
    }
}

impl MeterBackend for AskObject {
    fn app_identity(&mut self) -> Result<Option<Value>, Raised> {
        let found = self.asked("app_identity", Vec::new())?;
        Ok((!matches!(found, Value::Null)).then_some(found))
    }
    fn app_look(&self) -> Option<String> {
        self.asked("app_look", Vec::new())
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }
    fn compatible(&mut self) -> Result<(), Raised> {
        self.asked("compatible", Vec::new()).map(|_| ())
    }
}

/// A session's answer: its value, or `{"__session_error__": class, "code", "method"}` - the reference's own raise.
fn session_answer(found: Result<Value, Raised>) -> Result<Value, SessionError> {
    let found = found.map_err(|raised| SessionError::Raised(leak(&raised.class)))?;
    let said = field(&found, "__session_error__");
    let Some(class) = word(said) else {
        return Ok(found);
    };
    Err(match class {
        "SessionRefused" => SessionError::Refused,
        "AdapterError" => {
            SessionError::Adapter(leak(word(field(&found, "code")).unwrap_or("adapter")))
        }
        "RefusedByCodex" => SessionError::ByCodex {
            method: word(field(&found, "method")).unwrap_or_default().to_owned(),
            code: number(field(&found, "number")).map(|each| each as i64),
        },
        other => SessionError::Raised(leak(other)),
    })
}

impl Channel for AskObject {
    fn enter(&mut self) -> Result<(), SessionError> {
        session_answer(self.asked("__enter__", Vec::new())).map(|_| ())
    }
    fn submit(&mut self, method: &str, params: Option<Value>) -> Result<i64, SessionError> {
        let found = session_answer(
            self.asked("submit", vec![text(method), params.unwrap_or(Value::Null)]),
        )?;
        Ok(number(&found).map_or(0, |each| each as i64))
    }
    fn receive(
        &mut self,
        method: &str,
        sequence: i64,
        params: Option<&Value>,
    ) -> Result<Value, SessionError> {
        session_answer(self.asked(
            "receive",
            vec![
                text(method),
                int(sequence),
                params.cloned().unwrap_or(Value::Null),
            ],
        ))
    }
    /// `session.call(method, params)` asked whole (seat proxy4a2): the reference's code calls `call`, which a test's own
    /// session may have alone (test_advanced_usage's `Session`); advproxy answers a session with none as its
    /// `receive(method, submit(method, params), params)`, which is the reference Session's own `call`.
    fn call(&mut self, method: &str, params: Option<Value>) -> Result<Value, SessionError> {
        session_answer(self.asked("call", vec![text(method), params.unwrap_or(Value::Null)]))
    }
    fn drain_events(&mut self) -> Vec<Value> {
        self.asked("drain_events", Vec::new())
            .ok()
            .and_then(|v| v.into_array().ok())
            .unwrap_or_default()
    }
    fn exit(&mut self) {
        let _ = self.asked("__exit__", Vec::new());
    }
}

// ------------------------------------------------------------------ the usage family's world

fn catalogs_of(session: i64, folder: &str) -> Arc<Catalogs> {
    Arc::new(Catalogs::new(
        folder.to_owned(),
        Box::new(move || {
            crate::ask_value(session, "language")
                .ok()
                .and_then(|found| word(&found).map(str::to_owned))
                .unwrap_or_else(|| "en".to_owned())
        }),
    ))
}

/// What a code of the usage family reads (engine/usage.py, usagestop.py, credits.py, resetmessage.py), every seam
/// asked of the test for `capability`.
pub fn usage_world(session: i64, capability: &str, catalogs: &str) -> usage::World {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let (locale, home, backend, open, keys, switched) = (
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
    );
    usage::World {
        catalogs: catalogs_of(session, catalogs),
        clock: Arc::new(car_platform::localclock::Crt),
        locale: Arc::new(move |_: &Paths| match &locale.ask("locale", Vec::new()) {
            Ok(Value::Str(found)) => Ok(found.as_str().unwrap_or_default().to_owned()),
            _ => Err(()),
        }),
        codex: Arc::new(AskCodex(asker.clone())),
        home: Arc::new(move |_: &Paths| {
            let found = home.ask("home", Vec::new())?;
            Ok(word(&found).unwrap_or_default().to_owned())
        }),
        backend: Arc::new(move |_: &Paths| {
            let found = backend.ask("backend", Vec::new())?;
            Ok(Box::new(AskObject {
                asker: backend.clone(),
                object: object_number(&found),
            }) as Box<dyn MeterBackend>)
        }),
        open: Arc::new(move |_: &Paths, named: &str| {
            let found = session_answer(open.ask("open", vec![text(named)]))?;
            Ok(Box::new(AskObject {
                asker: open.clone(),
                object: object_number(&found),
            }) as Box<dyn Channel>)
        }),
        keys: Arc::new(move || {
            keys.ask("key", Vec::new())
                .ok()
                .and_then(|found| word(&found).map(str::to_owned))
                .unwrap_or_default()
        }),
        switched: Arc::new(move |_: &Paths| {
            switched
                .ask("switched", Vec::new())
                .ok()
                .and_then(|found| number(&found))
        }),
        ipc: Arc::new(AskIpc(asker)),
    }
}

/// The world `install_world` is given at the start: every seam refuses (no home, no backend, no session, the app's
/// channel answering no), so a code made with car-adv's defaults never reaches this PC's Codex from here.
pub fn refusing() -> usage::World {
    struct Refuse;
    impl CodexReads for Refuse {
        fn running(&self, _: &str, _: &Paths) -> Result<Vec<String>, Raised> {
            Err(Raised::new("TurnsUnavailable"))
        }
        fn latest(&self, _: &str, _: &str) -> Result<Option<TurnSeen>, Raised> {
            Err(Raised::new("TurnsUnavailable"))
        }
        fn between(&self, _: &str, _: &str, _: &Value, _: &Value) -> Result<i64, Raised> {
            Err(Raised::new("TurnsUnavailable"))
        }
        fn source(&self, _: &str) -> Result<(), Raised> {
            Err(Raised::new("SourceError"))
        }
        fn source_latest(&self, _: &str, _: &str, _: bool) -> Result<Option<Value>, Raised> {
            Err(Raised::new("SourceError"))
        }
    }
    impl usagestop::Ipc for Refuse {
        fn stop_turn(&self, _: &Value, _: &Value, _: &mut dyn Gate) -> Result<String, Raised> {
            Ok("refused".to_owned())
        }
        fn start_turn(&self, _: &Value, _: &Value, _: &mut dyn Gate) -> Result<String, Raised> {
            Ok("refused".to_owned())
        }
    }
    usage::World {
        catalogs: Arc::new(Catalogs::new("locales", Box::new(|| "en".to_owned()))),
        clock: Arc::new(car_platform::localclock::Crt),
        locale: Arc::new(|_: &Paths| Err(())),
        codex: Arc::new(Refuse),
        home: Arc::new(|_: &Paths| Err(Raised::new("AdapterError"))),
        backend: Arc::new(|_: &Paths| Err(Raised::new("AdapterError"))),
        open: Arc::new(|_: &Paths, _: &str| Err(SessionError::Adapter("backend_unavailable"))),
        keys: Arc::new(String::new),
        // car-adv's own `_switched_at` over the saved accounts of a home of the run's temp tree (proxy5c2); none read
        // elsewhere
        switched: Arc::new(crate::ops_proxy5c::switched_at),
        ipc: Arc::new(Refuse),
    }
}

/// A shipped capability's code with its world asked of the test, for the families this module serves; `None` for
/// any other (car-adv's own `capabilities::make` makes it).
pub fn make(
    definition: &CapabilityDef,
    paths: &Paths,
    session: i64,
    catalogs: &str,
) -> Option<Option<Box<dyn Code>>> {
    let world = || usage_world(session, &definition.id, catalogs);
    let made: Box<dyn Code> = match definition.id.as_str() {
        "usage_meter" => {
            let meter = usage::UsageMeter::new(paths.clone(), world());
            // seat proxy4a2: the test's `code._app_running`, asked at each look (None where it set none)
            let asker = Asker {
                session,
                capability: definition.id.clone(),
            };
            meter.set_app_running(Some(Arc::new(move || {
                match asker.ask("app_running", Vec::new()) {
                    Ok(Value::Bool(found)) => Some(found),
                    _ => None,
                }
            })));
            Box::new(meter)
        }
        "usage_wrap_up" => Box::new(usage::UsageWrapUp::new(paths.clone(), world())),
        "usage_pause" => Box::new(usagestop::UsageStop::new(paths.clone(), world())),
        "reset_message" => Box::new(resetmessage::ResetMessage::new(paths.clone(), world().open)),
        "empty_response" => {
            return Some(car_adv::engine::emptyreply::make_with(
                paths,
                look_world(session, &definition.id, catalogs),
            ));
        }
        // seat proxy4a2: the failed turn's items read of the Codex home the test told (its `plug.codex(...)`, kept in
        // car-adv's registry by advproxy's `inuse.tell`) - nothing where none was told, as the reference's `_items`
        "unknown_failure_budget" => {
            return Some(car_adv::engine::admitted::make_unknown_failure_budget_with(
                paths,
                told_items(&paths.home),
            ));
        }
        // seat proxy4a2: keep_going's looks are empty_response's (its Codex home, turns and plan), asked of the test
        "keep_going" => {
            return Some(car_adv::engine::keepgoing::make_with(
                paths,
                look_world(session, &definition.id, catalogs),
            ));
        }
        "subagent_parent" => {
            return Some(car_adv::engine::subagent::make_with(
                paths,
                look_world(session, &definition.id, catalogs),
            ));
        }
        "goal_continuation" => {
            return Some(car_adv::engine::goal::make_with(
                paths,
                goal_world(session, &definition.id),
            ));
        }
        // seat proxy5a2: marker_free's session asked of the test - the code's `_session()`: a test's patched one, its
        // `_open`, else the reference's default over the guarded `inuse.backend` (advproxy proxy5a2_goal.py)
        "marker_free_continuation" => {
            return Some(car_adv::engine::markerfree::make_with(
                paths,
                open_of(session, &definition.id),
            ));
        }
        // seat proxy5a: the run kinds' session, follower, app look, turns and unheld look asked of the test (the code's
        // `_open`, `follower`, `_app`, `_turns`, `_unheld`; ops_proxy5a.rs `run_world`) - none set, none reached
        "headless_run" => {
            return Some(car_adv::engine::headless::make_with(
                paths,
                crate::ops_proxy5a::run_world(session, &definition.id),
            ));
        }
        "compact_continue" => {
            return Some(car_adv::engine::compact::make_with(
                paths,
                crate::ops_proxy5a::run_world(session, &definition.id),
            ));
        }
        "model_fallback" => {
            return Some(car_adv::engine::fallback::make_with(
                paths,
                crate::ops_proxy5a::run_world(session, &definition.id),
            ));
        }
        // seat proxy5g: the four codes withheld before, every hand asked of the test (ops_proxy5g.rs) - a hand it set
        // none of is refused.rs's refusing one
        "wake_for_reset" => crate::ops_proxy5g::wake_world(paths, session, &definition.id),
        "idle_update_check" => crate::ops_proxy5g::update_world(paths, session, &definition.id),
        "crash_restart" => crate::ops_proxy5g::restart_world(paths, session, &definition.id),
        "usage_analytics" => crate::ops_proxy5g::analytics_world(paths, session, &definition.id),
        // seat proxy5h: core's records and the turn history asked of the test (ops_proxy5h.rs `power_code`)
        "power_after_tasks" => crate::ops_proxy5h::power_code(paths, session, &definition.id),
        // seat proxy5i: open_to_send's five hands asked of the test (ops_proxy5i.rs `open_world`): the reference
        // module's as the test replaced them, one it did not replace answering as the bare world
        "open_to_send" => {
            return Some(car_adv::engine::opentarget::make_with(
                paths,
                crate::ops_proxy5i::open_world(session, &definition.id),
            ));
        }
        "start_with_codex" => Box::new(start_world(paths, session, &definition.id)),
        "stop_hook_continuation" => {
            return Some(crate::ops_proxy5e_hook::stop_hook(paths, session));
        }
        // seat proxy5e2: the shipped report flow, its hands asked of the test (ops_proxy5e_flow.rs `shipped`)
        "compat_report" => return Some(crate::ops_proxy5e_flow::shipped(paths, session)),
        "open_codex_button" => Box::new(button_world(paths, session, &definition.id)),
        // seat proxy5c: account_switch's read, salt, hold and record asked of the test (ops_proxy5c.rs)
        "account_switch" => return Some(crate::ops_proxy5c::account_world(paths, session)),
        // seat proxy4b4: the status feed's start asked of the test (`code._launch`, else its patched start_due)
        "status_feed" => Box::new(car_adv::engine::feed::StatusFeed::new(
            paths.clone(),
            feed_launch(session, &definition.id),
        )),
        // seat proxy5b2: the resident's mutex and start asked of the test (`code._running`, `code._launch`)
        "push_notices" => return Some(crate::ops_proxy5b3::push(paths, session, &definition.id)),
        "local_api" | "telegram_remote" => {
            return Some(crate::ops_proxy5b3::resident(
                paths,
                session,
                &definition.id,
            ));
        }
        // seat proxy4a: every hand of window_anchor asked of the test (worlds_proxy4a.rs)
        "window_anchor" => Box::new(crate::worlds_proxy4a::anchor_world(
            paths,
            session,
            &definition.id,
        )),
        // seat proxy5a3: the chat channel's session asked of the test - the code's `channel._open` the test set, else the
        // reference's default over the guarded `inuse.backend` (advproxy proxy5a3_chat.py)
        "codex_chat" => {
            return Some(car_adv::engine::chat::make_with(
                paths,
                open_of(session, &definition.id),
            ));
        }
        "prompt_queue" => {
            let (open, running) = queue_world(session, &definition.id);
            return Some(car_adv::engine::promptqueue::make_with(
                paths, open, running,
            ));
        }
        // seat proxy5f3: steer_send's looks and its one write asked of the test (ops_proxy5f3.rs)
        "steer_send" => {
            return Some(crate::ops_proxy5f3::steer_code(
                paths,
                session,
                &definition.id,
            ));
        }
        // seat proxy5k: every hand of fleet_view asked of the test, its file calls too (ops_proxy5k.rs)
        "fleet_view" => crate::ops_proxy5k::fleet_world(paths, session),
        "reset_credit" => {
            let made = world();
            Box::new(credits::ResetCredit::new(
                paths.clone(),
                made.open,
                made.keys,
            ))
        }
        _ => return None,
    };
    Some(Some(made))
}

// ------------------------------------------------------------------ the continuation family's worlds (step 2)

/// Seat proxy5a: the session object `found` (`{"object": n}`) the test kept for `session`'s world of `capability`, as
/// a channel - every call asked of it as the world's objects are (`seam: "object"`).
pub fn channel_of(session: i64, capability: &str, found: &Value) -> Box<dyn Channel> {
    Box::new(AskObject {
        asker: Asker {
            session,
            capability: capability.to_owned(),
        },
        object: object_number(found),
    })
}

/// A session's answer as the world says it: the object, or the reference's raise (`__session_error__`).
pub fn session_of_answer(
    found: Result<Value, car_adv::capabilities::Raised>,
) -> Result<Value, SessionError> {
    session_answer(found)
}

/// A session the test's world opened (`{"ask": "world", "seam": "session"}`): the reference's own `_session()` of the
/// code - the test's patched one, or `Session(inuse.backend(paths), capability=...)`.
fn ask_session(asker: &Asker, named: &str) -> Result<Box<dyn Channel>, SessionError> {
    let found = session_answer(asker.ask("session", vec![text(named)]))?;
    Ok(Box::new(AskObject {
        asker: asker.clone(),
        object: object_number(&found),
    }))
}

fn ask_open(asker: &Asker) -> car_adv::engine::markerfree::Open {
    let asker = asker.clone();
    Arc::new(std::sync::Mutex::new(Box::new(move |named: &str| {
        ask_session(&asker, named).map_err(|_| ())
    })))
}

/// seat proxy5a2: the session opener of a code a test made itself (its forwarder is its own world), asked as the
/// runtime's code's is (`{"ask": "world", "seam": "session"}`).
pub fn open_of(session: i64, capability: &str) -> car_adv::engine::markerfree::Open {
    ask_open(&Asker {
        session,
        capability: capability.to_owned(),
    })
}

/// seat proxy5a2: a session object of the test's own, kept by its forwarder as number `object` (the `object` seam).
pub fn object_of(session: i64, capability: &str, object: i64) -> Box<dyn Channel> {
    Box::new(AskObject {
        asker: Asker {
            session,
            capability: capability.to_owned(),
        },
        object,
    })
}

fn words_of(session: i64, catalogs: &str) -> car_adv::engine::emptyreply::Words {
    let catalogs = catalogs_of(session, catalogs);
    Arc::new(
        move |key: &str, locale: Option<&str>, fields: &[(&str, String)]| {
            catalogs.text(key, locale, fields).ok().flatten()
        },
    )
}

pub(crate) fn turn_of(found: &Value) -> Turn {
    let kinds = match field(found, "kinds") {
        Value::Object(map) => map
            .iter()
            .map(|(kind, count)| {
                (
                    kind.as_str().unwrap_or_default().to_owned(),
                    number(count).unwrap_or(0.0) as i64,
                )
            })
            .collect(),
        _ => Vec::new(),
    };
    Turn {
        turn_id: word(field(found, "turn_id")).unwrap_or_default().to_owned(),
        status: word(field(found, "status")).unwrap_or_default().to_owned(),
        errored: car_machine::pyval::truthy(field(found, "errored")),
        completed_at: number(field(found, "completed_at")).map(|at| at as i64),
        final_agent: car_machine::pyval::truthy(field(found, "final_agent")),
        ordinal: match field(found, "ordinal") {
            Value::Int(whole) => whole.as_i64().map_or(0, i128::from),
            other => number(other).unwrap_or(0.0) as i128,
        },
        kinds,
        started_at: match field(found, "started_at") {
            Value::Null => None,
            other => Some(other.clone()),
        },
    }
}

/// The continuation family's reads of the Codex home, each asked of the test (`look`: the reference's `Turns`,
/// `Goals`, `LocalSource` and `Lineage` of the code's home); any raise is unreadable, as the reference's `except`.
struct AskLooks(Asker);

impl AskLooks {
    fn look(&self, method: &str, args: Vec<Value>) -> Result<Value, Unreadable> {
        let mut all = vec![text(method)];
        all.extend(args);
        self.0.ask("look", all).map_err(|_| Unreadable)
    }
}

impl Looks for AskLooks {
    fn recent(&self, since: f64) -> Result<Vec<Value>, Unreadable> {
        Ok(self
            .look("recent", vec![Value::Float(since)])?
            .into_array()
            .unwrap_or_default())
    }
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, Unreadable> {
        let found = self.look("latest", vec![thread_id.clone()])?;
        Ok((!matches!(found, Value::Null)).then(|| turn_of(&found)))
    }
    fn between(&self, thread_id: &Value, after: &Value, before: &Value) -> Result<i64, Unreadable> {
        let found = self.look(
            "between",
            vec![thread_id.clone(), after.clone(), before.clone()],
        )?;
        Ok(number(&found).unwrap_or(0.0) as i64)
    }
    fn plan_statuses(&self, thread_id: &Value) -> Result<Option<Vec<String>>, Unreadable> {
        match self.look("plan_statuses", vec![thread_id.clone()])? {
            Value::Null => Ok(None),
            found => Ok(Some(strings(&found))),
        }
    }
    fn goal(&self, thread_id: &Value) -> Result<Option<String>, Unreadable> {
        let found = self.look("goal", vec![thread_id.clone()])?;
        Ok(word(&found).map(str::to_owned))
    }
    fn own(&self, thread_id: &Value, widened: bool) -> Result<bool, Unreadable> {
        let found = self.look("own", vec![thread_id.clone(), Value::Bool(widened)])?;
        Ok(car_machine::pyval::truthy(&found))
    }
    fn children(&self, parent: &Value) -> Result<Vec<Child>, Unreadable> {
        match &self.look("children", vec![parent.clone()])? {
            Value::Array(items) => Ok(items
                .iter()
                .map(|child| Child {
                    thread_id: word(field(child, "thread_id"))
                        .unwrap_or_default()
                        .to_owned(),
                    turn_id: field(child, "turn_id").clone(),
                    status: field(child, "status").clone(),
                    category: field(child, "category").clone(),
                })
                .collect()),
            _ => Ok(Vec::new()),
        }
    }
}

/// unknown_failure_budget's one seam (seat proxy4a2): `LocalSource(told home).turn_item_counts(thread, turn)` of the
/// Codex home the watcher told for `home` (car-adv `inuse::told`), counts only; None where none was told, where either
/// id is no text, or where the read fails (the reference's `except Exception: return None`).
pub fn told_items(home: &str) -> car_adv::engine::admitted::Items {
    let home = home.to_owned();
    Arc::new(move |thread: &Value, turn: &Value| {
        let Some((_, codex_home)) = car_adv_codex::codex::inuse::told(Some(&home)) else {
            return Value::Null;
        };
        let (Some(thread), Some(turn)) = (word(thread), word(turn)) else {
            return Value::Null;
        };
        let Ok(source) = car_codex::source::LocalSource::new(
            car_adv_codex::codex::home::codex_os(),
            &codex_home,
            None,
        ) else {
            return Value::Null;
        };
        match source.turn_item_counts(thread, turn) {
            Ok(Some(counts)) => Value::Object(counts),
            _ => Value::Null,
        }
    })
}

/// empty_response's and subagent_parent's world: their looks and the catalogs' words.
pub fn look_world(session: i64, capability: &str, catalogs: &str) -> LookWorld {
    LookWorld {
        looks: Arc::new(AskLooks(Asker {
            session,
            capability: capability.to_owned(),
        })),
        words: words_of(session, catalogs),
    }
}

/// goal_continuation's world: the code's own `_session()`, its `_goal`, `_m2b` and `clock`, each the test's.
pub fn goal_world(session: i64, capability: &str) -> GoalWorld {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let (goals, m2b, clock) = (asker.clone(), asker.clone(), asker.clone());
    GoalWorld {
        open: ask_open(&asker),
        goal: Arc::new(move |thread: &Value| {
            let found = goals.ask("goal_read", vec![thread.clone()]).ok()?;
            if matches!(found, Value::Null) {
                return None;
            }
            Some(GoalSeen {
                goal_id: word(field(&found, "goal_id"))
                    .unwrap_or_default()
                    .to_owned(),
                status: word(field(&found, "status")).unwrap_or_default().to_owned(),
            })
        }),
        m2b: Arc::new(move || {
            M2bWord::of_pass(
                m2b.ask("m2b", Vec::new())
                    .map(|found| car_machine::pyval::truthy(&found))
                    .unwrap_or(false),
            )
        }),
        clock: Arc::new(move || {
            clock
                .ask("clock", Vec::new())
                .ok()
                .and_then(|found| number(&found))
                .unwrap_or(0.0)
        }),
        // v0.6.26's tests have no seam for the Goal try (seat GF2): nothing is tried, as the reference.
        held: Arc::new(|_| None),
        engine: Arc::new(|| None),
        tries: None,
    }
}

/// prompt_queue's session and its `turn_in_progress(paths, thread_id)`, the test's.
pub fn queue_world(session: i64, capability: &str) -> (Open, TurnRunning) {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let running = asker.clone();
    (
        ask_open(&asker),
        Arc::new(move |thread: &Value| {
            match running.ask("turn_in_progress", vec![thread.clone()]) {
                Ok(Value::Bool(found)) => Some(found),
                _ => None,
            }
        }),
    )
}

// ------------------------------------------------------------------ the codes S7.3a2 made (seat proxy3, step 2)

/// The class a Python raise names, as the OSError car-platform's spawn reports (`os_class`'s kinds, reversed).
fn os_error(class: &str) -> Option<std::io::Error> {
    use std::io::ErrorKind;
    let kind = match class {
        "FileNotFoundError" => ErrorKind::NotFound,
        "PermissionError" => ErrorKind::PermissionDenied,
        "FileExistsError" => ErrorKind::AlreadyExists,
        "IsADirectoryError" => ErrorKind::IsADirectory,
        "OSError" | "ConnectionError" | "BlockingIOError" | "InterruptedError"
        | "NotADirectoryError" | "ProcessLookupError" | "TimeoutError" | "ChildProcessError" => {
            ErrorKind::Other
        }
        _ => return None,
    };
    Some(std::io::Error::from(kind))
}

/// start_with_codex's world: `pwsh.executable()` and `pwsh.run(script, values, timeout=...)` asked of the test at the
/// time of the ask, so the test's patch of core's `pwsh` is what car-adv's route meets. The test answers with its patch
/// alone: an unpatched `pwsh` is no PowerShell there (advproxy worlds.py), so nothing here runs PowerShell or WMI.
pub fn start_world(
    paths: &Paths,
    session: i64,
    capability: &str,
) -> car_adv::capabilities::codexstart::StartWithCodex {
    use car_platform::pwsh::{PowerShellError, RunError};
    use car_platform::spawn::SpawnError;
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let available = asker.clone();
    car_adv::capabilities::codexstart::StartWithCodex::with(
        paths.clone(),
        Arc::new(move |script, values, timeout| {
            let mut named = car_machine::json::Map::new();
            for (name, value) in values {
                named.insert(
                    car_machine::json::Str::new(name),
                    value.map_or(Value::Null, text),
                );
            }
            match asker.ask(
                "pwsh_run",
                vec![
                    text(script),
                    Value::Object(named),
                    Value::Float(timeout.as_secs_f64()),
                ],
            ) {
                Ok(found) => match &found {
                    Value::Int(whole) => Ok(whole.as_i64().unwrap_or(-1) as i32),
                    _ => Err(RunError::PowerShell(PowerShellError(
                        "pwsh.run answered no exit code",
                    ))),
                },
                Err(raised) if raised.class == "TimeoutExpired" => {
                    Err(RunError::Spawn(SpawnError::Timeout))
                }
                Err(raised) => match os_error(&raised.class) {
                    Some(error) => Err(RunError::Spawn(SpawnError::Os(error))),
                    None => Err(RunError::PowerShell(PowerShellError(leak(&raised.class)))),
                },
            }
        }),
        Arc::new(move || {
            available
                .ask("pwsh_available", Vec::new())
                .map(|found| car_machine::pyval::truthy(&found))
                .unwrap_or(false)
        }),
    )
}

/// open_codex_button's world: the registry read and the clock, the test's (`code._read`, `code._clock`); with no read
/// of the test's the read refuses, as a key that cannot be opened - this PC's registry is never read here.
pub fn button_world(
    paths: &Paths,
    session: i64,
    capability: &str,
) -> car_adv_control::control::opencodex::OpenCodexButton {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let clock = asker.clone();
    car_adv_control::control::opencodex::OpenCodexButton::new(
        paths,
        Some(Arc::new(move |root: &str, path: &str, value: &str| {
            asker
                .ask("registry_read", vec![text(root), text(path), text(value)])
                .map(|found| matches!(found, Value::Bool(true)))
                .map_err(|_| ())
        })),
        Some(Arc::new(move || {
            clock
                .ask("button_clock", Vec::new())
                .ok()
                .and_then(|found| number(&found))
                .unwrap_or(0.0)
        })),
    )
}

/// The status feed's `_launch(paths, now)` (seat proxy4b4): asked of the test (advproxy seam `p4b4_feed_launch`) - the
/// code's `_launch` it set, else `launch.start_due(paths, now, "--feed")` as it patched it; nothing is started here.
fn feed_launch(session: i64, capability: &str) -> car_adv::engine::feed::Launch {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    Arc::new(move |_paths: &Paths, now: f64| {
        asker
            .ask("p4b4_feed_launch", vec![Value::Float(now)])
            .is_ok_and(|found| matches!(found, Value::Bool(true)))
    })
}
