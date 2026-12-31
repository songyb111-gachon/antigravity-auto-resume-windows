//! `advserve` (seat S7.2a3, the advanced proxy, maintainer Q3 (c)): car-adv's runtime, state and arming served over a pipe,
//! one session per object the test made, so `src/advanced/tests` run unedited on Rust (`tests/rustdiff/advproxy/`).
//!
//! The model is car-harness's `serve` for the scenario proxy (S4.2): one process per test process, a JSON line each
//! way. A request is `{"id", "call", ...}` and its reply `{"id", "reply": {"ok": value} | {"raised": class,
//! "message", "word"}}`. While a call runs, car-adv asks the test back (`wire::ask`): the clock, the policy, the view
//! and the measurements the test handed in, a capability's `make` and every hook of the code it made, the objects
//! those hooks answered with, the view core handed a tick, and the edges of `Arming` into modules not ported yet.
//!
//! Calls: `open` (`kind`: `runtime` or `state`), `close`, `runtime` (a `Runtime` method by its Python name), `state`
//! (an `AdvancedState` method, car-adv `state::calls`), `scoped` (a code's own `Scoped`, through its binding),
//! `arming` (an `Arming` method), `object` (a Rust object handed to the test: the errands of a tick), `told` (a
//! code's `acted_when_told`), `op` (advprobe's pure ops: the registry, statements, vocabulary, policy). Every home is
//! the test's scratch folder; nothing else is read or written, and no window, process or network is touched.

mod claim;
#[path = "../advprobe/defs.rs"]
#[allow(dead_code)]
mod defs;
mod hooked;
#[path = "../advprobe/ops_arming.rs"]
#[allow(dead_code)]
mod ops_arming;
mod ops_covadv;
mod ops_page;
mod ops_proxy3;
mod ops_proxy4a;
mod ops_proxy4b;
mod ops_proxy4b2;
mod ops_proxy4b3;
mod ops_proxy4b4;
mod ops_proxy5a;
mod ops_proxy5a2;
mod ops_proxy5a3;
mod ops_proxy5b;
mod ops_proxy5b2;
mod ops_proxy5b3;
mod ops_proxy5b4;
mod ops_proxy5c;
mod ops_proxy5d;
mod ops_proxy5d2;
mod ops_proxy5e;
mod ops_proxy5e_flow;
mod ops_proxy5e_github;
mod ops_proxy5e_hook;
mod ops_proxy5f;
mod ops_proxy5f3;
mod ops_proxy5g;
mod ops_proxy5h;
mod ops_proxy5i;
mod ops_proxy5j;
mod ops_proxy5j2;
mod ops_proxy5k;
#[path = "../advprobe/ops_pure.rs"]
#[allow(dead_code)]
mod ops_pure;
#[path = "../advprobe/ops_registry.rs"]
#[allow(dead_code)]
mod ops_registry;
#[path = "../advprobe/ops_statement.rs"]
#[allow(dead_code)]
mod ops_statement;
#[path = "../advprobe/ops_words.rs"]
#[allow(dead_code)]
mod ops_words;
mod proxied;
mod refused;
#[path = "../advprobe/util.rs"]
#[allow(dead_code)]
mod util;
mod wire;
mod worlds;
mod worlds_proxy4a;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use car_adv::capabilities::{Code, Said};
use car_adv::runtime::{Options, Shared};
use car_adv_machine::vocabulary::OffReason;
use car_adv_policy::arming::{ArmRequest, KeepRequest};
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::statement::Catalogs;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::calls;
use car_adv_store::state::calls::Call;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Channel, Errand, Point, Route, StartRoute};

use proxied::{AskEdges, ProxyCode, ProxyView, VIEWS, int, object_of};
use wire::{field, text, word};

// ------------------------------------------------------------------ sessions

enum Kind {
    Runtime(Arc<Shared>),
    State(Box<AdvancedState>),
}

enum Held {
    Errand(Box<dyn Errand>),
    Channel(Box<dyn Channel>),
    Route(Box<dyn Route>),
    Start(Box<dyn StartRoute>),
}

struct Session {
    id: i64,
    kind: Kind,
    objects: RefCell<HashMap<i64, Held>>,
    next: Cell<i64>,
}

impl Session {
    fn keep(&self, held: Held, kind: &str) -> Value {
        let number = self.next.get() + 1;
        self.next.set(number);
        self.objects.borrow_mut().insert(number, held);
        object([("rust", int(number)), ("kind", text(kind))])
    }
}

thread_local! {
    static SESSIONS: RefCell<HashMap<i64, Rc<Session>>> = RefCell::new(HashMap::new());
}

fn session(line: &Value) -> Result<Rc<Session>, Fault> {
    let id = integer(field(line, "session"));
    SESSIONS
        .with(|sessions| sessions.borrow().get(&id).cloned())
        .ok_or_else(|| Fault::new("RuntimeError", "no such session"))
}

// ------------------------------------------------------------------ values

fn object<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(Str::new(name), value);
    }
    Value::Object(map)
}

fn integer(value: &Value) -> i64 {
    match value {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        Value::Float(number) => *number as i64,
        _ => 0,
    }
}

fn float(value: &Value) -> f64 {
    match value {
        Value::Float(number) => *number,
        Value::Int(number) => number
            .as_i64()
            .map_or(f64::INFINITY, |number| number as f64),
        _ => 0.0,
    }
}

fn list(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        _ => Vec::new(),
    }
}

fn words(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .filter_map(|each| word(each).map(str::to_owned))
        .collect()
}

/// A raise the test re-raises as the reference's own class.
#[derive(Debug)]
pub struct Fault {
    class: String,
    message: String,
    word: Option<String>,
}

impl Fault {
    fn new(class: &str, message: &str) -> Fault {
        Fault {
            class: class.to_owned(),
            message: message.to_owned(),
            word: None,
        }
    }

    fn class(class: &str) -> Fault {
        Fault::new(class, "")
    }
}

impl From<car_adv_store::state::Error> for Fault {
    fn from(error: car_adv_store::state::Error) -> Fault {
        Fault {
            class: error.class().to_owned(),
            message: error.message(),
            word: error.word().map(str::to_owned),
        }
    }
}

impl From<car_adv::runtime::Raise> for Fault {
    fn from(raise: car_adv::runtime::Raise) -> Fault {
        Fault::class(raise.0)
    }
}

impl From<util::Failure> for Fault {
    fn from(failure: util::Failure) -> Fault {
        Fault::class(&failure.class)
    }
}

// ------------------------------------------------------------------ the loop

