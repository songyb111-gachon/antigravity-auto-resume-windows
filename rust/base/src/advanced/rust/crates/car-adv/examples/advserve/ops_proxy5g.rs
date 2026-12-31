//! advserve's calls and worlds of seat proxy5g (completion part 5, the codes withheld before: wake_for_reset,
//! idle_update_check, crash_restart, usage_analytics), forwarded by advproxy's `proxy5g_*.py`.
//!
//! The four codes the runtime makes are ASKED now (refused.rs): every hand is asked of the test as the reference's own
//! code reads it off itself - `code._timer`, `code._start`, `code._run`, `code._managed`, `code._installed`,
//! `code._log`, `code._stop`, `code._notify`, `code._homes`, `code._source`, `code._clock`, `code._local` - through
//! `{"ask": "world", "seam": "p5g_<hand>", ...}`. A hand the test set none of answers `{"__unset__": true}`, and the
//! hand is then refused.rs's refusing one: no waitable timer, no power setting, no named event, no registry, no
//! process, no thread, no Codex home of this PC is ever reached here. A thread the reference would start (the watch,
//! the check) is the test's `start(target)`: the target crosses as a number the test runs back (`target.run`).
//!
//! Call `p5g` with `method`:
//!
//! * `target.run` - a target a test's `start` was handed, run now (nested inside the ask that handed it, or later).
//! * `waketimer.new` / `.set` / `.cancel` / `.close` / `.allowed` / `.on_battery` / `.due` / `waketimer.filetime` -
//!   win/waketimer's WakeTimer over the test's `kernel` and `power`, asked (`p5g_kernel`, `p5g_power`), or the
//!   refusing ones where it handed none.
//! * `wake.anchor_due` - `WakeForReset._anchor_due(wake, now)` on a test's own object: its `_scoped` stands in.
//! * `update.run_check` / `update.new` / `.bind` / `.check` / `.line` / `.offered` - engine.updatecheck's run_check
//!   over the test's hands (its patched `pwsh.executable`, `os.environ`, `subprocess.Popen`) and a test's own
//!   IdleUpdateCheck; `update.offer` / `.said` / `.encode` / `.decode` / `.english` / `.script_of` its rules.
//! * `analytics.new` / `.bind` / `.ingest` / `.tick` - a test's own UsageAnalytics, its hands asked.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::capabilities::{Code, Raised, Said};
use car_adv::engine::analytics::{self, ProjectSource, UsageAnalytics};
use car_adv::engine::supervise::{Bound, CrashRestart, Flag};
use car_adv::engine::updatecheck::{self, Answered, CheckHands, Checking, IdleUpdateCheck};
use car_adv::engine::wake::{Timer, WakeForReset};
use car_adv_platform::win::stopflag;
use car_adv_platform::win::stopflag::StopFlag;
use car_adv_platform::win::waketimer;
use car_adv_platform::win::waketimer::WakeTimer;
use car_config::Paths;
use car_machine::json::{Map, Value};
use car_machine::localclock::{LocalClock, Tm};
use car_machine::pyval::truthy;
use car_platform::wake::{
    Call, EventKernel, Handle, PowerSettings, Raised as PlatformRaised, Scheme, TimerKernel,
};

use crate::proxied::int;
use crate::refused;
use crate::wire::{self, field, text, word};
use crate::{Fault, list};

// ------------------------------------------------------------------ asking

const UNSET: &str = "__unset__";

fn unset(found: &Value) -> bool {
    matches!(field(found, UNSET), Value::Bool(true))
}

/// A hand of `capability`'s code in `session`'s world (the runtime's, or a forwarder's own).
#[derive(Clone)]
pub(crate) struct Hand {
    session: i64,
    capability: String,
}

impl Hand {
    fn new(session: i64, capability: &str) -> Hand {
        Hand {
            session,
            capability: capability.to_owned(),
        }
    }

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

fn number(found: &Value) -> Option<f64> {
    match found {
        Value::Int(whole) => whole.as_i64().map(|each| each as f64),
        Value::Float(each) => Some(*each),
        _ => None,
    }
}

fn whole(found: &Value) -> i64 {
    match found {
        Value::Int(whole) => whole.as_i64().unwrap_or(0),
        Value::Bool(flag) => i64::from(*flag),
        _ => 0,
    }
}

fn one(name: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(name.into(), value);
    Value::Object(map)
}

fn leak(class: &str) -> &'static str {
    Box::leak(class.to_owned().into_boxed_str())
}

fn fault(raised: Raised) -> Fault {
    Fault::class(&raised.class)
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A home no state can ever be made in: a folder under this program's own file, which cannot be created.
fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from("advserve.exe"))
        .join("proxy5g")
        .to_string_lossy()
        .into_owned()
}

