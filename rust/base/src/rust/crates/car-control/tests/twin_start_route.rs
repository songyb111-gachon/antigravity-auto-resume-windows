//! Rust twin of tests/test_plug_points.py StartRouteTests (docs/rust/LEDGER-DIFFS-REVIEW.md E1-E6), which the core proxy
//! cannot carry: their Control holds a plug that answers in Python, and car-control asks only a Rust plug. Here
//! car-control's own `start_for_codex` runs over a scratch installation (twin_common) with a plug of this file's that
//! writes down every hook it is asked and names the route each case scripts; the host answers Windows' job, the install
//! lock and the runtime as each case needs, and records every start instead of making it.
//!
//! - `test_the_refusal_stands_when_the_plug_names_no_route`: in a job that ends what it starts, a plug that names no
//!   route keeps core's refusal and nothing is launched (Rust's `start_route` answer is a route or DEFER by type: the
//!   reference's word, number and object answers cannot be written, and a hook that fails is DEFER);
//! - `test_a_named_route_is_carried_out_outside_the_job`: the route is handed the command line core built, ending in
//!   `run` (in this Rust installation the host's, the sign-in value's line), and its pid is the line;
//! - `test_a_route_that_refuses_records_the_code_and_starts_nothing`;
//! - `test_a_route_is_not_taken_while_an_installation_is_in_progress`: the lock looked at once more just before the
//!   route starts;
//! - `test_a_start_core_makes_itself_with_the_setting_on_asks_nothing`;
//! - `test_a_decline_with_the_setting_off_asks_only_for_a_route`, and NULL declines alike.

mod twin_common;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Answer, Guarded, Hook, HookFailed, Plug, StartRoute};

#[derive(Clone)]
enum Names {
    Nothing,
    Failure,
    Route(Value),
}

/// A route whose `start` writes down the command it was handed and answers as scripted.
struct Route {
    answer: Value,
    started: Arc<Mutex<Vec<Vec<String>>>>,
}

impl StartRoute for Route {
    fn start(&self, command: &[String]) -> Value {
        self.started.lock().unwrap().push(command.to_vec());
        self.answer.clone()
    }
}

struct Asked {
    names: Names,
    pause: Arc<Mutex<Option<car_control::Control>>>,
    asked: Arc<Mutex<Vec<String>>>,
    started: Arc<Mutex<Vec<Vec<String>>>>,
}

impl Plug for Asked {
    fn start_route(&self, request: &Value) -> Hook<Box<dyn StartRoute>> {
        self.asked
            .lock()
            .unwrap()
            .push(format!("start_route {}", words(request)));
        if let Some(control) = self.pause.lock().unwrap().take() {
            control.set_enabled(false).unwrap();
        }
        match &self.names {
            Names::Nothing => Ok(Answer::Defer),
            Names::Failure => Err(HookFailed),
            Names::Route(answer) => Ok(Answer::Is(Box::new(Route {
                answer: answer.clone(),
                started: Arc::clone(&self.started),
            }))),
        }
    }
    fn start_held(&self) -> Result<Value, HookFailed> {
        self.asked.lock().unwrap().push("start_held".into());
        Ok(Value::Null)
    }
}

