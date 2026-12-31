//! advserve's report.flow (seat proxy5e2; advproxy `proxy5e_flow.py`): the compatibility report's jobs, car-adv's
//! `report::flow::Flow`, made two ways.
//!
//! * **The test's own flow** (`flow.Flow(paths, runner=..., ...)`, which a test's `make` hands the runtime): the call
//!   `p5e` `flow.new` makes car-adv's `Flow::new(paths, Config)` for the forwarder's session, every hand of it asked of
//!   the test on **the flow's second pipe** (proxy5e_side.py): the job threads ask gh, the clock, the view, the Codex
//!   home, the version and the Windows build while the Dashboard's bridge goes on on the main pipe, so a hand that holds
//!   (MutexTests' slow gh) and the test's next command cross as the reference's threads do. The runtime's make answers
//!   `{"flow": session}` and advserve hands car-adv's runtime a `ReportCode` of that flow ([`code_of`]), which surfaces'
//!   `report()` reaches. `flow.job` is car-adv's `Flow::job`.
//! * **The shipped flow** (`report.make(paths)`, `Flow(paths)`: scripts/build/advanced_shots.py's seed): compat_report is ASKED
//!   (refused.rs), its hands asked of the test's runtime as a world (`p5e_flow`), on the main pipe - the job thread's
//!   asks queue (wire.rs `beside`, `compat-report`) and are asked as the test's next command begins or ends.
//!
//! Either way the home's mutex is car-adv's own (`ReportMutex` over car-platform's kept mutex, named as core names it:
//! the test's HOLDER sees it), the runtime's asks go through car-adv's runtime (main pipe), and gh never runs here: a
//! runner the test handed is asked, and the reference's own `run_process` - which would start gh - refuses as a gh that
//! cannot be started (OSError). Nothing reaches this PC's Codex home (the default home is asked inside the run's temp
//! tree), its network or its gh.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use car_adv::capabilities::Code;
use car_adv::capabilities::report::ReportCode;
use car_adv_control::report::document::Facts;
use car_adv_control::report::flow::{Config, Flow};
use car_adv_control::report::github::{Answer, Call, RunError, Runner};
use car_adv_control::report::reading::WatcherView;
use car_adv_control::report::seam::{Busy, CodexHome, HomeMutex};
use car_machine::json::Value;
use car_platform::sync::KeptMutex;

use crate::ops_proxy5e_hook::Side;
use crate::wire::{field, word};
use crate::{Fault, integer, list};

/// One question to the test about a flow: `name` with `fields`, its answer or the class it raised.
type Ask = Arc<dyn Fn(&str, Vec<(&str, Value)>) -> Result<Value, String> + Send + Sync>;

thread_local! {
    /// The test's flows, by the forwarder's session.
    static FLOWS: RefCell<HashMap<i64, Arc<Flow>>> = RefCell::new(HashMap::new());
}

/// A session the test let go: its flow with it (the runtime's code keeps its own hold).
pub fn forget(id: i64) {
    FLOWS.with(|flows| flows.borrow_mut().remove(&id));
}

/// The runtime's make answered `{"flow": session}`: car-adv's code of that flow.
pub fn code_of(answer: &Value) -> Option<Option<Box<dyn Code>>> {
    let Value::Int(_) = field(answer, "flow") else {
        return None;
    };
    let id = integer(field(answer, "flow"));
    let flow = FLOWS.with(|flows| flows.borrow().get(&id).cloned())?;
    Some(Some(Box::new(ReportCode { flow })))
}