fn main() {
    // No code made here reaches this PC's Codex: the usage family's default world refuses every seam, and the codes
    // this proxy serves get worlds of their own that ask the test (worlds.rs).
    car_adv::engine::usage::install_world(worlds::refusing());
    ops_proxy4b::install();
    ops_proxy4b2::install();
    ops_proxy4b3::install();
    ops_proxy4b4::install();
    // seat proxy5a: asks made on car-adv's own threads (the headless follower's) go through this one
    wire::mark_main();
    ops_proxy5a::install();
    // seat proxy5b4: car-adv's waits on this thread for its server's and poller's threads answer their asks meanwhile
    ops_proxy5b4::install();
    ops_proxy5c::install();
    ops_proxy5h::install();
    ops_proxy5j::install();
    while let Some(line) = wire::read() {
        let reply = handle(&line);
        wire::write(&reply);
    }
}

/// One request, answered: its reply line. A panic is caught here (D15) and said as `RustPanic`.
pub fn handle(line: &Value) -> Value {
    let id = field(line, "id").clone();
    let _current = ops_proxy4b::Current::enter(line);
    let _class_faults = ops_proxy4b2::ClassFaults::enter(line);
    let _replaced = ops_proxy5f3::Replaced::enter(line); // seat proxy5f3: a state method a test replaced
    build_of(line);
    hooked::set(line);
    ops_proxy5h::methods(line);
    wire::serve_workers();
    ops_proxy5a::module_values(line);
    // seat proxy5j2: the test process's language variables, which car-adv's surfaces read for `system`
    let caught =
        ops_proxy5j2::with_environ_of(line, || car_machine::caught::catch(|| dispatch(line)));
    let reply = match caught {
        Ok(Ok(value)) => object([("ok", value)]),
        Ok(Err(fault)) => object([
            ("raised", text(&fault.class)),
            ("message", text(&fault.message)),
            ("word", fault.word.as_deref().map_or(Value::Null, text)),
        ]),
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|each| (*each).to_owned())
                })
                .unwrap_or_default();
            object([
                ("raised", text("RustPanic")),
                ("message", text(&message)),
                ("word", Value::Null),
            ])
        }
    };
    wire::serve_workers();
    object([
        ("id", id),
        ("reply", reply),
        ("empty_refused", Value::Bool(ops_proxy5a::empty_refused())),
    ])
}

/// "A build of version N" (car-adv `state::builds`): the reference's `session.SCHEMA_VERSION`, `session.TABLES` and the
/// opening's statements as the test has them patched while this request runs - `"build": {"version", "tables" (the
/// name of the schema's tables it is), "statements": {name: [statement, ...]}}`, absent when nothing is patched.
fn build_of(line: &Value) {
    let build = field(line, "build");
    let found = match field(build, "version") {
        Value::Null => None,
        version => word(field(build, "tables"))
            .and_then(car_adv_store::state::builds::tables_named)
            .map(|tables| (integer(version), tables)),
    };
    car_adv_store::state::builds::set(found);
    let statements = match field(build, "statements") {
        Value::Object(map) => map
            .iter()
            .map(|(name, each)| (name.as_str().unwrap_or_default().to_owned(), words(each)))
            .collect(),
        _ => Vec::new(),
    };
    car_adv_store::state::builds::set_statements(statements);
}

