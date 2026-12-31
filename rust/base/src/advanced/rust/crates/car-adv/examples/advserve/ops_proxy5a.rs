//! advserve's calls of seat proxy5a (the engine families, completion part 5), forwarded by advproxy's `proxy5a_*.py`.
//! Call `p5a` with `method`:
//!
//! * `tokens.file_key` / `tokens.rollouts` / `tokens.unchanged` / `tokens.read` - car-adv's `codex::tokens` over the
//!   test's own Codex home (`proxy5a_tokens.py`); `read`'s local clock is the test's `local`, asked back
//!   (`{"ask": "local", "seconds"}`: the struct_time's year, month, day, hour, minute, second, weekday), and the
//!   module's FILE_BYTES as the test has it patched is the cap of that one read (`tokens::set_file_bytes`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use car_adv::capabilities::{Code, Said};
use car_adv::engine::usage::UsageMeter;
use car_adv_codex::codex::headless;
use car_adv_codex::codex::headless::{Ended, Follower, HeadlessRun, Shown};
use car_adv_codex::codex::tokens;
use car_adv_machine::vocabulary::{ClosedWord, RunEnd};
use car_codex::system::PolicyOs;
use car_machine::json::{Int, Map, Value};
use car_machine::localclock::{LocalClock, Tm};
use car_policy::plug::{Errand, View};

use crate::proxied::int;
use crate::wire::{self, field, text, word};
use crate::{Fault, list};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

fn whole(value: &Value) -> Result<i64, Fault> {
    match value {
        Value::Int(number) => number.as_i64().ok_or_else(|| Fault::class("OverflowError")),
        Value::Bool(flag) => Ok(i64::from(*flag)),
        _ => Err(Fault::class("TypeError")),
    }
}

fn number(value: &Value) -> Result<f64, Fault> {
    match value {
        Value::Int(number) => number
            .as_i64()
            .map(|each| each as f64)
            .ok_or_else(|| Fault::class("OverflowError")),
        Value::Float(each) => Ok(*each),
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        _ => Err(Fault::class("TypeError")),
    }
}

fn string(value: &Value) -> Result<String, Fault> {
    word(value)
        .map(str::to_owned)
        .ok_or_else(|| Fault::class("TypeError"))
}

fn big(value: i128) -> Result<Value, Fault> {
    Int::parse(&value.to_string())
        .map(Value::Int)
        .ok_or_else(|| Fault::class("OverflowError"))
}

fn one(name: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(name.into(), value);
    Value::Object(map)
}

fn optional(value: &Option<String>) -> Value {
    value.as_deref().map_or(Value::Null, text)
}