fn paths_of(line: &Value) -> Result<Paths, Fault> {
    let home = word(field(line, "home")).map_or_else(nowhere, str::to_owned);
    crate::ops_proxy4a::paths_for(&home)
}

fn session_of(line: &Value) -> i64 {
    whole(field(line, "session"))
}

// ------------------------------------------------------------------ the targets a test's `start` is handed

type Target = Box<dyn FnOnce() + Send>;

static TARGETS: Mutex<Vec<(i64, Target)>> = Mutex::new(Vec::new());
static NEXT_TARGET: AtomicI64 = AtomicI64::new(0);

/// `start(target)` asked of the test (`p5g_start`): the target kept by number for the test to run back; none set, the
/// refused start (no thread of advserve's).
fn asked_start(hand: Hand) -> impl Fn(Target) -> Result<(), Raised> + Send + Sync + 'static {
    move |target: Target| {
        let number = NEXT_TARGET.fetch_add(1, Ordering::SeqCst) + 1;
        lock(&TARGETS).push((number, target));
        let found = hand.ask("p5g_start", vec![int(number)]);
        let taken_back = |number: i64| {
            let mut held = lock(&TARGETS);
            held.iter()
                .position(|(each, _)| *each == number)
                .map(|at| held.remove(at).1)
        };
        match found {
            Ok(found) if unset(&found) => {
                let target = taken_back(number);
                match target {
                    Some(target) => refused::refused_start(target),
                    None => Ok(()),
                }
            }
            Ok(_) => Ok(()),
            Err(raised) => {
                drop(taken_back(number));
                Err(raised)
            }
        }
    }
}

fn run_target(number: i64) -> Value {
    let target = {
        let mut held = lock(&TARGETS);
        held.iter()
            .position(|(each, _)| *each == number)
            .map(|at| held.remove(at).1)
    };
    if let Some(target) = target {
        target();
    }
    Value::Null
}

// ------------------------------------------------------------------ wake_for_reset

/// `code._timer` asked: `due`, `set(at)`, `cancel()`, `allowed()`; none set, refused.rs's NoTimer.
struct AskedTimer {
    hand: Hand,
    refused: refused::NoTimer,
}

impl AskedTimer {
    fn asked(&self, method: &str, args: Vec<Value>) -> Result<Option<Value>, Raised> {
        let mut all = vec![text(method)];
        all.extend(args);
        let found = self.hand.ask("p5g_timer", all)?;
        Ok((!unset(&found)).then_some(found))
    }
}

impl Timer for AskedTimer {
    fn due(&self) -> Option<f64> {
        match self.asked("due", Vec::new()) {
            Ok(Some(found)) => number(&found),
            Ok(None) => self.refused.due(),
            Err(_) => None,
        }
    }
    fn set(&mut self, at: f64) -> Result<bool, Raised> {
        match self.asked("set", vec![Value::Float(at)])? {
            Some(found) => Ok(truthy(&found)),
            None => self.refused.set(at),
        }
    }
    fn cancel(&mut self) -> Result<bool, Raised> {
        match self.asked("cancel", Vec::new())? {
            Some(found) => Ok(truthy(&found)),
            None => self.refused.cancel(),
        }
    }
    fn allowed(&mut self) -> Result<bool, Raised> {
        match self.asked("allowed", Vec::new())? {
            Some(found) => Ok(matches!(found, Value::Bool(true))),
            None => self.refused.allowed(),
        }
    }
}

/// wake_for_reset's code with its timer and its watch's start asked of the test.
pub fn wake_world(paths: &Paths, session: i64, capability: &str) -> Box<dyn Code> {
    let hand = Hand::new(session, capability);
    Box::new(WakeForReset::new(
        paths.clone(),
        Some(Box::new(AskedTimer {
            hand: hand.clone(),
            refused: refused::NoTimer,
        })),
        Some(Box::new(asked_start(hand))),
    ))
}

// ------------------------------------------------------------------ win/waketimer over the test's kernel

/// kernel32 as the test's `kernel` answers it (`p5g_kernel`): each call as the reference makes it through ctypes.
struct AskedKernel {
    hand: Hand,
}

impl AskedKernel {
    fn call(&self, method: &str, args: Vec<Value>) -> Call<Value> {
        let mut all = vec![text(method)];
        all.extend(args);
        self.hand.ask("p5g_kernel", all).map_err(|_| PlatformRaised)
    }
}

fn handle_of(found: &Value) -> Handle {
    match found {
        Value::Int(whole) => whole.as_i64().map_or(0, |each| each as Handle),
        // a truthy answer of another kind is a handle all the same; a falsy one is none
        other if truthy(other) => 1,
        _ => 0,
    }
}