fn dispatch(line: &Value) -> Result<Value, Fault> {
    let call = word(field(line, "call")).unwrap_or_default();
    let args = list(field(line, "args"));
    let kwargs = match field(line, "kwargs") {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    match call {
        "open" => open(line),
        "close" => {
            for id in list(field(line, "sessions")) {
                let id = integer(&id);
                let gone = SESSIONS.with(|sessions| sessions.borrow_mut().remove(&id));
                proxied::BINDINGS
                    .with(|bindings| bindings.borrow_mut().retain(|key, _| key.0 != id));
                drop(gone);
                ops_proxy4a::forget(id);
                ops_proxy5a::forget(id);
                ops_proxy5a2::forget(id);
                ops_proxy5b3::forget(id);
                ops_proxy5b4::forget(id);
                ops_proxy5c::forget(id);
                ops_proxy5d::forget(id);
                ops_proxy5e_flow::forget(id);
                ops_proxy5g::forget(id);
                ops_proxy5i::forget(id);
            }
            Ok(Value::Null)
        }
        "runtime" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let shared = shared.clone();
            runtime_call(&session, &shared, &method, &args, &kwargs, line)
        }
        "state" => {
            let session = session(line)?;
            let c = Call {
                args: &args,
                kwargs: &kwargs,
            };
            match &session.kind {
                Kind::State(state) => Ok(calls::call(state, &method, c)?),
                Kind::Runtime(shared) => {
                    let shared = shared.clone();
                    Ok(shared.enter(|runtime| calls::call(&runtime.state, &method, c))?)
                }
            }
        }
        "made_scoped" => {
            // `state.scoped(capability, on=..., verdict=..., armed=...)` made by the test itself: its three callables
            // asked back by the scoped object's number (the ones it handed none of are None).
            let session = session(line)?;
            let c = Call {
                args: &args,
                kwargs: &kwargs,
            };
            let number = field(line, "scoped").clone();
            let has = |name: &str| matches!(field(line, name), Value::Bool(true));
            let ask_scoped = |name: &str, arg: Option<&Value>| {
                let mut fields = vec![
                    ("session", int(session.id)),
                    ("scoped", number.clone()),
                    ("name", text(name)),
                ];
                if let Some(arg) = arg {
                    fields.push(("arg", arg.clone()));
                }
                wire::ask("scoped", fields)
                    .map(|found| proxied::plain_of(&found))
                    .unwrap_or(Value::Null)
            };
            let on = || car_machine::pyval::truthy(&ask_scoped("on", None));
            let verdict = |measurement: &Value| ask_scoped("verdict", Some(measurement));
            let armed =
                |other: &Value| car_machine::pyval::truthy(&ask_scoped("armed", Some(other)));
            let call_in = |state: &AdvancedState| {
                let scoped = car_adv_store::state::scoped::Scoped {
                    state,
                    capability: field(line, "capability").clone(),
                    on: has("on").then_some(&on as &dyn Fn() -> bool),
                    verdict: has("verdict").then_some(&verdict as &dyn Fn(&Value) -> Value),
                    armed: has("armed").then_some(&armed as &dyn Fn(&Value) -> bool),
                };
                calls::scoped_call(&scoped, &method, c)
            };
            match &session.kind {
                Kind::State(state) => Ok(call_in(state)?),
                Kind::Runtime(shared) => {
                    let shared = shared.clone();
                    Ok(shared.enter(|runtime| call_in(&runtime.state))?)
                }
            }
        }
        "scoped" => {
            let session = session(line)?;
            let capability = word(field(line, "capability"))
                .unwrap_or_default()
                .to_owned();
            let c = Call {
                args: &args,
                kwargs: &kwargs,
            };
            // The binding is taken out while the call runs (a code's `Scoped` may call back in), then put back.
            let binding = proxied::BINDINGS
                .with(|bindings| {
                    bindings
                        .borrow_mut()
                        .remove(&(session.id, capability.clone()))
                })
                .ok_or_else(|| Fault::class("RuntimeError"))?;
            let found = binding.with(|scoped| calls::scoped_call(scoped, &method, c));
            proxied::BINDINGS.with(|bindings| {
                bindings
                    .borrow_mut()
                    .insert((session.id, capability), binding)
            });
            match found {
                Some(found) => Ok(found?),
                None => Ok(Value::Null),
            }
        }
        "arming" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let shared = shared.clone();
            shared.enter(|runtime| arming_call(runtime, &method, &args, &kwargs))
        }
        "object" => {
            let session = session(line)?;
            object_call(&session, integer(field(line, "object")), &method, line)
        }
        "gate" => worlds::gate_call(integer(field(line, "gate")), &method)
            .map_err(|class| Fault::class(&class)),
        "told" => {
            let number = integer(field(line, "told"));
            let told = proxied::TOLD.with(|held| held.borrow_mut().1.remove(&number));
            if let Some(told) = told {
                told();
            }
            Ok(Value::Null)
        }
        "p4b" => ops_proxy4b::call(line),
        "p4b2" => ops_proxy4b2::call(line),
        "p4b3" => ops_proxy4b3::call(line),
        "p4b4" => ops_proxy4b4::call(line),
        "p5a" => ops_proxy5a::call(line),
        "p5a2" => ops_proxy5a2::call(line),
        "p5a3" => ops_proxy5a3::call(line),
        // seat proxy5b: the asked Secrets backend, the courier's card and keep (ops_proxy5b.rs)
        "p5b" => ops_proxy5b::call(line),
        // seat proxy5b2: the Resident a test makes itself, engine/remote.py's rules (ops_proxy5b3.rs)
        "p5b3" => ops_proxy5b3::call(line),
        // seat proxy5b4: the Telegram poller, the loopback API's server and its pump (ops_proxy5b4.rs)
        "p5b4" => ops_proxy5b4::call(line),
        "p5c" => ops_proxy5c::call(line),
        // seat covadv: product functions the coverage family holds to v0.6.26 (ops_covadv.rs)
        "covadv" => ops_covadv::call(line),
        "p5d" => ops_proxy5d::call(line),
        "p5d2" => ops_proxy5d2::call(line),
        "p5e" => ops_proxy5e::call(line),
        // seat proxy5f: a shipped code's hook a test calls on the code (ops_proxy5f.rs)
        "p5f" => ops_proxy5f::call(line),
        // seat proxy5f3: steer_send's code and engine.steer's outcome (ops_proxy5f3.rs)
        "p5f3" => ops_proxy5f3::call(line),
        "p5g" => ops_proxy5g::call(line),
        // seat proxy5k: fleet_view - engine/fleet.py's functions, control/fleet.py's commands, the passes (ops_proxy5k.rs)
        "p5k" => ops_proxy5k::call(line),
        "p5i" => ops_proxy5i::call(line),
        // seat proxy5j: car-adv's ledger and state on the test's own connection (ops_proxy5j.rs)
        "p5j" => ops_proxy5j::call(line),
        // seat proxy5j2: the Stop hook's shared claim, car-adv's engine::hookclaims (ops_proxy5j2.rs)
        "p5j2" => ops_proxy5j2::call(line),
        // seat proxy4a: a code a test made itself, by its forwarder's session (ops_proxy4a.rs)
        "proxy4a" => ops_proxy4a::call(line),
        "op" => {
            let op = word(field(line, "op")).unwrap_or_default().to_owned();
            ops(&op, &args)
        }
        _ => Err(Fault::new("AttributeError", call)),
    }
}

fn ops(op: &str, args: &[Value]) -> Result<Value, Fault> {
    let family = op.split('.').next().unwrap_or("");
    Ok(match family {
        "vocab" | "standards" | "measured" | "policy" => ops_words::run(op, args)?,
        "registry" => ops_registry::run(op, args)?,
        "statement" => ops_statement::run(op, args)?,
        "arming" if op.starts_with("arming.pure.") => ops_pure::run(op, args)?,
        "arming" => ops_arming::run(op, args)?,
        "credits" => ops_proxy3::run(op, args)?,
        "proxy4a" => ops_proxy4a::op(op, args)?,
        "page" => ops_page::run(op, args)?,
        _ => return Err(Fault::class("UnknownOp")),
    })
}

// ------------------------------------------------------------------ open

#[derive(Debug)]
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

fn paths_of(line: &Value) -> Result<car_config::Paths, Fault> {
    let home = word(field(line, "home")).unwrap_or_default().to_owned();
    car_config::Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .map_err(Fault::class)
}

fn registry_of(line: &Value) -> Result<(Registry, BTreeSet<String>), Fault> {
    let mut definitions: Vec<CapabilityDef> = Vec::new();
    let mut shipped = BTreeSet::new();
    for item in list(field(line, "definitions")) {
        let made =
            defs::from_json(&item).map_err(|failure| Fault::new("ValueError", &failure.class))?;
        if field(&item, "make") == &text("shipped") {
            shipped.insert(made.id.clone());
        }
        definitions.push(made);
    }
    let registry = Registry::new(definitions)
        .map_err(|error| Fault::new("RegistryError", &format!("{error:?}")))?;
    Ok((registry, shipped))
}

fn ask_value(session: i64, name: &str) -> Result<Value, car_adv::capabilities::Raised> {
    wire::ask(
        "source",
        vec![("session", int(session)), ("name", text(name))],
    )
    .map(|found| proxied::plain_of(&found))
}

fn clock_of(session: i64) -> impl Fn() -> f64 + Send + Sync + Clone + 'static {
    move || ask_value(session, "clock").map_or(0.0, |now| float(&now))
}

fn policy_of(found: &Value) -> car_adv_policy::policy::Policy {
    car_adv_policy::policy::Policy {
        forbid: matches!(field(found, "forbid"), Value::Bool(true)),
        force_shadow: matches!(field(found, "force_shadow"), Value::Bool(true)),
        allowed: match field(found, "allowed") {
            Value::Null => None,
            other => Some(words(other).into_iter().collect()),
        },
    }
}