/// The session of the call (the forwarder's `_Asked`): what `local` is asked of.
fn session_of(line: &Value) -> i64 {
    match field(line, "session") {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        _ => 0,
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default();
    let args = list(field(line, "args"));
    match method.split_once('.') {
        Some(("tokens", name)) => tokens_call(name, &args, line),
        Some(("meter", name)) => meter_call(name, line),
        Some(("inuse", name)) => inuse_call(name, &args),
        Some(("follower", name)) => follower_call(name, line),
        Some(("route", name)) => route_call(name, line),
        Some(("runcode", name)) => runcode_call(name, line),
        _ => Err(Fault::new("AttributeError", "advproxy: no such p5a method")),
    }
}

// ------------------------------------------------------------------ codex.tokens

fn rollout_of(value: &Value) -> Result<tokens::Rollout, Fault> {
    let parts = list(value);
    let at = |index: usize| parts.get(index).cloned().unwrap_or(Value::Null);
    let changed_ns = match &at(4) {
        Value::Int(number) => number
            .to_string()
            .parse::<i128>()
            .map_err(|_| Fault::class("OverflowError"))?,
        _ => return Err(Fault::class("TypeError")),
    };
    Ok(tokens::Rollout {
        home: string(&at(0))?,
        path: string(&at(1))?,
        key: string(&at(2))?,
        size: whole(&at(3))?,
        changed_ns,
    })
}

fn rollout_out(rollout: &tokens::Rollout) -> Result<Value, Fault> {
    Ok(Value::Array(vec![
        text(&rollout.home),
        text(&rollout.path),
        text(&rollout.key),
        Value::from(rollout.size),
        big(rollout.changed_ns)?,
    ]))
}

fn known_of(value: &Value) -> Option<&Map> {
    match value {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

fn leak(class: &str) -> &'static str {
    Box::leak(class.to_owned().into_boxed_str())
}

/// The test's `local(seconds)`, asked back: its struct_time's fields, or what it raised.
struct AskedClock {
    session: i64,
}

impl LocalClock for AskedClock {
    fn localtime(&self, seconds: f64) -> car_machine::pyval::Py<Tm> {
        let found = wire::ask(
            "local",
            vec![
                ("session", int(self.session)),
                ("seconds", Value::Float(seconds)),
            ],
        )
        .map_err(|raised| leak(&raised.class))?;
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
        _year: i64,
        _mon: i64,
        _mday: i64,
        _hour: i64,
        _min: i64,
        _sec: i64,
    ) -> car_machine::pyval::Py<f64> {
        // `read` reads the local day only; the test's `local` is `time.gmtime`-shaped and has no mktime
        Err("AttributeError")
    }
}

/// Resets the patched FILE_BYTES when the one read it was set for ends, however it ends.
struct FileBytes;

impl Drop for FileBytes {
    fn drop(&mut self) {
        tokens::set_file_bytes(None);
    }
}

fn tokens_call(name: &str, args: &[Value], line: &Value) -> Result<Value, Fault> {
    let os = PolicyOs;
    match name {
        "file_key" => tokens::file_key(&os, &string(&arg(args, 0))?)
            .map(|key| text(&key))
            .map_err(|_| Fault::class("OSError")),
        "rollouts" => {
            let homes = list(&arg(args, 0))
                .iter()
                .map(string)
                .collect::<Result<Vec<_>, _>>()?;
            let found =
                tokens::rollouts(&os, &homes, number(&arg(args, 1))?, whole(&arg(args, 2))?)
                    .map_err(Fault::class)?;
            Ok(Value::Array(
                found
                    .iter()
                    .map(rollout_out)
                    .collect::<Result<Vec<_>, _>>()?,
            ))
        }
        "unchanged" => tokens::unchanged(&rollout_of(&arg(args, 0))?, known_of(&arg(args, 1)))
            .map(Value::Bool)
            .map_err(Fault::class),
        "read" => {
            let _reset = FileBytes;
            tokens::set_file_bytes(match field(line, "file_bytes") {
                Value::Null => None,
                patched => Some(whole(patched)?),
            });
            let clock = AskedClock {
                session: session_of(line),
            };
            let done = tokens::read(
                &rollout_of(&arg(args, 0))?,
                known_of(&arg(args, 1)),
                whole(&arg(args, 2))?,
                &clock,
            )
            .map_err(Fault::class)?;
            let days = done
                .days
                .iter()
                .map(|(day, numbers)| {
                    Value::Array(vec![
                        text(day),
                        Value::Array(numbers.iter().map(|each| Value::from(*each)).collect()),
                    ])
                })
                .collect();
            Ok(Value::Array(vec![
                text(&done.key),
                optional(&done.thread_id),
                Value::from(done.size),
                Value::from(done.offset),
                big(done.changed_ns)?,
                Value::Array(days),
                optional(&done.project_key),
                text(done.outcome),
                Value::from(done.consumed),
            ]))
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such tokens method",
        )),
    }
}

// ------------------------------------------------------------------ engine.usage's UsageMeter, a test's own

thread_local! {
    static METERS: RefCell<HashMap<i64, UsageMeter>> = RefCell::new(HashMap::new());
    static ERRANDS: RefCell<HashMap<i64, Box<dyn Errand>>> = RefCell::new(HashMap::new());
}

/// The view a test hands a tick (`meter.tick(None)`): nothing of core's - each read raises, as on None.
struct NoView;

impl View for NoView {}

/// A home no state is made in: a folder under this program's own file, which cannot be created.
fn nowhere() -> String {
    std::env::current_exe()
        .unwrap_or_else(|_| std::path::PathBuf::from("advserve.exe"))
        .join("meter")
        .to_string_lossy()
        .into_owned()
}

fn with_meter<R>(session: i64, act: impl FnOnce(&mut UsageMeter) -> R) -> Result<R, Fault> {
    METERS.with(|meters| {
        meters
            .borrow_mut()
            .get_mut(&session)
            .map(act)
            .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such meter"))
    })
}

/// The forwarder of `session` is gone (the pipe's `close`).
pub fn forget(session: i64) {
    let gone = METERS.with(|meters| meters.borrow_mut().remove(&session));
    drop(gone);
    let gone = ROUTES.with(|routes| routes.borrow_mut().remove(&session));
    drop(gone);
    let gone = FOLLOWERS.with(|followers| followers.borrow_mut().remove(&session));
    drop(gone);
    let gone = RUNCODES.with(|codes| codes.borrow_mut().remove(&session));
    drop(gone);
}

fn meter_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        // `UsageMeter(paths, session=..., app_running=...)`: car-adv's, its world asked of the forwarder (worlds.rs
        // usage_world: the backend, the session, the Codex home), its `app_running` the test's where it handed one
        "new" => {
            let home = word(field(line, "home"))
                .map(str::to_owned)
                .unwrap_or_else(nowhere);
            let paths = crate::ops_proxy4a::paths_for(&home)?;
            let meter = UsageMeter::new(
                paths,
                crate::worlds::usage_world(session, "usage_meter", "locales"),
            );
            if matches!(field(line, "app_running"), Value::Bool(true)) {
                let asked = session;
                meter.set_app_running(Some(Arc::new(move || {
                    match wire::ask(
                        "world",
                        vec![
                            ("session", int(asked)),
                            ("capability", text("usage_meter")),
                            ("seam", text("app_running")),
                            ("args", Value::Array(Vec::new())),
                        ],
                    ) {
                        Ok(Value::Bool(found)) => Some(found),
                        _ => None,
                    }
                })));
            }
            METERS.with(|meters| meters.borrow_mut().insert(session, meter));
            Ok(Value::Null)
        }
        // `bind(scoped)`: every read of the test's own Scoped asked back by name (car-adv state::standin)
        "bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, "usage_meter")?;
            with_meter(session, |meter| meter.bind(binding))?;
            Ok(Value::Null)
        }
        "look" => {
            with_meter(session, |meter| meter.look())?.map_err(|raised| Fault::class(&raised.class))
        }
        "running" => with_meter(session, |meter| Value::Bool(meter.running_now())),
        // P8: DEFER, or the errand (kept here by number; `errand.run` runs it)
        "tick" => match with_meter(session, |meter| meter.tick(&NoView))? {
            Ok(Said::Defer) => Ok(one("defer", Value::Bool(true))),
            Ok(Said::Errand(errand)) => {
                let number = ERRANDS.with(|errands| {
                    let mut errands = errands.borrow_mut();
                    let number = errands.len() as i64 + 1;
                    errands.insert(number, errand);
                    number
                });
                Ok(one("errand", Value::from(number)))
            }
            Ok(_) => Err(Fault::new(
                "TypeError",
                "advproxy: the meter answered neither",
            )),
            Err(raised) => Err(Fault::class(&raised.class)),
        },
        "run" => {
            let number = match field(line, "errand") {
                Value::Int(number) => number.as_i64().unwrap_or(0),
                _ => 0,
            };
            let errand = ERRANDS.with(|errands| errands.borrow_mut().remove(&number));
            let Some(errand) = errand else {
                return Err(Fault::new("RuntimeError", "advproxy: no such errand"));
            };
            let mut guards = |body: &mut dyn FnMut(bool) -> Value| Ok(body(true));
            errand
                .run(&NoView, &mut guards)
                .map_err(|_| Fault::class("Exception"))
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such meter method",
        )),
    }
}