impl TimerKernel for AskedKernel {
    fn create_waitable_timer(&mut self, access: u32) -> Call<Handle> {
        self.call("create", vec![Value::from(i64::from(access))])
            .map(|found| handle_of(&found))
    }
    fn set_waitable_timer(
        &mut self,
        handle: Handle,
        due: i64,
        period: i32,
        resume: bool,
    ) -> Call<bool> {
        self.call(
            "set",
            vec![
                Value::from(handle as i64),
                Value::from(due),
                Value::from(i64::from(period)),
                Value::Bool(resume),
            ],
        )
        .map(|found| truthy(&found))
    }
    fn cancel_waitable_timer(&mut self, handle: Handle) -> Call<bool> {
        self.call("cancel", vec![Value::from(handle as i64)])
            .map(|found| truthy(&found))
    }
    fn close_handle(&mut self, handle: Handle) -> Call<bool> {
        self.call("close", vec![Value::from(handle as i64)])
            .map(|found| truthy(&found))
    }
    fn system_power_status(&mut self) -> Call<Option<u8>> {
        self.call("status", Vec::new()).map(|found| match found {
            Value::Null => None,
            other => Some(whole(&other) as u8),
        })
    }
    fn local_free(&mut self, scheme: &Scheme) -> Call<()> {
        self.call("free", vec![Value::from(scheme.pointer as i64)])
            .map(|_| ())
    }
}

/// powrprof as the test's `power` answers it (`p5g_power`).
struct AskedPower {
    hand: Hand,
}

fn code_of(found: &Value) -> u32 {
    match found {
        Value::Int(whole) => u32::from(whole.as_i64() != Some(0)),
        _ => 1,
    }
}

impl PowerSettings for AskedPower {
    fn active_scheme(&mut self) -> Call<(u32, Option<Scheme>)> {
        let found = self
            .hand
            .ask("p5g_power", vec![text("scheme")])
            .map_err(|_| PlatformRaised)?;
        let parts = list(&found);
        let code = code_of(parts.first().unwrap_or(&Value::Null));
        let scheme = match parts.get(1) {
            Some(Value::Int(pointer)) => Some(Scheme {
                pointer: pointer.as_i64().unwrap_or(0) as usize,
                guid: 0,
            }),
            _ => None,
        };
        Ok((code, scheme))
    }
    fn read_value_index(
        &mut self,
        dc: bool,
        scheme: &Scheme,
        subgroup: u128,
        setting: u128,
    ) -> Call<(u32, u32)> {
        let found = self
            .hand
            .ask(
                "p5g_power",
                vec![
                    text("read"),
                    Value::Bool(dc),
                    Value::from(scheme.pointer as i64),
                    text(&format!("{subgroup:032x}")),
                    text(&format!("{setting:032x}")),
                ],
            )
            .map_err(|_| PlatformRaised)?;
        let parts = list(&found);
        let read = code_of(parts.first().unwrap_or(&Value::Null));
        let value = whole(parts.get(1).unwrap_or(&Value::Null)) as u32;
        Ok((read, value))
    }
}

thread_local! {
    static TIMERS: RefCell<HashMap<i64, WakeTimer>> = RefCell::new(HashMap::new());
    static UPDATES: RefCell<HashMap<i64, IdleUpdateCheck>> = RefCell::new(HashMap::new());
    static ANALYTICS: RefCell<HashMap<i64, UsageAnalytics>> = RefCell::new(HashMap::new());
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = TIMERS.with(|held| held.borrow_mut().remove(&session));
    drop(gone);
    let gone = UPDATES.with(|held| held.borrow_mut().remove(&session));
    drop(gone);
    let gone = ANALYTICS.with(|held| held.borrow_mut().remove(&session));
    drop(gone);
    let gone = FLAGS.with(|held| held.borrow_mut().remove(&session));
    drop(gone);
}

/// `act(timer)` with the forwarder's timer taken out while its kernel is asked, then put back.
fn with_timer(session: i64, act: impl FnOnce(&mut WakeTimer) -> Value) -> Result<Value, Fault> {
    let mut timer = TIMERS
        .with(|held| held.borrow_mut().remove(&session))
        .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such timer"))?;
    let found = act(&mut timer);
    TIMERS.with(|held| held.borrow_mut().insert(session, timer));
    Ok(found)
}

fn due_value(due: Option<f64>) -> Value {
    due.map_or(Value::Null, Value::Float)
}