fn open(line: &Value) -> Result<Value, Fault> {
    let id = integer(field(line, "session"));
    let paths = paths_of(line)?;
    let (registry, shipped) = registry_of(line)?;
    let registry = Arc::new(registry);
    let kind = word(field(line, "kind")).unwrap_or_default();
    let made = match kind {
        "state" => {
            let clock = clock_of(id);
            Kind::State(Box::new(AdvancedState::new(
                paths,
                registry,
                Box::new(clock),
                Arc::new(car_adv_platform::credentials::SystemTokens),
            )))
        }
        "runtime" => {
            let has = |name: &str| matches!(field(line, name), Value::Bool(true));
            let source = move |name: &'static str| -> car_adv::runtime::ViewSource {
                Arc::new(move || ask_value(id, name).map_err(|_| car_adv_policy::seam::Unavailable))
            };
            let catalogs = word(field(line, "catalogs"))
                .map(str::to_owned)
                .unwrap_or_default();
            let folder = catalogs.clone();
            let options = Options {
                registry,
                clock: Arc::new(clock_of(id)),
                policy: Arc::new(move || {
                    ask_value(id, "policy")
                        .map(|found| policy_of(&found))
                        .map_err(|_| car_adv_policy::seam::Unavailable)
                }),
                view: has("view").then(|| source("view")),
                measured: has("measured").then(|| -> car_adv::runtime::MeasuredSource {
                    Arc::new(move || {
                        ask_value(id, "measured")
                            .map(|found| proxied::table_of(&found))
                            .map_err(|_| car_adv_policy::seam::Unavailable)
                    })
                }),
                live: has("live").then(|| source("live")),
                catalogs: Catalogs::new(
                    catalogs,
                    Box::new(move || {
                        ask_value(id, "language")
                            .ok()
                            .and_then(|found| word(&found).map(str::to_owned))
                            .unwrap_or_else(|| "en".to_owned())
                    }),
                ),
                edges: Box::new(AskEdges { session: id }),
                maker: Arc::new(
                    move |definition: &CapabilityDef, paths: &car_config::Paths| {
                        if shipped.contains(&definition.id) {
                            // Nothing made here reaches this PC (refused.rs): asked, refused, read and bare, or none.
                            let made = match refused::made(&definition.id) {
                                refused::Made::Asked => {
                                    worlds::make(definition, paths, id, &folder).flatten()
                                }
                                refused::Made::Refused => refused::make(&definition.id, paths),
                                refused::Made::Bare => {
                                    car_adv::capabilities::make(definition, paths)
                                }
                                refused::Made::Withheld => None,
                            };
                            // a test's patch of the reference class's hook raises here too (hooked.rs)
                            return hooked::wrap(&definition.id, id, made);
                        }
                        // A test's `make` that raised: its class (and the class it came from) said to car-adv's
                        // runtime, which lets it out of `_code_of` and names it in the log (S7.3d2's make_raised),
                        // as the reference's `definition.make(paths)` raising does - never a TypeError of no code.
                        let answer = match wire::ask(
                            "make",
                            vec![("session", int(id)), ("capability", text(&definition.id))],
                        ) {
                            Ok(answer) => answer,
                            Err(raised) => {
                                car_adv::runtime::make_raised(raised);
                                return None;
                            }
                        };
                        if matches!(answer, Value::Null) {
                            return None;
                        }
                        // seat proxy5e2: the test's own report flow (proxy5e_flow.py), car-adv's code of it
                        if let Some(made) = ops_proxy5e_flow::code_of(&answer) {
                            return made;
                        }
                        let code: Box<dyn Code> = Box::new(ProxyCode {
                            session: id,
                            capability: definition.id.clone(),
                            own: words(field(&answer, "own")),
                        });
                        Some(code)
                    },
                ),
                tokens: Arc::new(car_adv_platform::credentials::SystemTokens),
                log: Some(Arc::new(move |said: &str| {
                    let _ = wire::ask("log", vec![("session", int(id)), ("line", text(said))]);
                })),
                auto_check: Some(Arc::new(move || {
                    let _ = wire::ask(
                        "edge",
                        vec![
                            ("session", int(id)),
                            ("name", text("auto_check")),
                            ("args", Value::Array(Vec::new())),
                        ],
                    );
                })),
            };
            Kind::Runtime(Shared::new(paths, options))
        }
        _ => return Err(Fault::new("ValueError", "kind")),
    };
    let session = Rc::new(Session {
        id,
        kind: made,
        objects: RefCell::new(HashMap::new()),
        next: Cell::new(0),
    });
    SESSIONS.with(|sessions| sessions.borrow_mut().insert(id, session));
    Ok(Value::Null)
}

// ------------------------------------------------------------------ the runtime

fn said_reply(session: &Session, said: Said) -> Value {
    match said {
        Said::Defer => object([("defer", Value::Bool(true))]),
        Said::Backend => object([("backend", Value::Bool(true))]),
        Said::Word(word) => object([("word", text(word.as_str()))]),
        Said::Value(value) => object([("value", value)]),
        Said::Tuple(items) => object([("tuple", Value::Array(items))]),
        Said::Set(items) => object([("set", Value::Array(items))]),
        Said::Channel(boxed) => match object_of(&*boxed) {
            Some(id) => object([("object", int(id))]),
            None => {
                // seat proxy5a3: the chat's and the prompt queue's channels go back marked with their capability
                let capability = ops_proxy5a3::capability_of(&*boxed);
                let mut kept = session.keep(Held::Channel(boxed), "channel");
                if let (Some(capability), Value::Object(map)) = (capability, &mut kept) {
                    map.insert(Str::new("capability"), text(&capability));
                }
                kept
            }
        },
        Said::Route(boxed) => match object_of(&*boxed) {
            Some(id) => object([("object", int(id))]),
            None => session.keep(Held::Route(boxed), "route"),
        },
        Said::Errand(boxed) => match object_of(&*boxed) {
            Some(id) => object([("object", int(id))]),
            None => session.keep(Held::Errand(boxed), "errand"),
        },
        Said::StartRoute(boxed) => match object_of(&*boxed) {
            Some(id) => object([("object", int(id))]),
            None => session.keep(Held::Start(boxed), "start"),
        },
    }
}

fn point_of(value: &Value) -> Result<Point, Fault> {
    word(value)
        .and_then(Point::parse)
        .ok_or_else(|| Fault::new("ValueError", "not a point"))
}

/// The view the test handed this call, by its id, while the call runs.
fn with_view<R>(view: Value, body: impl FnOnce() -> R) -> R {
    VIEWS.with(|views| views.borrow_mut().push(view));
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            let _ = VIEWS.try_with(|views| views.borrow_mut().pop());
        }
    }
    let _pop = Pop;
    body()
}

fn states_pairs(states: &car_adv_policy::arming::States) -> Value {
    Value::Array(
        states
            .0
            .iter()
            .map(|(id, state)| Value::Array(vec![text(id), text(state.as_str())]))
            .collect(),
    )
}