fn words(value: &Value) -> String {
    car_machine::json::to_string(value, &car_machine::json::Options::wire()).unwrap_or_default()
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

/// The job of a Codex that ends what its plugins start.
fn job() -> Value {
    object(&[
        ("in_job", Value::Bool(true)),
        ("kill_on_close", Value::Bool(true)),
        ("breakaway_ok", Value::Bool(false)),
    ])
}

struct Case {
    pause: Arc<Mutex<Option<car_control::Control>>>,
    made: twin_common::Made,
    asked: Arc<Mutex<Vec<String>>>,
    started: Arc<Mutex<Vec<Vec<String>>>>,
}

fn case(name: &str, names: Option<Names>, setting_on: bool, context: Value) -> Case {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let started = Arc::new(Mutex::new(Vec::new()));
    let pause = Arc::new(Mutex::new(None));
    let plug = match names {
        None => Guarded::null(),
        Some(names) => Guarded::new(Box::new(Asked {
            names,
            pause: Arc::clone(&pause),
            asked: Arc::clone(&asked),
            started: Arc::clone(&started),
        })),
    };
    let made = twin_common::made_with(name, plug);
    let home = PathBuf::from(&made.control.paths.home);
    std::fs::write(home.join("watcher-launcher.py"), b"# launcher\n").unwrap();
    std::fs::create_dir_all(home.join("app").join("bin")).unwrap();
    std::fs::write(
        home.join("app").join("bin").join(car_config::names::HOST),
        b"host",
    )
    .unwrap();
    *made.host.launcher.lock().unwrap() = Some(PathBuf::from("pythonw.exe"));
    *made.host.context.lock().unwrap() = context;
    if setting_on {
        made.control
            .update_settings(&object(&[("start_with_codex", Value::Bool(true))]))
            .expect("the setting on");
    }
    Case {
        made,
        pause,
        asked,
        started,
    }
}

impl Case {
    /// `_start_for_codex(context)`: the decision, the last part of the line `start_for_codex` writes.
    fn decision(&self) -> String {
        let line = self.made.control.start_for_codex(0.0);
        line.rsplit("; ").next().unwrap_or_default().to_owned()
    }
    fn launched(&self) -> usize {
        self.made.host.launched.lock().unwrap().len()
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

#[test]
fn the_refusal_stands_when_the_plug_names_no_route() {
    for (name, names) in [("defer", Names::Nothing), ("fails", Names::Failure)] {
        let case = case(&format!("route-none-{name}"), Some(names), true, job());
        assert_eq!(
            case.decision(),
            "not started: this Codex ends what its plugins start",
            "{name}"
        );
        assert_eq!(case.launched(), 0, "{name}: nothing launched");
        assert_eq!(
            case.asked(),
            vec![format!("start_route {}", words(&job()))],
            "{name}"
        );
    }
}

#[test]
fn a_named_route_is_carried_out_outside_the_job() {
    let case = case(
        "route-named",
        Some(Names::Route(object(&[("pid", Value::from(4242i64))]))),
        true,
        job(),
    );
    assert_eq!(case.decision(), "started through WMI pid 4242");
    assert_eq!(
        case.launched(),
        0,
        "core never launches inside the job itself"
    );
    let started = case.started.lock().unwrap().clone();
    assert_eq!(started.len(), 1);
    let command = started[0].join(" ");
    // The scratch installation is a Rust one (its host is there), so the route is handed the host's line, the sign-in
    // value's (seat cxstart, 5adfe604a: no pythonw.exe beside a Rust core); rust_watcher.rs holds a Python one's line.
    assert_eq!(
        command,
        car_platform::startup::host_command(&case.made.control.paths.home)
    );
    assert!(command.contains(car_config::names::HOST), "{command}");
    assert!(
        command.ends_with(" \"run\"") || command.ends_with(" run"),
        "{command}"
    );
}

#[test]
fn a_route_that_refuses_records_the_code_and_starts_nothing() {
    let case = case(
        "route-refuses",
        Some(Names::Route(object(&[("code", Value::from(21i64))]))),
        true,
        job(),
    );
    assert_eq!(case.decision(), "not started: WMI refused (21)");
    assert_eq!(case.launched(), 0);
}

#[test]
fn a_route_is_not_taken_while_an_installation_is_in_progress() {
    let case = case(
        "route-installing",
        Some(Names::Route(object(&[("pid", Value::from(1i64))]))),
        true,
        job(),
    );
    // The first look finds no install; the look just before the route finds one.
    *case.made.host.installing.lock().unwrap() = vec![false, true];
    assert_eq!(
        case.decision(),
        "not started: an installation is in progress"
    );
    assert!(
        case.started.lock().unwrap().is_empty(),
        "the route not started"
    );
    assert_eq!(case.launched(), 0);
}

#[test]
fn a_start_core_makes_itself_with_the_setting_on_asks_nothing() {
    let case = case(
        "route-core",
        Some(Names::Nothing),
        true,
        object(&[("in_job", Value::Bool(false))]),
    );
    assert_eq!(case.decision(), "started pid 4242");
    assert_eq!(case.launched(), 1, "core launched itself");
    assert_eq!(
        case.asked(),
        Vec::<String>::new(),
        "and asked the plug nothing"
    );
}

#[test]
fn a_decline_with_the_setting_off_asks_only_for_a_route() {
    let context = object(&[("in_job", Value::Bool(false))]);
    let plugged = case("route-off", Some(Names::Nothing), false, context.clone());
    assert_eq!(plugged.decision(), "off");
    assert_eq!(
        plugged.asked(),
        vec![
            format!("start_route {}", words(&context)),
            "start_held".into()
        ]
    );
    assert_eq!(plugged.launched(), 0);
    let standard = case("route-off-null", None, false, context);
    assert_eq!(standard.decision(), "off");
    assert_eq!(standard.launched(), 0);
}

#[test]
fn an_unreadable_setting_never_selects_the_plugins_route() {
    let test = case(
        "unreadable",
        Some(Names::Route(Value::from(456))),
        true,
        job(),
    );
    std::fs::write(test.made.control.settings_path(), "{").unwrap();
    let decision = test.decision();
    assert!(test.asked().is_empty(), "{decision}");
    assert_eq!(test.launched(), 0);
}

#[test]
fn a_pause_while_choosing_the_route_stops_the_create() {
    let case = case("route-pause", Some(Names::Route(job())), true, job());
    case.made.control.set_enabled(true).unwrap();
    *case.pause.lock().unwrap() = Some(car_control::Control::new(
        case.made.control.paths.clone(),
        case.made.host.clone(),
        Arc::new(Guarded::null()),
    ));
    assert_eq!(case.decision(), "not started: recovery is paused");
    assert!(case.started.lock().unwrap().is_empty());
    assert_eq!(case.launched(), 0);
}

#[test]
fn an_unreadable_switch_does_not_allow_a_create() {
    let case = case("route-unreadable", Some(Names::Route(job())), true, job());
    std::fs::write(
        case.made.control.state_dir().join("state.sqlite"),
        b"broken",
    )
    .unwrap();
    let _ = case.decision();
    assert!(case.started.lock().unwrap().is_empty());
    assert_eq!(case.launched(), 0);
}

#[test]
fn a_pause_during_the_install_check_stops_a_direct_start() {
    let case = case(
        "direct-pause",
        None,
        true,
        object(&[("in_job", Value::Bool(false))]),
    );
    case.made.control.set_enabled(true).unwrap();
    let control = car_control::Control::new(
        case.made.control.paths.clone(),
        case.made.host.clone(),
        Arc::new(Guarded::null()),
    );
    *case.made.host.on_install_check.lock().unwrap() = Some(Box::new(move || {
        control.set_enabled(false).map(|_| ()).unwrap()
    }));
    assert_eq!(case.decision(), "not started: recovery is paused");
    assert_eq!(case.launched(), 0);
}
