//! `control/powertasks.py` (seat S7.3a2): the power action after tasks a person picked, on the Dashboard
//! (power_after_tasks, v0.6.20, Discussion #57).
//!
//! `advanced-power-tasks` reads what the card shows: the person's own conversations whose latest turn runs now, with
//! their names, and, while core's power action is armed for tasks, each task and how it stands.
//! `advanced-power-tasks-arm` arms core's own power action (car-control's `Control`) for the conversations a person
//! picked - once - and writes the list the capability answers from ([`list`]).
//! Both the Dashboard's alone;
//! turning it off is core's, from anywhere. [`follow`] is what `Edges::power_tasks_follow` calls.

use std::collections::BTreeSet;
use std::sync::{Arc, Weak};

use car_config::Paths;
use car_control::Control;
use car_control::error::Failure;
use car_machine::domain::ids;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Edition, Guarded, HookFailed, Plug, Point};
use car_policy::settings::poweraction;

use super::context::{Context, Owner};
use super::kit::{field, int, is, is_bool, object, small, text, with};
use super::resets::{Result, class_of, codex_home, core, generation, on, refused_here, stale};
use crate::codex::home::codex_os;
use crate::codex::threads::Threads;
use crate::codex::turns::Turns;
use crate::state::Error;
use crate::vocabulary::Refusal;

pub mod list;

pub const CAPABILITY: &str = "power_after_tasks";

/// Each task's end as the capability itself reads it (`PowerAfterTasks.stand`); `Err` is the class it raised.
pub trait Stand {
    fn stand(&mut self, document: &Value) -> std::result::Result<Vec<&'static str>, String>;
}

pub const LIMIT: i64 = 200;
pub const ACTIONS: [&str; 3] = ["sleep", "hibernate", "shut_down"];
pub const GRACE_MINUTES: [i64; 5] = [2, 5, 10, 15, 30];

/// A raise of the reference's that is no refusal: escapes as its class.
fn raised(class: &str) -> Error {
    Error::python(class_of(class), "")
}

/// `_offered(runtime)`: [(thread id, name)] of the person's own conversations whose latest turn runs now, newest first.
pub fn offered(runtime: &dyn Context) -> Result<Vec<(String, String)>> {
    let store = core(runtime)?;
    let off: BTreeSet<String> = store
        .disabled_threads()
        .map_err(|_| Error::state("cannot read core's state"))?
        .iter()
        .filter_map(|value| match value {
            Value::Str(text) => text.as_str().map(str::to_owned),
            _ => None,
        })
        .collect();
    let booted = match store.watcher_status() {
        Ok(Some(status)) => status.get("booted_at").cloned().unwrap_or(Value::Null),
        Ok(None) => Value::Null,
        Err(_) => return Err(Error::state("cannot read core's state")),
    };
    drop(store);
    let home = codex_home(runtime)?;
    let running: BTreeSet<String> = Turns::new(&home, codex_os())
        .running(&booted)
        .map_err(|_| raised("TurnsUnavailable"))?
        .into_iter()
        .collect();
    let own = Threads {
        home,
        os: codex_os(),
    }
    .own(LIMIT, &off)
    .map_err(|_| raised("TurnsUnavailable"))?;
    Ok(own
        .into_iter()
        .filter(|(thread, _)| running.contains(thread))
        .collect())
}

/// `Control(runtime.paths)` (NULL's plug) or `Control(runtime.paths, plug=...)`.
fn layer(paths: &Paths, plug: Guarded) -> Control {
    Control::new(
        paths.clone(),
        Arc::new(car_control::host::SystemHost::new(&paths.home)),
        Arc::new(plug),
    )
}

/// `_armed(runtime)`: core's arming when it is one for tasks, with its nonce, else None.
pub fn armed_of(paths: &Paths) -> std::result::Result<Value, Failure> {
    let (why, document) = layer(paths, Guarded::null()).read_power_action()?;
    let armed = if why == poweraction::READ_OK {
        field(&document, "armed")
    } else {
        Value::Null
    };
    Ok(if poweraction::for_tasks(&armed) {
        armed
    } else {
        Value::Null
    })
}