fn maybe_words(found: Option<Vec<String>>) -> Value {
    match found {
        None => object([("defer", Value::Bool(true))]),
        Some(found) => object([(
            "value",
            Value::Array(found.iter().map(|each| text(each)).collect()),
        )]),
    }
}

fn runtime_call(
    session: &Session,
    shared: &Arc<Shared>,
    method: &str,
    args: &[Value],
    kwargs: &Map,
    line: &Value,
) -> Result<Value, Fault> {
    let c = Call { args, kwargs };
    let view = || ProxyView {
        session: session.id,
        id: field(line, "view").clone(),
    };
    let errands =
        |found: Result<Option<car_adv::runtime::tick::Errands>, car_adv::runtime::Raise>| {
            Ok::<Value, Fault>(match found? {
                Some(errands) => {
                    // `_Errands.errands`' capabilities, which a test reads (seat proxy5b4)
                    let ids = Value::Array(
                        errands
                            .capabilities()
                            .iter()
                            .map(|each| text(each))
                            .collect(),
                    );
                    let mut kept = session.keep(Held::Errand(Box::new(errands)), "errands");
                    if let Value::Object(map) = &mut kept {
                        map.insert(Str::new("errands"), ids);
                    }
                    kept
                }
                None => object([("defer", Value::Bool(true))]),
            })
        };
    let viewed = field(line, "view").clone();
    match method {
        "states" => {
            let fresh = car_machine::pyval::truthy(&c.or(None, "fresh", Value::Bool(false)));
            let live = words(&c.opt(None, "live"));
            let live: Vec<&str> = live.iter().map(String::as_str).collect();
            Ok(shared.enter(|runtime| states_pairs(&runtime.states(fresh, &live))))
        }
        "wants" => {
            let point = point_of(&c.need(Some(0), "point")?)?;
            Ok(Value::Bool(shared.enter(|runtime| runtime.wants(point))))
        }
        "ask" => {
            let point = point_of(&c.need(Some(0), "point")?)?;
            let rest: Vec<&Value> = args.iter().skip(1).collect();
            let said = ops_proxy5f::asking(line, session.id, || {
                shared.enter(|runtime| runtime.ask(point, &rest))
            })?;
            Ok(said_reply(session, said))
        }
        "start_route" => {
            let said = shared.enter(|runtime| runtime.start_route(&c.opt(Some(0), "request")))?;
            Ok(said_reply(session, said))
        }
        "send_again" => ops_proxy5f::send_again(session, shared, args), // seat proxy5f2
        "start_held" => Ok(shared.enter(|runtime| runtime.start_held())),
        "supervise" => {
            let said = shared.enter(|runtime| runtime.supervise(&c.opt(Some(0), "facts")))?;
            Ok(said_reply(session, said))
        }
        "supervise_held" => Ok(shared.enter(|runtime| runtime.supervise_held())),
        "tick" => with_view(viewed, || {
            errands(shared.enter(|runtime| runtime.tick(&view())))
        }),
        "resident" => with_view(viewed, || {
            errands(shared.enter(|runtime| runtime.resident(&view())))
        }),
        "records" => with_view(viewed, || {
            let found = shared.enter(|runtime| runtime.records(&view()))?;
            Ok(if found.is_empty() {
                object([("defer", Value::Bool(true))])
            } else {
                object([("value", Value::Array(found))])
            })
        }),
        "partition" => {
            let found = shared.enter(|runtime| runtime.partition(&c.opt(Some(0), "records")))?;
            Ok(match found {
                Some(found) => object([("value", found)]),
                None => object([("defer", Value::Bool(true))]),
            })
        }
        "moved" => {
            let state = c.opt(Some(1), "state");
            shared.enter(|runtime| {
                runtime.moved(&c.opt(Some(0), "record"), word(&state).unwrap_or_default())
            })?;
            Ok(object([("defer", Value::Bool(true))]))
        }
        "sessions" => Ok(maybe_words(shared.enter(|runtime| runtime.sessions())?)),
        "eligibility" => Ok(maybe_words(shared.enter(|runtime| runtime.eligibility())?)),
        "conversation_off" => {
            shared.enter(|runtime| runtime.conversation_off(&c.opt(Some(0), "thread_id")))?;
            Ok(Value::Null)
        }
        // S7.3a: `surfaces.<part>(runtime, ...)` - `answer` (name, facts), `bridge` (command, argument), `mcp`
        // (facts), and each view of a runtime alone. An answer is {"value"} or {"defer"} (DEFER).
        "surface" => {
            use car_adv_control::surfaces;
            let part = c.need(Some(0), "part")?;
            let answer =
                |found: Result<Option<Value>, car_adv_store::state::Error>| -> Result<Value, Fault> {
                    Ok(match found? {
                        Some(found) => object([("value", found)]),
                        None => object([("defer", Value::Bool(true))]),
                    })
                };
            let map = |found: Map| Ok(object([("value", Value::Object(found))]));
            // seat page: a module function the test patched is asked of it while car-adv answers (ops_page.rs)
            ops_page::asking(session.id, || {
                shared.enter(|runtime| match word(&part).unwrap_or_default() {
                    "answer" => {
                        let name = c.need(Some(1), "name")?;
                        let Some(name) = word(&name).and_then(car_policy::plug::Surface::parse)
                        else {
                            return Ok(object([("defer", Value::Bool(true))]));
                        };
                        answer(surfaces::answer(runtime, name, &c.opt(Some(2), "facts")))
                    }
                    "bridge" => answer(surfaces::bridge(
                        runtime,
                        &c.opt(Some(1), "command"),
                        &c.opt(Some(2), "argument"),
                    )),
                    "mcp" => answer(surfaces::mcp(runtime, &c.opt(Some(1), "facts"))),
                    "badge" => map(surfaces::badge(runtime)),
                    "status" => map(surfaces::status(runtime)?),
                    "meter_view" => map(surfaces::meter_view(runtime)?),
                    "notice_view" => map(surfaces::notice_view(runtime)),
                    "update_view" => map(surfaces::update_view(runtime)),
                    "account_view" => map(surfaces::account_view(runtime)),
                    "autoswitch_view" => map(surfaces::autoswitch_view(runtime)),
                    "diagnostics" => map(surfaces::diagnostics(runtime)),
                    "feed_view" => map(surfaces::feed_view(runtime)),
                    "fleet_view" => map(surfaces::fleet_view(runtime)),
                    "rows" => map(surfaces::rows(runtime)),
                    "runs" => Ok(object([("value", Value::Array(surfaces::runs(runtime)))])),
                    other => Err(Fault::new(
                        "AttributeError",
                        &format!("surfaces has no {other}"),
                    )),
                })
            })
        }
        // seat proxy5a3: a shipped code's own `Scoped` as a test reaches it on the code (ops_proxy5a3.rs)
        "code_scoped" => ops_proxy5a3::code_scoped(shared, line, c),
        // seat proxy5a3: a state read the test replaced on the runtime's state, asked of it (car-adv Faults::replace)
        "replace" => {
            let method = c.need(Some(0), "method")?;
            let on = car_machine::pyval::truthy(&c.or(Some(1), "on", Value::Bool(true)));
            shared.enter(|runtime| {
                ops_proxy5a3::replace(runtime, session.id, word(&method).unwrap_or_default(), on)
            });
            Ok(Value::Null)
        }
        // seat proxy5h: a state method the test replaced on this runtime's state (ops_proxy5h.rs `told`)
        "p5h_replaced" => {
            shared.enter(|runtime| ops_proxy5h::told(session.id, &runtime.state, args))
        }
        "fault" => {
            let method = c.need(Some(0), "method")?;
            let raises = car_machine::pyval::truthy(&c.or(Some(1), "raises", Value::Bool(true)));
            shared.enter(|runtime| {
                runtime
                    .faults
                    .set(word(&method).unwrap_or_default(), raises)
            });
            Ok(Value::Null)
        }
        "make" => {
            let capability = c.need(Some(0), "capability")?;
            shared
                .enter(|runtime| runtime.make(word(&capability).unwrap_or_default()))
                .map_err(|raised| Fault::class(&raised.class))?;
            Ok(Value::Null)
        }
        "code_call" => {
            // A shipped code's own method, as the test's RustCode calls it (worlds.py): the stop's `notices(now)` and
            // the pause's `holding()`.
            let capability = c.need(Some(0), "capability")?;
            let method = c.need(Some(1), "method")?;
            let arguments = c.opt(Some(2), "args");
            shared.enter(|runtime| -> Result<Value, Fault> {
                let cell = runtime
                    .code(word(&capability).unwrap_or_default())
                    .map_err(|raised| Fault::class(&raised.class))?;
                let mut code = cell.try_borrow_mut().expect("already borrowed");
                // seat proxy5a3: prompt_queue's `sender(record, backend)` and `watched_due(view)` as a test calls them
                if let Some(found) = with_view(viewed.clone(), || {
                    ops_proxy5a3::code_call(
                        &mut **code,
                        word(&capability).unwrap_or_default(),
                        word(&method).unwrap_or_default(),
                        &arguments,
                        &view(),
                    )
                }) {
                    return found.map(|said| said_reply(session, said));
                }
                // seat proxy5b2: the resident's P8 / P22 as a test calls them on the code (`code.tick({})`)
                if let Some(point @ ("tick" | "resident")) = word(&method) {
                    let view = ProxyView {
                        session: session.id,
                        id: field(line, "view").clone(),
                    };
                    let found = with_view(field(line, "view").clone(), || {
                        if point == "tick" {
                            code.tick(&view)
                        } else {
                            code.resident(&view)
                        }
                    });
                    return found
                        .map(|said| said_reply(session, said))
                        .map_err(|raised| Fault::class(&raised.class));
                }
                // seat proxy5h: the hooks it forwards (goal_continuation's `gate`)
                if let Some(found) = ops_proxy5h::code_call(&mut **code, &method, &arguments) {
                    return found;
                }
                // seat proxy4a2: the pause's P3 `holds(record)` as a test calls it on the code (its Code hook)
                if word(&method) == Some("holds") {
                    let record = match &arguments {
                        Value::Array(items) => items.first().cloned().unwrap_or(Value::Null),
                        _ => Value::Null,
                    };
                    return match code.holds(&record) {
                        Some(Ok(found)) => Ok(found),
                        Some(Err(raised)) => Err(Fault::class(&raised.class)),
                        None => Err(Fault::new("AttributeError", "no such method of this code")),
                    };
                }
                // seat proxy5a: silent_continuation's P15 `delivery(record)` as a test calls it on the code
                if word(&method) == Some("delivery") {
                    let record = match &arguments {
                        Value::Array(items) => items.first().cloned().unwrap_or(Value::Null),
                        _ => Value::Null,
                    };
                    return code
                        .delivery(&record)
                        .map(ops_proxy4a::said)
                        .map_err(|raised| Fault::class(&raised.class));
                }
                // seat proxy5a2: goal_continuation's P16 `unloaded(record)` as a test calls it on the code: the code itself
                // where it names its route
                if word(&method) == Some("unloaded") {
                    let record = match &arguments {
                        Value::Array(items) => items.first().cloned().unwrap_or(Value::Null),
                        _ => Value::Null,
                    };
                    return code
                        .unloaded(&record)
                        .map(ops_proxy5a2::said_here)
                        .map_err(|raised| Fault::class(&raised.class));
                }
                // seat proxy5g: wake_for_reset's watch, `code.look()` (ops_proxy5g.rs)
                if let Some(found) =
                    ops_proxy5g::code_call(&mut **code, word(&method).unwrap_or_default())
                {
                    return found;
                }
                // seat proxy5i: a hook a test calls on the code by name (worlds.py RustCode SAID: reset_credit's schedule)
                if let Some(found) = ops_proxy5i::code_call(
                    code.as_mut(),
                    word(&method).unwrap_or_default(),
                    &arguments,
                ) {
                    return found;
                }
                // seat proxy4a2: window_anchor's memory between its two reads (`code._pending`), car-adv's test seam
                if word(&method) == Some("_pending") {
                    let anchor = code
                        .as_any()
                        .and_then(|any| any.downcast_mut::<car_adv::engine::anchor::WindowAnchor>())
                        .ok_or_else(|| {
                            Fault::new("AttributeError", "no such method of this code")
                        })?;
                    return Ok(anchor.pending_seen().unwrap_or(Value::Null));
                }
                // seat proxy5e: stop_hook_continuation's P8 `tick(view)` as a test calls it on the code
                if word(&method) == Some("tick") {
                    return crate::ops_proxy5e_hook::tick(&mut **code, &view());
                }
                let stop = code
                    .as_any()
                    .and_then(|any| any.downcast_mut::<car_adv::engine::usagestop::UsageStop>())
                    .ok_or_else(|| Fault::new("AttributeError", "no such method of this code"))?;
                // `notices`, `holding`, seat proxy5c2's `_mark()` and seat inthost's (H3a) `_count`, `_waiting`, `_once`
                // and `_notice`: the stop's own methods (hooked.rs `stop_method`)
                let method = word(&method).unwrap_or_default();
                crate::hooked::stop_method(stop, method, &arguments).map_err(|class| {
                    if class == "AttributeError" {
                        Fault::new("AttributeError", method)
                    } else {
                        Fault::class(&class)
                    }
                })
            })
        }
        "acted" => Ok(Value::Array(
            shared
                .enter(|runtime| runtime.acted_entries())
                .into_iter()
                .map(|(key, entries)| {
                    Value::Array(vec![
                        text(&key),
                        Value::Array(
                            entries
                                .into_iter()
                                .map(|(point, capability, word)| {
                                    Value::Array(vec![
                                        text(&point),
                                        text(&capability),
                                        word.as_deref().map_or(Value::Null, text),
                                    ])
                                })
                                .collect(),
                        ),
                    ])
                })
                .collect(),
        )),
        "claim" => {
            // P11 over the proxy (seat proxy3): core's claim, in the test's process, asks the plug's ledger on its own
            // connection; that connection's file crosses here and car-adv's ledger runs on a connection of its own to
            // it (claim.rs).
            let file = c.opt(Some(0), "file");
            let record = c.opt(Some(1), "record");
            let now = float(&c.need(Some(2), "now")?);
            let mut carried = Vec::new();
            for each in list(&c.opt(Some(3), "carried")) {
                carried.push(point_of(&each)?);
            }
            let answered = shared.enter(|runtime| {
                claim::on_file(word(&file), |ledger| {
                    runtime.claim(ledger, &record, now, &carried)
                })
            })?;
            Ok(match answered {
                Some(alternative) => object([("word", text(alternative.as_str()))]),
                None => object([("defer", Value::Bool(true))]),
            })
        }
        "action" => {
            let capability = c.need(Some(0), "capability")?;
            shared
                .enter(|runtime| {
                    runtime
                        .action(word(&capability).unwrap_or_default())
                        .map(|_| ())
                })
                .map_err(|why| Fault::new("ValueError", why))?;
            Ok(Value::Null)
        }
        _ => Err(Fault::new("AttributeError", method)),
    }
}