fn waketimer_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        // `WakeTimer(kernel=..., power=...)`: car-adv's, each one the test handed asked, the other refused
        "new" => {
            let kernel: Box<dyn TimerKernel> = if matches!(field(line, "kernel"), Value::Bool(true))
            {
                Box::new(AskedKernel {
                    hand: Hand::new(session, "waketimer"),
                })
            } else {
                Box::new(refused::NoKernel)
            };
            let power: Box<dyn PowerSettings> = if matches!(field(line, "power"), Value::Bool(true))
            {
                Box::new(AskedPower {
                    hand: Hand::new(session, "waketimer"),
                })
            } else {
                Box::new(refused::NoPower)
            };
            TIMERS.with(|held| {
                held.borrow_mut()
                    .insert(session, WakeTimer::new(kernel, power))
            });
            Ok(Value::Null)
        }
        "set" => {
            let at = number(
                &list(field(line, "args"))
                    .first()
                    .cloned()
                    .unwrap_or(Value::Null),
            )
            .ok_or_else(|| Fault::class("TypeError"))?;
            with_timer(session, |timer| Value::Bool(timer.set(at)))
        }
        "cancel" => with_timer(session, |timer| Value::Bool(timer.cancel())),
        "close" => with_timer(session, |timer| {
            timer.close();
            Value::Null
        }),
        "allowed" => with_timer(session, |timer| Value::Bool(timer.allowed())),
        "on_battery" => {
            let found = with_timer(session, |timer| match timer.on_battery() {
                Ok(flag) => Value::Bool(flag),
                Err(PlatformRaised) => Value::Null,
            })?;
            match found {
                Value::Null => Err(Fault::class("OSError")),
                found => Ok(found),
            }
        }
        "due" => with_timer(session, |timer| due_value(timer.due)),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such waketimer method",
        )),
    }
}

// ------------------------------------------------------------------ win/stopflag over the test's kernel

/// kernel32 as the test's `kernel` answers it (`p5g_events`): each call as the reference makes it through ctypes.
struct AskedEvents {
    hand: Hand,
}

impl AskedEvents {
    fn call(&self, method: &str, args: Vec<Value>) -> Call<Value> {
        let mut all = vec![text(method)];
        all.extend(args);
        self.hand.ask("p5g_events", all).map_err(|_| PlatformRaised)
    }
}

impl EventKernel for AskedEvents {
    fn create_event(&mut self, manual_reset: bool, initial: bool, name: &str) -> Call<Handle> {
        self.call(
            "create",
            vec![Value::Bool(manual_reset), Value::Bool(initial), text(name)],
        )
        .map(|found| handle_of(&found))
    }
    fn open_event(&mut self, access: u32, inherit: bool, name: &str) -> Call<Handle> {
        self.call(
            "open",
            vec![
                Value::from(i64::from(access)),
                Value::Bool(inherit),
                text(name),
            ],
        )
        .map(|found| handle_of(&found))
    }
    fn wait_for_single_object(&mut self, handle: Handle, millis: u32) -> Call<u32> {
        let found = self.call(
            "wait",
            vec![Value::from(handle as i64), Value::from(i64::from(millis))],
        )?;
        // `== WAIT_OBJECT_0`: an answer that is no whole number is never 0
        Ok(match &found {
            Value::Int(whole) => whole.as_i64().map_or(u32::MAX, |each| each as u32),
            _ => u32::MAX,
        })
    }
    fn close_handle(&mut self, handle: Handle) -> Call<bool> {
        self.call("close", vec![Value::from(handle as i64)])
            .map(|found| truthy(&found))
    }
}

thread_local! {
    static FLAGS: RefCell<HashMap<i64, StopFlag>> = RefCell::new(HashMap::new());
}

fn with_flag(session: i64, act: impl FnOnce(&mut StopFlag) -> Value) -> Result<Value, Fault> {
    let mut flag = FLAGS
        .with(|held| held.borrow_mut().remove(&session))
        .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such stop flag"))?;
    let found = act(&mut flag);
    FLAGS.with(|held| held.borrow_mut().insert(session, flag));
    Ok(found)
}

fn stopflag_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    let state_dir = word(field(line, "state_dir"))
        .unwrap_or_default()
        .to_owned();
    match name {
        // `event_name(paths)`: core's StopEvent name of the state folder, car-adv's
        "event_name" => stopflag::event_name(&state_dir)
            .map(|named| text(&named))
            .map_err(|_| Fault::class("AdapterError")),
        // `StopFlag(paths, kernel=...)`: car-adv's, its calls asked of the test's kernel, or refused.rs's NoEvents
        "new" => {
            let kernel: Box<dyn EventKernel> = if matches!(field(line, "kernel"), Value::Bool(true))
            {
                Box::new(AskedEvents {
                    hand: Hand::new(session, "stopflag"),
                })
            } else {
                Box::new(refused::NoEvents)
            };
            let flag =
                StopFlag::new(&state_dir, kernel).map_err(|_| Fault::class("AdapterError"))?;
            FLAGS.with(|held| held.borrow_mut().insert(session, flag));
            Ok(Value::Null)
        }
        "hold" => with_flag(session, |flag| Value::Bool(flag.hold())),
        "signalled" => with_flag(session, |flag| Value::Bool(flag.signalled())),
        "wait" => {
            let seconds =
                number(field(line, "seconds")).ok_or_else(|| Fault::class("TypeError"))?;
            with_flag(session, |flag| Value::Bool(flag.wait(seconds)))
        }
        "release" => with_flag(session, |flag| {
            flag.release();
            Value::Null
        }),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such stopflag method",
        )),
    }
}