fn failure(error: Failure) -> Error {
    match error {
        Failure::Control(_) => raised("ControlError"),
        Failure::Other(class) => raised(&class),
    }
}

/// `view(runtime, code=None)`: advanced-power-tasks.
pub fn view(runtime: &dyn Context, code: Option<&mut dyn Stand>) -> Result<Value> {
    let read = || -> std::result::Result<(Vec<(String, String)>, Value), ()> {
        let offered = offered(runtime).map_err(|_| ())?;
        let armed = armed_of(runtime.paths()).map_err(|_| ())?;
        Ok((offered, armed))
    };
    let Ok((offered, armed)) = read() else {
        return Ok(refused_here(Refusal::StateUnavailable, runtime));
    };
    let mut shown = Value::Null;
    if !matches!(armed, Value::Null)
        && let Some(document) = list::read(runtime.paths())
        && field(&document, "nonce") == field(&armed, "nonce")
    {
        let mut made;
        let code = match code {
            Some(code) => code,
            None => {
                made = runtime.power_tasks();
                made.as_mut()
            }
        };
        let ends = code.stand(&document).map_err(|class| raised(&class))?;
        let tasks = field(&document, "tasks").into_array().unwrap_or_default();
        let tasks: Vec<Value> = tasks
            .iter()
            .zip(ends)
            .map(|(task, end)| {
                object(vec![
                    ("thread_id", field(task, "thread_id")),
                    ("end", text(end)),
                ])
            })
            .collect();
        shown = object(vec![
            ("action", field(&armed, "action")),
            ("grace_seconds", field(&armed, "grace_seconds")),
            ("failed", field(&document, "failed")),
            ("interrupted", field(&document, "interrupted")),
            ("tasks", Value::Array(tasks)),
        ]);
    }
    let Ok(home) = codex_home(runtime) else {
        return Ok(refused_here(Refusal::StateUnavailable, runtime));
    };
    let turns = Turns::new(&home, codex_os());
    let mut running = Vec::new();
    for (thread, name) in offered {
        let id = text(&thread);
        let Ok(Some(turn)) = turns.latest(&id) else {
            continue;
        };
        if turn.status == "inProgress" && ids::is_uuid(&text(&turn.turn_id)) {
            running.push(object(vec![
                ("thread_id", id),
                ("turn_id", text(&turn.turn_id)),
                ("name", text(&name)),
            ]));
        }
    }
    let mut found = object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("running", Value::Array(running)),
        ("armed", shown),
    ]);
    if let (Value::Object(map), Ok(generation)) = (&mut found, generation(runtime)) {
        map.insert(Str::new("generation"), generation);
    }
    Ok(found)
}

/// The arguments' shape, as `arm` checks it first.
fn shape_ok(
    threads: &Value,
    action: &Value,
    grace: &Value,
    failed: &Value,
    interrupted: &Value,
) -> bool {
    let Value::Array(threads) = threads else {
        return false;
    };
    if !(1..=list::MOST).contains(&threads.len()) {
        return false;
    }
    let mut distinct = BTreeSet::new();
    for task in threads {
        let id = field(task, "thread_id");
        if !ids::is_uuid(&id)
            || !ids::is_uuid(&field(task, "turn_id"))
            || !distinct.insert(crate::state::py::py_str(&id))
        {
            return false;
        }
    }
    distinct.len() == threads.len()
        && ACTIONS.iter().any(|word| is(action, word))
        && small(grace).is_some_and(|minutes| GRACE_MINUTES.contains(&minutes))
        && is_bool(failed)
        && is_bool(interrupted)
}

/// `_plug_of(runtime)`: this edition's plug as the arming is asked through - one whose runtime is this one, so core's
/// check that a plug answers for tasks (P21's `wants`) reads the capability's state as this request does.
struct Bound(Weak<dyn Owner>);