fn text_of(value: &Value) -> String {
    word(value).unwrap_or_default().to_owned()
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// The test's runner, asked for one gh (proxy5e_github.py `_runner_seam`'s answer).
struct AskedRunner(Ask);

impl Runner for AskedRunner {
    fn run(&self, call: &Call) -> Result<Answer, RunError> {
        let found = (self.0)(
            "runner",
            vec![("call", crate::ops_proxy5e_github::call_value(call))],
        )
        .map_err(RunError::Raised)?;
        if matches!(field(&found, "timeout"), Value::Bool(true)) {
            return Err(RunError::Timeout);
        }
        if let Some(class) = word(field(&found, "failed")) {
            return Err(RunError::Failed(match class {
                "ValueError" => "ValueError",
                "SubprocessError" => "SubprocessError",
                _ => "OSError",
            }));
        }
        let answer = list(field(&found, "answer"));
        Ok((
            integer(&arg(&answer, 0)),
            text_of(&arg(&answer, 1)),
            text_of(&arg(&answer, 2)),
        ))
    }
}

/// The reference's own `run_process` under the proxy: gh is never started here - as a gh that cannot be started.
struct NoProcess;

impl Runner for NoProcess {
    fn run(&self, _call: &Call) -> Result<Answer, RunError> {
        Err(RunError::Failed("OSError"))
    }
}

/// `view()` (the test's), else the records module's `watcher_view(paths)`, asked when car-adv reads it.
struct AskedView(Ask);

impl WatcherView for AskedView {
    fn view(&self) -> Option<Value> {
        match (self.0)("view", Vec::new()) {
            Ok(found) => match field(&found, "view") {
                Value::Null => None,
                seen => Some(seen.clone()),
            },
            Err(_) => None,
        }
    }
}

/// `config.version()` and the document module's `windows_version()`, as the test has them.
struct AskedFacts(Ask);

impl Facts for AskedFacts {
    fn product_version(&self) -> String {
        (self.0)("version", Vec::new())
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
            .unwrap_or_default()
    }

    fn windows_version(&self) -> Option<String> {
        (self.0)("windows", Vec::new())
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }
}

/// `inuse.home(paths)` as the test has it, inside the run's temp tree (worlds._inside_run), or the class it raised.
struct AskedHome(Ask);

impl CodexHome for AskedHome {
    fn home(&self, _paths: &car_config::Paths) -> Result<PathBuf, String> {
        let found = (self.0)("codex_home", Vec::new())?;
        word(field(&found, "home"))
            .map(PathBuf::from)
            .ok_or_else(|| "TypeError".to_owned())
    }
}

/// `ReportMutex(paths)` over car-platform's kept mutex, named for the test's home (`Path.home()` as the test has it:
/// its HOLDER child and the reference's own name the mutex from it) - asked once, as the flow is made.
struct HomeKept(KeptMutex);

impl HomeMutex for HomeKept {
    fn take(&self) -> Result<bool, Busy> {
        self.0.take().map_err(|_| Busy)
    }
    fn give(&self) {
        self.0.give();
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Float(each) => *each,
        Value::Int(whole) => whole.as_i64().map_or(0.0, |each| each as f64),
        _ => 0.0,
    }
}

/// The flow's Config over `ask`: every hand asked but the home's mutex, the tokens, the OS and the local clock, which are
/// the product's (`product::worlds::report_config`'s).
fn config(paths: &car_config::Paths, ask: &Ask, given: &Value) -> Config {
    // the folder advserve runs in (the tree's root): report_config's facts, watcher and unsafe places, all replaced here
    let root = std::env::current_dir().unwrap_or_default();
    let mut made = car_adv::product::worlds::report_config(paths, &root);
    let has = |name: &str| matches!(field(given, name), Value::Bool(true));
    let home = ask("home", Vec::new())
        .ok()
        .and_then(|found| word(&found).map(str::to_owned))
        .unwrap_or_default();
    made.make_mutex = Box::new(move |paths: &car_config::Paths| {
        Box::new(HomeKept(KeptMutex::new(
            &car_adv_control::report::seam::mutex_name(paths, &home),
        ))) as Box<dyn HomeMutex>
    });
    made.runner = if has("runner") {
        Arc::new(AskedRunner(Arc::clone(ask)))
    } else {
        Arc::new(NoProcess)
    };
    let find = Arc::clone(ask);
    made.find = Some(Arc::new(move || {
        find("find_gh", Vec::new())
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }));
    if has("sleep") {
        let sleep = Arc::clone(ask);
        made.sleep = Arc::new(move |seconds: f64| {
            let _ = sleep("sleep", vec![("seconds", Value::Float(seconds))]);
        });
    }
    let clock = Arc::clone(ask);
    made.clock = Arc::new(move || clock("clock", Vec::new()).map_or(0.0, |now| number(&now)));
    made.product_version = word(field(given, "product_version")).map(str::to_owned);
    made.windows = word(field(given, "windows")).map(str::to_owned);
    made.codex_home = word(field(given, "codex_home")).map(PathBuf::from);
    made.view = Some(Arc::new(AskedView(Arc::clone(ask))));
    made.facts = Arc::new(AskedFacts(Arc::clone(ask)));
    made.homes = Arc::new(AskedHome(Arc::clone(ask)));
    let patched = Arc::clone(ask);
    made.patched = Some(Arc::new(move |name: &str| {
        patched("patched", vec![("function", Value::from(name))])
            .ok()
            .and_then(|found| word(&found).map(str::to_owned))
    }));
    made
}

/// The shipped make's flow (compat_report ASKED): its hands asked of the runtime `session` as the world `p5e_flow`.
pub fn shipped(paths: &car_config::Paths, session: i64) -> Option<Box<dyn Code>> {
    let ask: Ask = Arc::new(move |name: &str, fields: Vec<(&str, Value)>| {
        let mut named = car_machine::json::Map::new();
        for (key, value) in fields {
            named.insert(car_machine::json::Str::new(key), value);
        }
        crate::wire::ask(
            "world",
            vec![
                ("session", Value::from(session)),
                ("capability", Value::from("compat_report")),
                ("seam", Value::from("p5e_flow")),
                (
                    "args",
                    Value::Array(vec![Value::from(name), Value::Object(named)]),
                ),
            ],
        )
        .map_err(|raised| raised.class)
    });
    Some(Box::new(ReportCode {
        flow: Flow::new(paths.clone(), config(paths, &ask, &Value::Null)),
    }))
}

pub fn call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    match method {
        "flow.new" => {
            let paths = crate::paths_of(&crate::object([("home", arg(args, 0))]))?;
            let given = arg(args, 1);
            let side = Side::open(line).ok_or_else(|| Fault::class("OSError"))?;
            let ask: Ask =
                Arc::new(move |name: &str, fields: Vec<(&str, Value)>| side.ask(name, fields));
            let flow = Flow::new(paths.clone(), config(&paths, &ask, &given));
            let id = integer(field(line, "session"));
            FLOWS.with(|flows| flows.borrow_mut().insert(id, flow));
            Ok(Value::Null)
        }
        "flow.job" => {
            let id = integer(field(line, "session"));
            let flow = FLOWS
                .with(|flows| flows.borrow().get(&id).cloned())
                .ok_or_else(|| Fault::new("RuntimeError", "no such flow"))?;
            Ok(flow.job(&arg(args, 0)))
        }
        _ => Err(Fault::class("UnknownOp")),
    }
}