/// `supervise.view(runtime)`: car-adv's over what the runtime says (`armed`) and its logs folder, the process asked
/// of the test (`p5g_process_there`: core's `codexstart._process_there` as the test has it).
fn supervise_view(line: &Value) -> Result<Value, Fault> {
    let hand = Hand::new(session_of(line), "crash_restart");
    let armed = matches!(field(line, "armed"), Value::Bool(true));
    let logs = word(field(line, "logs_dir")).unwrap_or_default().to_owned();
    let there = |pid: i64| {
        hand.ask("p5g_process_there", vec![Value::from(pid)])
            .is_ok_and(|found| truthy(&found))
    };
    Ok(car_adv_control::surfaces::supervised::view(
        armed,
        Path::new(&logs),
        &there,
    ))
}

// ------------------------------------------------------------------ crash_restart

/// `code._stop` asked: `hold()`, `signalled()`, `wait(seconds)`; none set, refused.rs's NoFlag.
struct AskedFlag {
    hand: Hand,
    refused: refused::NoFlag,
}

impl AskedFlag {
    fn asked(&self, method: &str, args: Vec<Value>) -> Result<Option<Value>, Raised> {
        let mut all = vec![text(method)];
        all.extend(args);
        let found = self.hand.ask("p5g_stop", all)?;
        Ok((!unset(&found)).then_some(found))
    }
}

impl Flag for AskedFlag {
    fn hold(&mut self) -> Result<(), Raised> {
        match self.asked("hold", Vec::new())? {
            Some(_) => Ok(()),
            None => self.refused.hold(),
        }
    }
    fn signalled(&mut self) -> Result<bool, Raised> {
        match self.asked("signalled", Vec::new())? {
            Some(found) => Ok(truthy(&found)),
            None => self.refused.signalled(),
        }
    }
    fn wait(&mut self, seconds: f64) -> Result<bool, Raised> {
        match self.asked("wait", vec![Value::Float(seconds)])? {
            Some(found) => Ok(truthy(&found)),
            None => self.refused.wait(seconds),
        }
    }
}

/// crash_restart's code with its stop event and its notice asked of the test.
pub fn restart_world(paths: &Paths, session: i64, capability: &str) -> Box<dyn Code> {
    let hand = Hand::new(session, capability);
    let notice = hand.clone();
    Box::new(CrashRestart::new(
        paths.clone(),
        Some(Box::new(AskedFlag {
            hand,
            refused: refused::NoFlag,
        })),
        Some(Box::new(move |paths: &Paths| {
            let found = notice.ask("p5g_notify", Vec::new())?;
            if unset(&found) {
                return refused::refused_notice(paths);
            }
            Ok(truthy(&found))
        })),
    ))
}

// ------------------------------------------------------------------ idle_update_check

/// run_check's hands as the test has them (`p5g_exe`, `p5g_environ`, `p5g_popen`): its patched `pwsh.executable`,
/// its `os.environ`, its patched `subprocess.Popen` - an unpatched one is no PowerShell and no process here.
struct AskedHands {
    hand: Hand,
}

struct AskedChecking {
    hand: Hand,
    number: i64,
}

fn from_hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .filter_map(|at| u8::from_str_radix(text.get(2 * at..2 * at + 2)?, 16).ok())
        .collect()
}

impl Checking for AskedChecking {
    fn communicate(&mut self, seconds: f64) -> Result<(Value, Vec<u8>), Option<Raised>> {
        let found = self
            .hand
            .ask(
                "p5g_communicate",
                vec![int(self.number), Value::Float(seconds)],
            )
            .map_err(Some)?;
        if matches!(field(&found, "late"), Value::Bool(true)) {
            return Err(None);
        }
        Ok((
            field(&found, "code").clone(),
            from_hex(word(field(&found, "printed")).unwrap_or_default()),
        ))
    }
    fn leave(self: Box<Self>) {
        let _ = self.hand.ask("p5g_leave", vec![int(self.number)]);
    }
}