fn object_call(session: &Session, number: i64, method: &str, line: &Value) -> Result<Value, Fault> {
    let objects = session.objects.borrow();
    let held = objects
        .get(&number)
        .ok_or_else(|| Fault::class("RuntimeError"))?;
    // The object stays in the table while it runs: take a raw pointer, so a nested call can reach the table.
    let held: *const Held = held;
    drop(objects);
    // SAFETY: an object is removed only by `close` of its session, which the test never sends while a call of that
    // session is waiting on it; the table's other entries may be added meanwhile (a HashMap keeps each boxed value's
    // contents in place: the box's heap address does not move when the map grows).
    let held = unsafe { &*held };
    let args = list(field(line, "args"));
    let arg = |index: usize| args.get(index).cloned().unwrap_or(Value::Null);
    let view = ProxyView {
        session: session.id,
        id: field(line, "view").clone(),
    };
    match (held, method) {
        (Held::Errand(errand), "run") => with_view(field(line, "view").clone(), || {
            // core's errand guard, the test's own (seat proxy4a): `with guard() as permitted` entered and left over
            // the pipe around the body, `permitted is True` its answer; a guard that raises is the errand's raise.
            let mut guards = |body: &mut dyn FnMut(bool) -> Value| {
                let permitted = wire::ask(
                    "errand_guard",
                    vec![("session", int(session.id)), ("method", text("enter"))],
                )
                .map_err(|_| car_policy::plug::HookFailed)?;
                let found = body(matches!(permitted, Value::Bool(true)));
                wire::ask(
                    "errand_guard",
                    vec![("session", int(session.id)), ("method", text("exit"))],
                )
                .map_err(|_| car_policy::plug::HookFailed)?;
                Ok(found)
            };
            errand
                .run(&view, &mut guards)
                .map_err(|_| Fault::class("Exception"))
        }),
        (Held::Channel(channel), "send") => {
            let prompt = arg(1).into_text().unwrap_or_else(|_| Str::new(""));
            let client = arg(2);
            Ok(channel.send(
                word(&arg(0)).unwrap_or_default(),
                &prompt,
                word(&client),
                &|| true,
            ))
        }
        (Held::Channel(channel), "pools") => match channel.pools_said() {
            Some(Ok(value)) => Ok(value),
            Some(Err(_)) => Err(Fault::class("Exception")),
            None => Err(Fault::class("AttributeError")),
        },
        (Held::Route(route), "resume") => {
            let words_ = arg(1).into_text().ok();
            let client = arg(2);
            // core's `still_unloaded` look (seat proxy3): asked back of the test while the route runs, its answer a
            // yes only where it is `True` and a raise a no (the reference's `_yes`)
            let session_id = session.id;
            let still = move || {
                matches!(
                    wire::ask("still", vec![("session", int(session_id))]),
                    Ok(Value::Bool(true))
                )
            };
            let look: Option<&dyn Fn() -> bool> =
                car_machine::pyval::truthy(&arg(3)).then_some(&still as &dyn Fn() -> bool);
            Ok(route.resume(
                word(&arg(0)).unwrap_or_default(),
                look,
                words_.as_ref(),
                word(&client),
            ))
        }
        (Held::Route(route), "takes_words") => route
            .takes_words()
            .map(Value::Bool)
            .map_err(|_| Fault::class("Exception")),
        (Held::Start(start), "start") => Ok(start.start(&words(&arg(0)))),
        (Held::Start(start), "told") => {
            start.told(word(&arg(0)).unwrap_or_default());
            Ok(Value::Null)
        }
        _ => Err(Fault::new("AttributeError", method)),
    }
}