// ------------------------------------------------------------------ codex.inuse's saw and elsewhere, car-adv's registry

struct Seen {
    exe: Option<String>,
    elsewhere: Vec<String>,
}

impl car_adv_codex::codex::inuse::Looked for Seen {
    fn codex_exe(&self) -> Option<String> {
        self.exe.clone()
    }
    fn served_elsewhere(&self) -> Vec<String> {
        self.elsewhere.clone()
    }
}

fn inuse_call(name: &str, args: &[Value]) -> Result<Value, Fault> {
    match name {
        "elsewhere" => Ok(Value::Array(
            car_adv_codex::codex::inuse::elsewhere(word(&arg(args, 0)))
                .into_iter()
                .map(|each| text(&each))
                .collect(),
        )),
        // `saw(paths, backend)`: the backend's codex_exe and served_elsewhere as the test's object has them
        "saw" => {
            let looked = Seen {
                exe: word(&arg(args, 1)).map(str::to_owned),
                elsewhere: list(&arg(args, 2))
                    .iter()
                    .filter_map(|each| word(each).map(str::to_owned))
                    .collect(),
            };
            car_adv_codex::codex::inuse::saw(word(&arg(args, 0)), &looked);
            Ok(Value::Null)
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such inuse method",
        )),
    }
}

// ------------------------------------------------------------------ codex.headless: Follower, HeadlessRun, stop_all

thread_local! {
    static FOLLOWERS: RefCell<HashMap<i64, Arc<Follower>>> = RefCell::new(HashMap::new());
    static ROUTES: RefCell<HashMap<i64, HeadlessRun>> = RefCell::new(HashMap::new());
}

/// Set once as advserve starts: `stop_all`'s waits on the main thread answer the follower thread's asks
/// (wire.rs `serve_workers`) before each sleep.
pub fn install() {
    headless::set_waiter(|duration| {
        crate::wire::serve_workers();
        std::thread::sleep(duration);
    });
}