impl Plug for Bound {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
    fn badge(&self) -> &'static str {
        "Advanced"
    }
    fn wants(&self, point: Point) -> std::result::Result<bool, HookFailed> {
        let shared = self.0.upgrade().ok_or(HookFailed)?;
        let mut wanted = false;
        shared.enter(&mut |runtime| wanted = runtime.wants(point));
        Ok(wanted)
    }
}

/// `layer.disarm_power_action("dashboard")`, a ControlError passed over.
fn disarm(layer: &Control) -> Result<()> {
    match layer.disarm_power_action("dashboard") {
        Ok(_) | Err(Failure::Control(_)) => Ok(()),
        Err(Failure::Other(class)) => Err(raised(&class)),
    }
}

/// A turn history that could not be read (the reference's raise inside `arm`'s `try`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

/// The history `arm` reads each picked conversation's latest turn from (`turns=`).
pub trait Latest {
    /// `(turn_id, status)` of the newest turn, None for none; an `Err` is the reader's raise.
    fn latest(
        &mut self,
        thread: &Value,
    ) -> std::result::Result<Option<(String, String)>, Unreadable>;
}

impl Latest for Turns {
    fn latest(
        &mut self,
        thread: &Value,
    ) -> std::result::Result<Option<(String, String)>, Unreadable> {
        Turns::latest(self, thread)
            .map(|found| found.map(|turn| (turn.turn_id, turn.status)))
            .map_err(|_| Unreadable)
    }
}

/// What `advanced-power-tasks-arm` hands `arm`.
pub struct ArmRequest<'a> {
    pub threads: &'a Value,
    pub action: &'a Value,
    pub grace_minutes: &'a Value,
    pub failed: &'a Value,
    pub interrupted: &'a Value,
    pub generation: &'a Value,
}

/// `arm(runtime, threads, action, grace_minutes, failed, interrupted, generation, turns=None)`:
/// advanced-power-tasks-arm.
pub fn arm(
    runtime: &dyn Context,
    request: &ArmRequest<'_>,
    turns: Option<&mut dyn Latest>,
) -> Result<Value> {
    let ArmRequest {
        threads,
        action,
        grace_minutes: grace,
        failed,
        interrupted,
        generation: asked,
    } = *request;
    if !shape_ok(threads, action, grace, failed, interrupted) {
        return Ok(refused_here(Refusal::InvalidRequest, runtime));
    }
    if stale(runtime, asked) {
        return Ok(refused_here(Refusal::StaleGeneration, runtime));
    }
    if !on(runtime, CAPABILITY) {
        return Ok(refused_here(Refusal::NotOn, runtime));
    }
    let Value::Array(threads) = threads else {
        return Ok(refused_here(Refusal::InvalidRequest, runtime));
    };
    let picked = (|| -> std::result::Result<Option<Vec<Value>>, ()> {
        let offered: BTreeSet<String> = offered(runtime)
            .map_err(|_| ())?
            .into_iter()
            .map(|(thread, _)| thread)
            .collect();
        let mut made;
        let reader: &mut dyn Latest = match turns {
            Some(reader) => reader,
            None => {
                made = Turns::new(&codex_home(runtime).map_err(|_| ())?, codex_os());
                &mut made
            }
        };
        let mut tasks = Vec::new();
        for task in threads {
            let thread = &field(task, "thread_id");
            let thread_text = match thread {
                Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            };
            let latest = if offered.contains(&thread_text) {
                reader.latest(thread).map_err(|_| ())?
            } else {
                None
            };
            match latest {
                Some((turn, status))
                    if status == "inProgress" && text(&turn) == field(task, "turn_id") =>
                {
                    tasks.push(object(vec![
                        ("thread_id", thread.clone()),
                        ("turn_id", text(&turn)),
                    ]))
                }
                _ => return Ok(None),
            }
        }
        Ok(Some(tasks))
    })();
    let tasks = match picked {
        Ok(Some(tasks)) => tasks,
        Ok(None) => return Ok(refused_here(Refusal::NoTurnRunning, runtime)),
        Err(()) => return Ok(refused_here(Refusal::StateUnavailable, runtime)),
    };
    let me = runtime.owner();
    let layer = layer(runtime.paths(), Guarded::new(Box::new(Bound(me))));
    let choice = object(vec![
        ("action", action.clone()),
        ("after", text("any_end")),
        ("repeat", text("once")),
        ("grace_minutes", grace.clone()),
    ]);
    let written = publish(&runtime.paths().power_action_file, || {
        if stale(runtime, asked) || !on(runtime, CAPABILITY) {
            return Ok(refused_here(Refusal::StaleGeneration, runtime));
        }
        match layer.arm_power_action(&choice, "dashboard", true) {
            Ok(_) => {}
            Err(Failure::Control(error)) => {
                let found = refused_here(Refusal::PowerRefused, runtime);
                return Ok(with(found, vec![("reason", text(&error.code))]));
            }
            Err(Failure::Other(class)) => return Err(raised(&class)),
        }
        let armed = armed_of(runtime.paths()).map_err(failure)?;
        let present = !matches!(armed, Value::Null);
        let mut document = Map::new();
        document.insert(Str::new("format"), text(list::FORMAT));
        document.insert(
            Str::new("nonce"),
            if present {
                field(&armed, "nonce")
            } else {
                text("")
            },
        );
        document.insert(
            Str::new("armed_at"),
            if present {
                field(&armed, "armed_at")
            } else {
                int(0)
            },
        );
        document.insert(Str::new("failed"), failed.clone());
        document.insert(Str::new("interrupted"), interrupted.clone());
        document.insert(Str::new("tasks"), Value::Array(tasks));
        if !present || !list::write(runtime.paths(), &Value::Object(document)) {
            disarm(&layer)?;
            return Ok(refused_here(Refusal::StateUnavailable, runtime));
        }
        // Turned off while this armed (v0.6.23 audit seatA:B-M8): an arming for tasks never outlives its capability.
        if !on(runtime, CAPABILITY) {
            disarm(&layer)?;
            list::remove(runtime.paths());
            return Ok(refused_here(Refusal::NotOn, runtime));
        }
        Ok(Value::Null)
    });
    match written {
        Ok(Value::Null) => view(runtime, None),
        Err(_) => Ok(refused_here(Refusal::StateUnavailable, runtime)),
        other => other,
    }
}