// ------------------------------------------------------------------ arming

fn definition_of(registry: &Registry, value: &Value) -> Result<CapabilityDef, Fault> {
    if let Some(id) = word(value) {
        return registry
            .get(id)
            .cloned()
            .ok_or_else(|| Fault::class("AttributeError"));
    }
    defs::from_json(value).map_err(|_| Fault::class("AttributeError"))
}

fn arming_call(
    runtime: &car_adv::runtime::Runtime,
    method: &str,
    args: &[Value],
    kwargs: &Map,
) -> Result<Value, Fault> {
    let c = Call { args, kwargs };
    let engine = runtime.arming();
    let undecodable = |_| Fault::class(car_adv_policy::statement::Undecodable::CLASS);
    let maybe = |value: Value| match value {
        Value::Null => None,
        other => Some(other),
    };
    Ok(match method {
        "arm" => engine
            .arm(&ArmRequest {
                capability: c.need(Some(0), "capability")?,
                state: c.need(None, "state")?,
                revision: c.need(None, "revision")?,
                generation: c.need(None, "generation")?,
                acknowledged_version: c.opt(None, "acknowledged_version"),
                warnings: c.opt(None, "warnings"),
                also: c.opt(None, "also"),
                keep_on: c.or(None, "keep_on", Value::Bool(false)),
                actor: c.need(None, "actor")?,
            })
            .map_err(undecodable)?,
        "disarm" => engine.disarm(&c.need(Some(0), "capability")?, &c.need(None, "actor")?),
        "all_off" => engine.all_off(&c.need(None, "actor")?),
        "edition_entered" => int(engine.edition_entered()?),
        "resender" => ops_proxy5f::resender(runtime, args)?, // seat proxy5f2
        "set_keep_on" => engine.set_keep_on(&KeepRequest {
            capability: c.need(Some(0), "capability")?,
            keep_on: c.need(Some(1), "keep_on")?,
            send_again: c.or(None, "send_again", Value::Bool(false)),
            generation: c.need(None, "generation")?,
            confirmed: c.opt(None, "confirmed"),
            actor: c.need(None, "actor")?,
        }),
        "set_global_hourly" => engine.set_global_hourly(
            &c.need(Some(0), "value")?,
            &c.need(None, "generation")?,
            &c.need(None, "actor")?,
        ),
        "set_option" => engine.set_option(
            &c.need(Some(0), "capability")?,
            &c.need(Some(1), "key")?,
            &c.need(Some(2), "value")?,
            &c.need(None, "generation")?,
            &c.need(None, "actor")?,
        ),
        "wordings_view" => engine.wordings_view(&c.need(Some(0), "capability")?),
        "set_wording" => engine.set_wording(
            &c.need(Some(0), "capability")?,
            &c.need(Some(1), "key")?,
            &c.need(Some(2), "words")?,
            &c.need(None, "generation")?,
            &c.need(None, "actor")?,
        ),
        "add_rule" => engine.add_rule(
            &c.need(Some(0), "tag")?,
            &c.need(Some(1), "status_from")?,
            &c.need(Some(2), "status_to")?,
            &c.need(Some(3), "category")?,
            &c.need(None, "generation")?,
            &c.need(None, "actor")?,
        ),
        "remove_rule" => engine.remove_rule(
            &c.need(Some(0), "rule")?,
            &c.need(None, "generation")?,
            &c.need(None, "actor")?,
        ),
        "rules_view" => engine.rules_view(),
        "samples_view" => engine.samples_view(),
        "listing" => engine.listing(),
        "statement" => {
            let definition = definition_of(&runtime.registry, &c.need(Some(0), "definition")?)?;
            let locale = c.opt(Some(1), "locale");
            engine
                .statement(&definition, word(&locale))
                .map_err(undecodable)?
        }
        "check" => {
            let definition = definition_of(&runtime.registry, &c.need(Some(0), "definition")?)?;
            let view = maybe(c.opt(Some(1), "view"));
            let table = maybe(c.opt(None, "table")).map(|table| proxied::table_of(&table));
            engine.check(&definition, view.as_ref(), table.as_ref(), None)
        }
        "warnings" => {
            let definition = definition_of(&runtime.registry, &c.need(Some(0), "definition")?)?;
            let view = maybe(c.opt(Some(1), "view"));
            Value::Array(
                engine
                    .warnings(&definition, view.as_ref())
                    .iter()
                    .map(|warning| text(warning.as_str()))
                    .collect(),
            )
        }
        "verdict" => {
            let measurement = c.need(Some(0), "measurement")?;
            match engine.verdict(word(&measurement).unwrap_or_default()) {
                Ok(found) => found.map_or(Value::Null, text),
                Err(_) => return Err(Fault::class("ValueError")),
            }
        }
        "current" => {
            let view = maybe(c.opt(None, "view"));
            let policy = maybe(c.opt(None, "policy")).map(|found| policy_of(&found));
            states_pairs(&engine.current(view.as_ref(), policy.as_ref()))
        }
        "read" => {
            let view = maybe(c.opt(None, "view"));
            let policy = maybe(c.opt(None, "policy")).map(|found| policy_of(&found));
            let live = words(&c.opt(None, "live"));
            let live: Vec<&str> = live.iter().map(String::as_str).collect();
            let found = engine.read(view.as_ref(), policy.as_ref(), &live);
            Value::Array(vec![
                states_pairs(&found.states),
                Value::Array(
                    found
                        .since
                        .iter()
                        .map(|(id, since)| {
                            Value::Array(vec![text(id), since.map_or(Value::Null, Value::Float)])
                        })
                        .collect(),
                ),
                Value::Bool(found.failed),
            ])
        }
        "trip" => {
            let capability = c.need(Some(0), "capability")?;
            let reason = c.need(Some(1), "reason")?;
            let reason = word(&reason)
                .and_then(car_adv_machine::vocabulary::parse::<OffReason>)
                .ok_or_else(|| Fault::class("ValueError"))?;
            match engine.trip(word(&capability).unwrap_or_default(), reason) {
                Ok(done) => Value::Bool(done),
                Err(_) => return Err(Fault::class("ValueError")),
            }
        }
        "kept" => {
            let capability = c.need(Some(0), "capability")?;
            Value::Bool(engine.kept(word(&capability).unwrap_or_default()))
        }
        "moved" => {
            let state = c.need(Some(1), "state")?;
            Value::Bool(engine.moved(
                &c.need(Some(0), "record")?,
                word(&state).unwrap_or_default(),
            ))
        }
        "view" => engine.view(),
        "live_view" => engine.live_view(),
        "measured" => {
            let view = maybe(c.opt(Some(0), "view"));
            Value::Array(
                engine
                    .measured(view.as_ref())
                    .iter()
                    .map(|(m, (v, e))| {
                        Value::Array(vec![text(m.as_str()), text(v.as_str()), text(e)])
                    })
                    .collect(),
            )
        }
        "checked" => {
            let view = maybe(c.opt(Some(0), "view"));
            Value::Array(
                engine
                    .checked(view.as_ref())
                    .iter()
                    .map(|(m, r)| Value::Array(vec![text(m.as_str()), text(r.as_str())]))
                    .collect(),
            )
        }
        "policy" => engine.policy().as_json(),
        "why" => Value::Array(
            engine
                .why()
                .iter()
                .map(|(id, word)| Value::Array(vec![text(id), text(word)]))
                .collect(),
        ),
        _ => return Err(Fault::new("AttributeError", method)),
    })
}

impl From<car_adv_policy::seam::StateFault> for Fault {
    fn from(fault: car_adv_policy::seam::StateFault) -> Fault {
        match fault {
            car_adv_policy::seam::StateFault::State => Fault::class("StateError"),
            car_adv_policy::seam::StateFault::Stale => Fault::class("StaleGeneration"),
            car_adv_policy::seam::StateFault::Other { class, message } => {
                Fault::new(class, &message)
            }
            car_adv_policy::seam::StateFault::Refused(why) => Fault {
                class: "Refused".to_owned(),
                message: String::new(),
                word: Some(why.as_str().to_owned()),
            },
        }
    }
}