/// What every request of the test carries while codex.headless is loaded (advproxy pipe.py, proxy5a_headless.py):
/// the reference module's INTERRUPT_SECONDS and APP_LOOK_SECONDS and EMPTY_REFUSED as the test has them
/// (`"headless": {"interrupt", "app_look", "empty_refused"}`) - car-adv reads them where the reference reads its
/// module's; what car-adv set of EMPTY_REFUSED goes back on the reply (`empty_refused`).
pub fn module_values(line: &Value) {
    let set = field(line, "headless");
    if matches!(set, Value::Null) {
        return;
    }
    let seconds = |name: &str| number(field(set, name)).ok();
    headless::set_timing(seconds("interrupt"), seconds("app_look"));
    if let Value::Bool(refused) = field(set, "empty_refused") {
        headless::EMPTY_REFUSED.store(*refused, std::sync::atomic::Ordering::SeqCst);
    }
}

/// car-adv's EMPTY_REFUSED as a reply carries it back.
pub fn empty_refused() -> bool {
    headless::EMPTY_REFUSED.load(std::sync::atomic::Ordering::SeqCst)
}

/// This process's monotonic clock in seconds, as the reference's `time.monotonic` (its zero is its own).
fn monotonic() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

fn follower_of(line: &Value, name: &str) -> Result<Arc<Follower>, Fault> {
    match field(line, name) {
        Value::Null => Ok(headless::follower().clone()),
        Value::Int(number) => {
            let id = number.as_i64().unwrap_or(0);
            FOLLOWERS
                .with(|followers| followers.borrow().get(&id).cloned())
                .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such follower"))
        }
        _ => Err(Fault::class("TypeError")),
    }
}

/// The follower a forwarder's session holds, by its number (for a run kind's world: `code.follower`).
pub fn follower_by(session: i64) -> Option<Arc<Follower>> {
    FOLLOWERS.with(|followers| followers.borrow().get(&session).cloned())
}

fn run_end(word_of: &Value) -> Result<RunEnd, Fault> {
    word(word_of)
        .and_then(car_adv_machine::vocabulary::parse::<RunEnd>)
        .ok_or_else(|| Fault::class("ValueError"))
}

fn shown_out(shown: &Shown) -> Value {
    let mut map = Map::new();
    map.insert("key".into(), shown.key.clone());
    map.insert("capability".into(), text(&shown.capability));
    map.insert("thread_id".into(), shown.thread_id.clone());
    map.insert("started_at".into(), Value::Float(shown.started_at));
    map.insert("ends_by".into(), Value::Float(shown.ends_by));
    Value::Object(map)
}

fn ended_out(ended: &Ended) -> Value {
    let mut map = Map::new();
    map.insert("key".into(), ended.key.clone());
    map.insert("capability".into(), text(&ended.capability));
    map.insert("end".into(), text(ended.end.word()));
    map.insert(
        "model_restored".into(),
        ended.model_restored.map_or(Value::Null, Value::Bool),
    );
    Value::Object(map)
}

fn follower_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    if name == "new" {
        let poll = number(field(line, "poll"))?;
        let made = Follower::new(Arc::new(monotonic), poll);
        FOLLOWERS.with(|followers| followers.borrow_mut().insert(session, made));
        return Ok(Value::Null);
    }
    let follower = follower_of(line, "follower")?;
    match name {
        "live" => Ok(follower.live().as_ref().map_or(Value::Null, shown_out)),
        "stop" => {
            let key = field(line, "key");
            let has_key = !matches!(key, Value::Null);
            Ok(Value::Bool(follower.stop(
                has_key.then_some(key),
                run_end(field(line, "reason"))?,
            )))
        }
        "told" => {
            follower.told(
                field(line, "key").clone(),
                &string(field(line, "capability"))?,
                run_end(field(line, "end"))?,
                match field(line, "model_restored") {
                    Value::Null => None,
                    other => Some(car_machine::pyval::truthy(other)),
                },
            );
            Ok(Value::Null)
        }
        "drain" => Ok(Value::Array(
            follower
                .drain(&string(field(line, "capability"))?)
                .iter()
                .map(ended_out)
                .collect(),
        )),
        // `follower._run = {"stop": ..., "shown": {...}}` (or None), as a test sets it
        "set_run" => {
            let run = field(line, "run");
            if matches!(run, Value::Null) {
                follower.set_live(None);
                return Ok(Value::Null);
            }
            let stop = match field(run, "stop") {
                Value::Null => None,
                other => Some(run_end(other)?),
            };
            let shown = field(run, "shown");
            let seconds = |name: &str| number(field(shown, name)).unwrap_or(0.0);
            follower.set_live(Some((
                stop,
                Shown {
                    key: field(shown, "key").clone(),
                    capability: word(field(shown, "capability"))
                        .unwrap_or_default()
                        .to_owned(),
                    thread_id: field(shown, "thread_id").clone(),
                    started_at: seconds("started_at"),
                    ends_by: seconds("ends_by"),
                },
            )));
            Ok(Value::Null)
        }
        "stop_all" => {
            headless::stop_all(&follower, number(field(line, "seconds"))?);
            Ok(Value::Null)
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such follower method",
        )),
    }
}