impl CheckHands for AskedHands {
    fn executable(&self) -> Result<Option<String>, Raised> {
        Ok(word(&self.hand.ask("p5g_exe", Vec::new())?).map(str::to_owned))
    }
    fn environment(&self) -> Result<Vec<(OsString, OsString)>, Raised> {
        Ok(list(&self.hand.ask("p5g_environ", Vec::new())?)
            .iter()
            .filter_map(|pair| {
                let pair = list(pair);
                Some((
                    OsString::from(word(pair.first()?)?),
                    OsString::from(word(pair.get(1)?)?),
                ))
            })
            .collect())
    }
    fn start(
        &self,
        argv: &[String],
        environment: Vec<(OsString, OsString)>,
    ) -> Result<Box<dyn Checking>, Option<Raised>> {
        let found = self
            .hand
            .ask(
                "p5g_popen",
                vec![
                    Value::Array(argv.iter().map(|each| text(each)).collect()),
                    Value::Array(
                        environment
                            .iter()
                            .map(|(name, value)| {
                                Value::Array(vec![
                                    text(&name.to_string_lossy()),
                                    text(&value.to_string_lossy()),
                                ])
                            })
                            .collect(),
                    ),
                ],
            )
            .map_err(Some)?;
        if matches!(field(&found, "not_started"), Value::Bool(true)) {
            return Err(None);
        }
        Ok(Box::new(AskedChecking {
            hand: self.hand.clone(),
            number: whole(field(&found, "process")),
        }))
    }
}

fn reason(said: &Value) -> &'static str {
    match word(said).unwrap_or_default() {
        updatecheck::MISSING => updatecheck::MISSING,
        updatecheck::NOT_STARTED => updatecheck::NOT_STARTED,
        updatecheck::RUNNING => updatecheck::RUNNING,
        other => leak(other),
    }
}

fn answered_of(found: &Value) -> Result<Answered, Raised> {
    match found {
        Value::Null => Ok(None),
        Value::Array(items) if items.len() == 2 => Ok(Some((
            items[0].clone(),
            word(&items[1]).unwrap_or_default().to_owned(),
        ))),
        _ => Err(Raised::new("TypeError")),
    }
}

fn answered_out(answered: &Answered) -> Value {
    match answered {
        None => Value::Null,
        Some((code, printed)) => Value::Array(vec![code.clone(), text(printed)]),
    }
}

/// The check as `_check` makes it (`p5g_run`): the test's `_run`, or the module's `run_check` as the test has it - a
/// patch of it called with `said`, else car-adv's over the test's hands.
fn asked_check(hand: Hand) -> updatecheck::CheckWith {
    Box::new(
        move |script: &Path, home: &str, said: &mut Vec<&'static str>| {
            let found = hand.ask("p5g_run", vec![text(&script.to_string_lossy()), text(home)])?;
            if matches!(field(&found, "own"), Value::Bool(true)) {
                let hands = AskedHands { hand: hand.clone() };
                return updatecheck::run_check_with(
                    &hands,
                    script,
                    home,
                    updatecheck::CHECK_SECONDS,
                    said,
                );
            }
            for each in list(field(&found, "said")) {
                said.push(reason(&each));
            }
            answered_of(field(&found, "answered"))
        },
    )
}

fn update_code(paths: &Paths, hand: Hand) -> IdleUpdateCheck {
    let managed = hand.clone();
    let installed = hand.clone();
    let log = hand.clone();
    IdleUpdateCheck::with_check(
        paths.clone(),
        asked_check(hand.clone()),
        Box::new(move || {
            let found = managed.ask("p5g_managed", Vec::new())?;
            if unset(&found) {
                return refused::refused_managed();
            }
            Ok(found)
        }),
        Box::new(asked_start(hand)),
        Box::new(move || installed.ask("p5g_installed", Vec::new())),
        Box::new(move |line: &str| log.ask("p5g_log", vec![text(line)]).map(|_| ())),
    )
}

/// idle_update_check's code with its check, switch, start, version and log asked of the test.
pub fn update_world(paths: &Paths, session: i64, capability: &str) -> Box<dyn Code> {
    Box::new(update_code(paths, Hand::new(session, capability)))
}

fn with_update(session: i64) -> Result<IdleUpdateCheck, Fault> {
    UPDATES
        .with(|held| held.borrow().get(&session).cloned())
        .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such update check"))
}

fn offered(found: Option<(String, bool)>) -> Value {
    found.map_or(Value::Null, |(version, prerelease)| {
        Value::Array(vec![text(&version), Value::Bool(prerelease)])
    })
}