/// `follow(paths, armed)`: the capability's stored state moved (arming): while it is not on, core's power action armed
/// for tasks is turned off and the list goes. Never raises. What an `Edges::power_tasks_follow` calls.
pub fn follow(paths: &Paths, armed: bool) {
    if armed {
        return;
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(_lock) = power_lock(&paths.power_action_file) else {
            return;
        };
        let layer = layer(paths, Guarded::null());
        let Ok((why, document)) = layer.read_power_action() else {
            return;
        };
        if why == poweraction::READ_OK
            && poweraction::for_tasks(&field(&document, "armed"))
            && layer.disarm_power_action("dashboard").is_err()
        {
            return;
        }
        list::remove(paths);
    }));
}

// Core takes this same recursive Windows mutex when changing the action. Keep
// it through the list write and any rollback, so neither can reach a later batch.
fn power_lock(name: &str) -> Result<car_platform::sync::Mutex> {
    let fail = |_| Error::state("cannot lock the power action");
    let mut lock = car_platform::sync::Mutex::new(name, car_control::power::POWER_LOCK_SECONDS)
        .map_err(fail)?;
    lock.enter().map_err(fail)?;
    Ok(lock)
}
fn publish(name: &str, change: impl FnOnce() -> Result<Value>) -> Result<Value> {
    let _lock = power_lock(name)?;
    change()
}

#[test]
fn both_task_writes_exclude_another_window() {
    let name = format!("car-hunt-{}", car_platform::ipc_pipe::uuid4());
    publish(&name, || {
        let mut inner = car_platform::sync::Mutex::new(&name, 0.).unwrap();
        inner.enter().unwrap();
        drop(inner);
        assert_eq!(car_platform::sync::held_elsewhere(&name), Some(true));
        Ok(Value::Null)
    })
    .unwrap();
    assert_eq!(car_platform::sync::held_elsewhere(&name), Some(false));
}