/// `{"ask": "world", "session", "capability": "headless_route", "seam", "args"}` of a route's forwarder.
fn route_ask(
    session: i64,
    seam: &str,
    args: Vec<Value>,
) -> Result<Value, car_adv::capabilities::Raised> {
    wire::ask(
        "world",
        vec![
            ("session", int(session)),
            ("capability", text("headless_route")),
            ("seam", text(seam)),
            ("args", Value::Array(args)),
        ],
    )
}

fn route_look(session: i64, name: &'static str) -> impl FnMut() -> Result<Value, ()> + Send {
    move || route_ask(session, "route_look", vec![text(name)]).map_err(|_| ())
}

/// The route's `app_running` and `owe` as the test has them set (on the route made, and again at each resume: a test
/// sets `route.owe = owe` after making it): each asked of the forwarder when car-adv calls it.
fn looks(route: &mut HeadlessRun, session: i64, line: &Value) {
    route.app_running = matches!(field(line, "app_running"), Value::Bool(true)).then(|| {
        Box::new(move || Box::new(route_look(session, "app_running")) as headless::AppLook)
            as Box<dyn FnMut() -> headless::AppLook + Send>
    });
    route.owe = matches!(field(line, "owe"), Value::Bool(true)).then(|| {
        Box::new(move |thread: &Value, model: &str, seconds: f64| {
            route_ask(
                session,
                "route_look",
                vec![
                    text("owe"),
                    thread.clone(),
                    text(model),
                    Value::Float(seconds),
                ],
            )
            .map_err(|_| ())
        }) as headless::Owe
    });
}

fn mode_of(value: &Value) -> Result<&'static str, Fault> {
    match word(value) {
        Some(headless::TURN) => Ok(headless::TURN),
        Some(headless::COMPACT) => Ok(headless::COMPACT),
        Some(headless::FALLBACK) => Ok(headless::FALLBACK),
        _ => Err(Fault::new(
            "ValueError",
            "advproxy: a mode of the test's own",
        )),
    }
}

fn with_route<R>(session: i64, act: impl FnOnce(&mut HeadlessRun) -> R) -> Result<R, Fault> {
    ROUTES.with(|routes| {
        routes
            .borrow_mut()
            .get_mut(&session)
            .map(act)
            .ok_or_else(|| Fault::new("RuntimeError", "advproxy: no such route"))
    })
}

fn route_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    match name {
        // `HeadlessRun(capability, key=, session=, follower=, seconds=, mode=, model=, app_running=, owe=)`: its
        // session opened by the test's factory, asked back (`route_open`), each call of it asked of what it made
        "new" => {
            let capability = string(field(line, "capability"))?;
            let opener: headless::Opener = Box::new(move |asking: &str| {
                let found = crate::worlds::session_of_answer(route_ask(
                    session,
                    "route_open",
                    vec![text(asking)],
                ))
                .map_err(|_| ())?;
                Ok(crate::worlds::channel_of(session, "headless_route", &found))
            });
            let mut route = HeadlessRun::new(
                &capability,
                field(line, "key").clone(),
                opener,
                follower_of(line, "follower")?,
            );
            route.seconds = number(field(line, "seconds"))?;
            route.mode = mode_of(field(line, "mode"))?;
            route.model = word(field(line, "model")).map(str::to_owned);
            looks(&mut route, session, line);
            ROUTES.with(|routes| routes.borrow_mut().insert(session, route));
            Ok(Value::Null)
        }
        "resume" => {
            let mut still = route_look(session, "still_unloaded");
            let asks_still = matches!(field(line, "still_unloaded"), Value::Bool(true));
            let answer = with_route(session, |route| {
                looks(route, session, line);
                route.resume(
                    field(line, "thread_id"),
                    None,
                    asks_still.then_some(&mut still as &mut dyn FnMut() -> Result<Value, ()>),
                    field(line, "words"),
                    field(line, "client_id"),
                )
            })?;
            Ok(Value::Object(answer))
        }
        "attr" => with_route(session, |route| match word(field(line, "name")) {
            Some("refused") => Ok(route.refused.map_or(Value::Null, |end| text(end.word()))),
            Some("on_default") => Ok(route.on_default.clone().unwrap_or(Value::Null)),
            Some("model") => Ok(route.model.as_deref().map_or(Value::Null, text)),
            Some("mode") => Ok(text(route.mode)),
            Some("seconds") => Ok(Value::Float(route.seconds)),
            Some("capability") => Ok(text(&route.capability)),
            Some("key") => Ok(route.key.clone()),
            _ => Err(Fault::class("AttributeError")),
        })?,
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such route method",
        )),
    }
}