fn update_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    let args = list(field(line, "args"));
    let at = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
    match name {
        "offer" => Ok(offered(updatecheck::offer(
            &at(0),
            word(&at(1)).unwrap_or_default(),
        ))),
        "said" => {
            let answered = answered_of(&at(0)).map_err(fault)?;
            let why = word(&at(1)).map(|each| reason(&text(each)));
            Ok(text(&updatecheck::said(&answered, why)))
        }
        "english" => Ok(text(&updatecheck::english(
            word(&at(0)).unwrap_or_default(),
        ))),
        "encode" => Ok(updatecheck::encode(&at(0)).map_or(Value::Null, Value::from)),
        "decode" => Ok(offered(updatecheck::decode(&at(0)))),
        "script_of" => Ok(text(
            &updatecheck::script_of(&paths_of(line)?).to_string_lossy(),
        )),
        // `run_check(script, home, seconds, said)` over the test's hands: what it answered, and why it did not
        "run_check" => {
            let seconds =
                number(field(line, "seconds")).ok_or_else(|| Fault::class("TypeError"))?;
            let mut said = Vec::new();
            let hands = AskedHands {
                hand: Hand::new(session, "idle_update_check"),
            };
            let answered = updatecheck::run_check_with(
                &hands,
                Path::new(word(field(line, "script")).unwrap_or_default()),
                word(field(line, "home_text")).unwrap_or_default(),
                seconds,
                &mut said,
            )
            .map_err(fault)?;
            let mut out = Map::new();
            out.insert("answered".into(), answered_out(&answered));
            out.insert(
                "said".into(),
                Value::Array(said.iter().map(|each| text(each)).collect()),
            );
            Ok(Value::Object(out))
        }
        // `IdleUpdateCheck(paths, run=..., managed=..., start=..., installed=..., log=...)`: car-adv's, every hand
        // asked of the forwarder as the runtime's code asks the test
        "new" => {
            let code = update_code(&paths_of(line)?, Hand::new(session, "idle_update_check"));
            UPDATES.with(|held| held.borrow_mut().insert(session, code));
            Ok(Value::Null)
        }
        "bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, "idle_update_check")?;
            with_update(session)?.bind_to(Bound::of(binding));
            Ok(Value::Null)
        }
        "check" => {
            with_update(session)?.check();
            Ok(Value::Null)
        }
        "line" => Ok(with_update(session)?
            .line()
            .map_or(Value::Null, |line| text(&line))),
        "offered" => Ok(offered(with_update(session)?.offered())),
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such update method",
        )),
    }
}

// ------------------------------------------------------------------ usage_analytics

/// `code._source(home)` asked (`p5g_source`): the object it made, asked its `project_key(thread)`.
struct AskedSource {
    hand: Hand,
    object: i64,
}

impl ProjectSource for AskedSource {
    fn project_key(&mut self, thread: &str) -> Result<Value, Raised> {
        self.hand
            .ask("p5g_project", vec![int(self.object), text(thread)])
    }
}

/// `code._local(seconds)` asked (`p5g_local`) at each read: its struct_time's fields; none set, car-platform's local
/// clock (the reference's default, `time.localtime`).
struct AskedLocal {
    hand: Hand,
}

impl LocalClock for AskedLocal {
    fn localtime(&self, seconds: f64) -> car_machine::pyval::Py<Tm> {
        let found = self
            .hand
            .ask("p5g_local", vec![Value::Float(seconds)])
            .map_err(|raised| leak(&raised.class))?;
        if unset(&found) {
            return car_platform::localclock::Crt.localtime(seconds);
        }
        let parts = list(&found);
        let at = |index: usize| match parts.get(index) {
            Some(Value::Int(number)) => number.as_i64().ok_or("OverflowError"),
            _ => Err("TypeError"),
        };
        Ok(Tm {
            year: at(0)?,
            mon: at(1)?,
            mday: at(2)?,
            hour: at(3)?,
            min: at(4)?,
            sec: at(5)?,
            wday: at(6)?,
        })
    }

    fn mktime(
        &self,
        year: i64,
        mon: i64,
        mday: i64,
        hour: i64,
        min: i64,
        sec: i64,
    ) -> car_machine::pyval::Py<f64> {
        // `read` reads the local day only; a test's `local` is `time.gmtime`-shaped and has no mktime
        car_platform::localclock::Crt.mktime(year, mon, mday, hour, min, sec)
    }
}