// ------------------------------------------------------------------ the run kinds' world (headless_run, compact_continue,
// model_fallback), asked of the test: the runtime's code (worlds.rs `make`) and a code a test makes itself

/// `{"ask": "world", "session", "capability", "seam", "args"}` of `session`'s world for `capability`.
fn world_ask(
    session: i64,
    capability: &str,
    seam: &str,
    args: Vec<Value>,
) -> Result<Value, car_adv::capabilities::Raised> {
    wire::ask(
        "world",
        vec![
            ("session", int(session)),
            ("capability", text(capability)),
            ("seam", text(seam)),
            ("args", Value::Array(args)),
        ],
    )
}

/// The code's `follower` as the test set it (a Follower of advproxy's: its session), else the process's own.
struct AskFollows {
    session: i64,
    capability: String,
}

/// Which follower the code's `follower` is.
enum Held {
    /// advproxy's Follower (car-adv's, by its session), or none set: the process's own.
    Ours(Arc<Follower>),
    /// An object of the test's own (`live`, `stop`, `drain` asked of it by name).
    Theirs,
}

impl AskFollows {
    fn which(&self) -> Held {
        match &world_ask(self.session, &self.capability, "run_follower", Vec::new()) {
            Ok(Value::Int(number)) => Held::Ours(
                number
                    .as_i64()
                    .and_then(follower_by)
                    .unwrap_or_else(|| headless::follower().clone()),
            ),
            Ok(Value::Object(_)) => Held::Theirs,
            _ => Held::Ours(headless::follower().clone()),
        }
    }

    fn theirs(&self, method: &str, args: Vec<Value>) -> Option<Value> {
        world_ask(
            self.session,
            &self.capability,
            "run_follow",
            vec![text(method), Value::Array(args)],
        )
        .ok()
    }
}

fn shown_in(found: &Value) -> Option<Shown> {
    if !matches!(found, Value::Object(_)) {
        return None;
    }
    let seconds = |name: &str| number(field(found, name)).unwrap_or(0.0);
    Some(Shown {
        key: field(found, "key").clone(),
        capability: word(field(found, "capability"))
            .unwrap_or_default()
            .to_owned(),
        thread_id: field(found, "thread_id").clone(),
        started_at: seconds("started_at"),
        ends_by: seconds("ends_by"),
    })
}

impl car_adv::engine::headless::Follows for AskFollows {
    fn live(&self) -> Option<Shown> {
        match self.which() {
            Held::Ours(follower) => follower.live(),
            Held::Theirs => self.theirs("live", Vec::new()).as_ref().and_then(shown_in),
        }
    }
    fn stop(&self, key: Option<&Value>, reason: RunEnd) -> bool {
        match self.which() {
            Held::Ours(follower) => follower.stop(key, reason),
            Held::Theirs => self
                .theirs(
                    "stop",
                    vec![key.cloned().unwrap_or(Value::Null), text(reason.word())],
                )
                .is_some_and(|found| car_machine::pyval::truthy(&found)),
        }
    }
    fn drain(&self, capability: &str) -> Vec<Ended> {
        match self.which() {
            Held::Ours(follower) => follower.drain(capability),
            Held::Theirs => list(
                &self
                    .theirs("drain", vec![text(capability)])
                    .unwrap_or(Value::Null),
            )
            .iter()
            .filter_map(|found| {
                Some(Ended {
                    key: field(found, "key").clone(),
                    capability: word(field(found, "capability"))
                        .unwrap_or(capability)
                        .to_owned(),
                    end: word(field(found, "end"))
                        .and_then(car_adv_machine::vocabulary::parse::<RunEnd>)?,
                    model_restored: match field(found, "model_restored") {
                        Value::Null => None,
                        other => Some(car_machine::pyval::truthy(other)),
                    },
                })
            })
            .collect(),
        }
    }
    fn follower(&self) -> Arc<Follower> {
        match self.which() {
            Held::Ours(follower) => follower,
            // a route of a code whose follower is the test's own stand-in follows on the process's one
            Held::Theirs => headless::follower().clone(),
        }
    }
}