fn analytics_code(hand: Hand) -> UsageAnalytics {
    let homes = hand.clone();
    let source = hand.clone();
    let clock = hand.clone();
    let bytes = hand.clone();
    UsageAnalytics::new(
        Box::new(move || {
            let found = homes.ask("p5g_homes", Vec::new())?;
            if unset(&found) {
                return refused::refused_homes();
            }
            Ok(list(&found)
                .iter()
                .filter_map(|each| word(each).map(str::to_owned))
                .collect())
        }),
        Box::new(move |home: &str| {
            let found = source.ask("p5g_source", vec![text(home)])?;
            if unset(&found) {
                // core's LocalSource of the home the test's homes named (car-codex's), as the reference's default
                return analytics::local_source(home);
            }
            Ok(Box::new(AskedSource {
                hand: source.clone(),
                object: whole(field(&found, "object")),
            }) as Box<dyn ProjectSource>)
        }),
        Box::new(move || match clock.ask("p5g_clock", Vec::new()) {
            Ok(found) if unset(&found) => analytics::monotonic(),
            Ok(found) => number(&found).unwrap_or(f64::NAN),
            Err(_) => f64::NAN,
        }),
        Box::new(AskedLocal { hand }),
        Arc::new(car_codex::system::PolicyOs),
    )
    // the module's PASS_BYTES as the test has it at each pass (`p5g_pass_bytes`)
    .with_pass_bytes(Box::new(move || {
        match &bytes.ask("p5g_pass_bytes", Vec::new()) {
            Ok(Value::Int(found)) => found
                .as_i64()
                .unwrap_or(car_adv_codex::codex::tokens::PASS_BYTES),
            _ => car_adv_codex::codex::tokens::PASS_BYTES,
        }
    }))
}

/// usage_analytics' code with its homes, source and clocks asked of the test.
pub fn analytics_world(_paths: &Paths, session: i64, capability: &str) -> Box<dyn Code> {
    Box::new(analytics_code(Hand::new(session, capability)))
}

fn with_analytics(session: i64) -> Result<UsageAnalytics, Fault> {
    ANALYTICS
        .with(|held| held.borrow().get(&session).cloned())
        .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such analytics code"))
}

fn analytics_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        // `UsageAnalytics(paths, homes=..., source=..., clock=..., local=...)`: each hand the test handed asked
        "new" => {
            let code = analytics_code(Hand::new(session, "usage_analytics"));
            ANALYTICS.with(|held| held.borrow_mut().insert(session, code));
            Ok(Value::Null)
        }
        "bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, "usage_analytics")?;
            with_analytics(session)?.bind_to(Bound::of(binding));
            Ok(Value::Null)
        }
        "ingest" => with_analytics(session)?
            .ingest()
            .map(|()| Value::Null)
            .map_err(fault),
        "tick" => match with_analytics(session)?.ticked().map_err(fault)? {
            Said::Defer => Ok(one("defer", Value::Bool(true))),
            _ => Ok(one("errand", Value::Bool(true))),
        },
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such analytics method",
        )),
    }
}

// ------------------------------------------------------------------ the calls

/// `WakeForReset._anchor_due(wake, now)` of a test's own object: a WakeForReset of car-adv's bound to that object's
/// `_scoped` (asked by name, `armed`, `options_of`, `stamped_of`), every other hand refused.
fn anchor_due(line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    let now = number(field(line, "now")).ok_or_else(|| Fault::class("TypeError"))?;
    let code = WakeForReset::new(
        paths_of(line)?,
        Some(Box::new(refused::NoTimer)),
        Some(Box::new(refused::refused_start)),
    );
    code.bind_to(Bound::of(crate::ops_proxy4a::standin_binding(
        session,
        "wake_for_reset",
    )?));
    Ok(code.anchor_due_now(now).unwrap_or(Value::Null))
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default();
    match method.split_once('.') {
        Some(("target", "run")) => Ok(run_target(whole(field(line, "number")))),
        Some(("waketimer", "filetime")) => {
            let seconds =
                number(field(line, "seconds")).ok_or_else(|| Fault::class("TypeError"))?;
            waketimer::filetime_exact(seconds)
                .map(|digits| text(&digits))
                .map_err(Fault::class)
        }
        Some(("waketimer", name)) => waketimer_call(name, line),
        Some(("wake", "anchor_due")) => anchor_due(line),
        Some(("stopflag", name)) => stopflag_call(name, line),
        Some(("supervise", "view")) => supervise_view(line),
        Some(("update", name)) => update_call(name, line),
        Some(("analytics", name)) => analytics_call(name, line),
        _ => Err(Fault::new("AttributeError", "advproxy: no such p5g method")),
    }
}

/// A shipped code's own method a test calls on the runtime's code (worlds.py RustCode `METHODS`): wake_for_reset's
/// `look()`; None for any other.
pub fn code_call(code: &mut dyn Code, method: &str) -> Option<Result<Value, Fault>> {
    if method != "look" {
        return None;
    }
    let wake = code.as_any()?.downcast_mut::<WakeForReset>()?;
    Some(wake.look().map(Value::Bool).map_err(fault))
}