/// The code's `_turns` (the test's reader), else `Turns(inuse.home(paths))` of the code's own module, as the reference
/// reads them: asked.
struct AskTurns {
    session: i64,
    capability: String,
}

impl car_adv::engine::headless::TurnsReader for AskTurns {
    fn latest(
        &self,
        thread_id: &Value,
    ) -> Result<Option<car_adv_codex::codex::turns::Turn>, car_adv::engine::headless::Unreadable>
    {
        match world_ask(
            self.session,
            &self.capability,
            "run_latest",
            vec![thread_id.clone()],
        ) {
            Ok(Value::Null) => Ok(None),
            Ok(found) => Ok(Some(crate::worlds::turn_of(&found))),
            Err(_) => Err(car_adv::engine::headless::Unreadable),
        }
    }
    fn turn_code(
        &self,
        thread_id: &Value,
        turn_id: &Value,
    ) -> Result<Value, car_adv::engine::headless::Unreadable> {
        world_ask(
            self.session,
            &self.capability,
            "run_turn_code",
            vec![thread_id.clone(), turn_id.clone()],
        )
        .map_err(|_| car_adv::engine::headless::Unreadable)
    }
}

thread_local! {
    /// What the last route a run kind made was made with (its `on_route`): mode, seconds, model, capability, key.
    static MADE_ROUTE: RefCell<Option<Value>> = const { RefCell::new(None) };
}

/// The run kinds' world for `capability`, every seam asked of `session` (advproxy proxy5a_worlds.py): its session
/// opened by the code's `_open` (none set: no session - the reference's live one is never opened here), its follower,
/// its app look (`_app`), its turns (`_turns`), its unheld look (`_unheld`).
pub fn run_world(session: i64, capability: &str) -> car_adv::engine::headless::RunWorld {
    let named = capability.to_owned();
    let open_named = named.clone();
    let app_named = named.clone();
    let unheld_named = named.clone();
    car_adv::engine::headless::RunWorld {
        open: Arc::new(std::sync::Mutex::new(Box::new(move |asking: &str| {
            let found = crate::worlds::session_of_answer(world_ask(
                session,
                &open_named,
                "run_open",
                vec![text(asking)],
            ))
            .map_err(|_| ())?;
            Ok(crate::worlds::channel_of(session, &open_named, &found))
        }))),
        follows: Arc::new(AskFollows {
            session,
            capability: named.clone(),
        }),
        app_running: Arc::new(move || -> headless::AppLook {
            let named = app_named.clone();
            Box::new(move || world_ask(session, &named, "run_app", Vec::new()).map_err(|_| ()))
        }),
        turns: Arc::new(AskTurns {
            session,
            capability: named,
        }),
        unheld_now: Arc::new(move |thread: &Value| {
            world_ask(session, &unheld_named, "run_unheld", vec![thread.clone()]).map_err(|_| ())
        }),
        on_route: Some(Arc::new(|route: &HeadlessRun| {
            let mut map = Map::new();
            map.insert("mode".into(), text(route.mode));
            map.insert("seconds".into(), Value::Float(route.seconds));
            map.insert(
                "model".into(),
                route.model.as_deref().map_or(Value::Null, text),
            );
            map.insert("capability".into(), text(&route.capability));
            map.insert("key".into(), route.key.clone());
            MADE_ROUTE.with(|made| *made.borrow_mut() = Some(Value::Object(map)));
        })),
    }
}

thread_local! {
    static RUNCODES: RefCell<HashMap<i64, Box<dyn Code>>> = RefCell::new(HashMap::new());
    static RUNROUTES: RefCell<HashMap<i64, Box<dyn car_policy::plug::Route>>> = RefCell::new(HashMap::new());
}

fn runcode_call(name: &str, line: &Value) -> Result<Value, Fault> {
    let session = session_of(line);
    let capability = string(field(line, "capability"))?;
    match name {
        // a run kind's code a test made itself (`HeadlessRunCode(None, follower=...)`, `CompactContinue(None, turns=...,
        // session=..., follower=..., app_running=...)`, `ModelFallback(...)`, `SilentContinuation(None)`): car-adv's,
        // its world asked of the forwarder
        "new" => {
            let home = word(field(line, "home"))
                .map(str::to_owned)
                .unwrap_or_else(nowhere);
            let paths = crate::ops_proxy4a::paths_for(&home)?;
            let world = run_world(session, &capability);
            let made = match capability.as_str() {
                "headless_run" => car_adv::engine::headless::make_with(&paths, world),
                "compact_continue" => car_adv::engine::compact::make_with(&paths, world),
                "model_fallback" => car_adv::engine::fallback::make_with(&paths, world),
                "silent_continuation" => car_adv::engine::silent::make(&paths),
                _ => None,
            }
            .ok_or_else(|| Fault::new("TypeError", "advproxy: this run kind is not made here"))?;
            RUNCODES.with(|codes| codes.borrow_mut().insert(session, made));
            Ok(Value::Null)
        }
        "bind" => {
            let binding = crate::ops_proxy4a::standin_binding(session, &capability)?;
            RUNCODES.with(|codes| {
                let mut codes = codes.borrow_mut();
                let code = codes
                    .get_mut(&session)
                    .ok_or_else(|| Fault::class("RuntimeError"))?;
                match code.bind(binding) {
                    Some(Err(raised)) => Err(Fault::class(&raised.class)),
                    _ => Ok(Value::Null),
                }
            })
        }
        "hook" => {
            let hook = string(field(line, "hook"))?;
            let args = list(field(line, "args"));
            let taken = RUNCODES.with(|codes| codes.borrow_mut().remove(&session));
            let Some(mut code) = taken else {
                return Err(Fault::class("RuntimeError"));
            };
            // the code is out of the table while its hook runs: an ask it makes may make another request here
            let found = if hook == "unloaded" {
                MADE_ROUTE.with(|made| *made.borrow_mut() = None);
                match code.unloaded(&arg(&args, 0)) {
                    Ok(Said::Route(route)) => {
                        let number = RUNROUTES.with(|routes| {
                            let mut routes = routes.borrow_mut();
                            let number = routes.len() as i64 + 1;
                            routes.insert(number, route);
                            number
                        });
                        let mut answer = MADE_ROUTE
                            .with(|made| made.borrow_mut().take())
                            .and_then(|v| v.into_object().ok())
                            .unwrap_or_default();
                        answer.insert("route".into(), Value::from(number));
                        Ok(Value::Object(answer))
                    }
                    Ok(Said::Defer) => Ok(one("defer", Value::Bool(true))),
                    Ok(Said::Word(word)) => Ok(one("word", text(word.as_str()))),
                    Ok(_) => Ok(one("value", Value::Null)),
                    Err(raised) => Err(Fault::class(&raised.class)),
                }
            } else {
                crate::ops_proxy4a::hook(code.as_mut(), &hook, &args)
            };
            RUNCODES.with(|codes| codes.borrow_mut().insert(session, code));
            found
        }
        // P8: DEFER, or the errand (kept by number; `errand` runs it)
        "tick" => {
            let taken = RUNCODES.with(|codes| codes.borrow_mut().remove(&session));
            let Some(mut code) = taken else {
                return Err(Fault::class("RuntimeError"));
            };
            let found = code.tick(&NoView);
            RUNCODES.with(|codes| codes.borrow_mut().insert(session, code));
            match found {
                Ok(Said::Errand(errand)) => {
                    let number = ERRANDS.with(|errands| {
                        let mut errands = errands.borrow_mut();
                        let number = errands.len() as i64 + 1;
                        errands.insert(number, errand);
                        number
                    });
                    Ok(one("errand", Value::from(number)))
                }
                Ok(Said::Defer) => Ok(one("defer", Value::Bool(true))),
                Ok(_) => Err(Fault::new(
                    "TypeError",
                    "advproxy: the tick answered neither",
                )),
                Err(raised) => Err(Fault::class(&raised.class)),
            }
        }
        // the errand run with the test's guards: each entered and left by the forwarder (`errand_guard`)
        "errand" => {
            let number = match field(line, "errand") {
                Value::Int(number) => number.as_i64().unwrap_or(0),
                _ => 0,
            };
            let errand = ERRANDS.with(|errands| errands.borrow_mut().remove(&number));
            let Some(errand) = errand else {
                return Err(Fault::new("RuntimeError", "advproxy: no such errand"));
            };
            let guard = |method: &str| {
                wire::ask(
                    "errand_guard",
                    vec![("session", int(session)), ("method", text(method))],
                )
            };
            let mut guards = |body: &mut dyn FnMut(bool) -> Value| {
                let permitted = matches!(guard("enter"), Ok(Value::Bool(true)));
                let found = body(permitted);
                let _ = guard("exit");
                Ok(found)
            };
            errand
                .run(&NoView, &mut guards)
                .map_err(|_| Fault::class("Exception"))
        }
        _ => Err(Fault::new(
            "AttributeError",
            "advproxy: no such run code method",
        )),
    }
}
