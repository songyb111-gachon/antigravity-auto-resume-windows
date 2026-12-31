//! advserve's part of seat proxy5f3 (proxy completion part 5): steer_send's code with its world asked of the test
//! (test_advanced_steer_send), and the calls a test makes on that code or on `engine.steer` by name - call `p5f3`.
//!
//! [`steer_code`] - car-adv's `engine::steer::SteerSend` made with an asked `SteerWorld`: each look of the reference's
//! `_refusal` (`latest_status`, `latest_started`, `holders`, `held_by_app`) and its one write (`ipc.steer_turn(thread,
//! words, message=, gate=guard)`) asked as world seam `p5f3_steer` of the test, which answers with the reference's own
//! lookup at the time of the ask - `code._status or latest_status`, as the test patched or set it - and refuses every
//! look it did not patch (advproxy proxy5f3_steer.py): no Codex home, no Restart Manager, no backend and no pipe of
//! this PC is ever reached. The write runs inside core's guard, as usagestop's: the guard's answer is the gate the
//! test's `steer_turn` enters (`with gate() as permitted`), crossed by number (worlds.rs `with_gate`).
//!
//! `code.steer_waiting` - `code.steer_waiting(view, guard)` a test calls on `runtime._code_of(STEER_SEND)` with a view
//! and core's guard of its own: car-adv's code of the runtime asked at P8 (`tick(view)`; with a steer waiting, its
//! errand), and the errand run with that view (advserve's ProxyView of the test's object) and that guard, entered and
//! left over the pipe (world seam `p5f3_guard`) around the body - a guard that raises is the errand's raise.
//!
//! `steer.outcome` - `engine.steer.outcome(word)`: car-adv's (state, reason) for a pipe's word.
//!
//! `arming.sweep` - `runtime.arming.sweep(core_view)` a test calls with a view of its own (a `MagicMock()`): car-adv's
//! `Arming::sweep` over that view, each `core_view.get(key)` asked of the test's object.
//!
//! [`Replaced`] - a state method a test replaced on the class with a function of its own (`patch.object(type(
//! runtime.state), "claim_steer", lambda state, steer_id: False)`): each request names them (`state_replaced`,
//! advproxy proxy5f3_steer.py), and while it runs car-adv's `asked` seam asks the test's function where car-adv calls
//! that method (`state.claim_steer`, engine/steer.rs) - through seat page's world seam `patched`.

use std::sync::Arc;

use car_adv::capabilities::{Code, Raised, Said};
use car_adv::engine::steer::{self, SteerWorld};
use car_adv_codex::codex::ipc::{Gate, GateRaised};
use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::{Guards, HookFailed};

use crate::proxied::{ProxyView, int};
use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// The test's answer to one look of steer_send's world (`{"ask": "world", "seam": "p5f3_steer"}`).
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

    fn look(&self, name: &str, args: Vec<Value>) -> Result<Value, Raised> {
        let mut asked = vec![text(name)];
        asked.extend(args);
        self.ask("p5f3_steer", asked)
    }
}

/// A gate whose answer core's guard already gave: the write runs inside the guard's body (usagestop's `Given`).
struct Given(bool);

impl Gate for Given {
    fn enter(&mut self) -> Result<Value, GateRaised> {
        Ok(Value::Bool(self.0))
    }
    fn exit(&mut self) -> Result<(), GateRaised> {
        Ok(())
    }
}

/// steer_send's world, every seam asked of the test of `session`.
pub fn steer_world(session: i64, capability: &str) -> SteerWorld {
    let asker = Asker {
        session,
        capability: capability.to_owned(),
    };
    let (home, status, started, holders, holds, write) = (
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker.clone(),
        asker,
    );
    SteerWorld {
        // the reference's Codex home look (Integration 15 part 2): the test's `_home` or its `inuse.home(paths)`;
        // where it raises the steer is left for the next tick
        home: Arc::new(move || home.look("home", Vec::new()).map(|_| ()).map_err(|_| ())),
        // `latest_status(home, thread)`: a text, or None (anything else is not RUNNING)
        status: Arc::new(move |thread: &Value| {
            match &status.look("status", vec![thread.clone()]) {
                Ok(Value::Str(found)) => found.as_str().map(str::to_owned),
                _ => None,
            }
        }),
        // `latest_started(home, thread)`: as the history says it - an int is when, anything else unknown
        started: Arc::new(move |thread: &Value| {
            started
                .look("started", vec![thread.clone()])
                .unwrap_or(Value::Null)
        }),
        // `holders(home, thread)`: the test answers `not count` as 0 or 1 (the reference's only use of it)
        holders: Arc::new(move |thread: &Value| {
            match &holders.look("holders", vec![thread.clone()]) {
                Ok(Value::Int(count)) => count.as_i64(),
                _ => None,
            }
        }),
        // `held_by_app(paths, thread) is True`
        app_holds: Arc::new(move |thread: &Value| {
            matches!(
                holds.look("app_holds", vec![thread.clone()]),
                Ok(Value::Bool(true))
            )
        }),
        // `steer(thread, words, message=client_id, gate=guard)` inside core's guard: the pipe's word, or Err where
        // it raised (the reference's `except Exception: UNCONFIRMED`)
        steer: Arc::new(
            move |thread: &Value, words: &Value, client: &Value, guards: &mut Guards<'_>| {
                let mut said: Option<Result<Value, Raised>> = None;
                guards(&mut |permitted| {
                    let mut gate = Given(permitted);
                    said = Some(crate::worlds::with_gate(&mut gate, |number| {
                        write.look(
                            "steer",
                            vec![thread.clone(), words.clone(), client.clone(), int(number)],
                        )
                    }));
                    Value::Null
                })
                .map_err(|HookFailed| ())?;
                match &said {
                    Some(Ok(Value::Str(found))) => {
                        Ok(found.as_str().unwrap_or_default().to_owned())
                    }
                    // not a word of the pipe's: `OUTCOMES.get(word, APP_REFUSED)` refuses it
                    Some(Ok(_)) => Ok(String::new()),
                    _ => Err(()),
                }
            },
        ),
    }
}

/// steer_send's code, its world the test's (worlds.rs `make`, refused.rs ASKED).
pub fn steer_code(paths: &Paths, session: i64, capability: &str) -> Option<Box<dyn Code>> {
    steer::make_with(paths, steer_world(session, capability))
}

/// While a request whose `state_replaced` names methods runs: car-adv's `asked` answers `state.<name>` of those by the
/// test's replacement; any other name is not asked (None, car-adv's own). The asker before it comes back at the end.
pub struct Replaced(Option<Option<car_adv_control::asked::Asker>>);

impl Replaced {
    pub fn enter(line: &Value) -> Replaced {
        let named: Vec<String> = list(field(line, "state_replaced"))
            .iter()
            .filter_map(|name| word(name).map(|name| format!("state.{name}")))
            .collect();
        let session = match field(line, "session") {
            Value::Int(number) => number.as_i64(),
            _ => None,
        };
        let (false, Some(session)) = (named.is_empty(), session) else {
            return Replaced(None);
        };
        let asker: car_adv_control::asked::Asker =
            std::rc::Rc::new(move |name: &str, args: &[Value]| {
                if !named.iter().any(|each| each == name) {
                    return None;
                }
                let found = wire::ask(
                    "world",
                    vec![
                        ("session", int(session)),
                        ("capability", text("p5f3")),
                        ("seam", text("patched")),
                        (
                            "args",
                            Value::Array(vec![text(name), Value::Array(args.to_vec())]),
                        ),
                    ],
                )
                .ok()?;
                if field(&found, "patched") != &Value::Bool(true) {
                    return None;
                }
                Some(match word(field(&found, "raised")) {
                    Some(class) => Err(class.to_owned()),
                    None => Ok(field(&found, "value").clone()),
                })
            });
        Replaced(Some(car_adv_control::asked::install(Some(asker))))
    }
}

impl Drop for Replaced {
    fn drop(&mut self) {
        if let Some(before) = self.0.take() {
            car_adv_control::asked::install(before);
        }
    }
}

/// The test's core view of a sweep, asked by its id (`core_view.get(key)`).
struct AskedCore(ProxyView);

impl car_adv_policy::arming::CoreView for AskedCore {
    fn get(&self, key: &str) -> Result<Value, car_adv_policy::seam::Unavailable> {
        car_policy::plug::View::get(&self.0, key).map_err(|_| car_adv_policy::seam::Unavailable)
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    match method.as_str() {
        // `engine.steer.outcome(word)`: [state, reason or None]
        "steer.outcome" => {
            let (state, reason) = steer::outcome(word(&arg(&args, 0)).unwrap_or_default());
            Ok(Value::Array(vec![
                text(state.as_str()),
                reason.map_or(Value::Null, |reason| text(reason.as_str())),
            ]))
        }
        // `runtime.arming.sweep(core_view)`: [view id]
        "arming.sweep" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let core = AskedCore(ProxyView {
                session: session.id,
                id: arg(&args, 0),
            });
            shared
                .clone()
                .enter(|runtime| runtime.arming().sweep(&core));
            Ok(Value::Null)
        }
        // `code.steer_waiting(view, guard)` of the runtime's steer_send code: [capability, view id, guard id]
        "code.steer_waiting" => {
            let session = session(line)?;
            let Kind::Runtime(shared) = &session.kind else {
                return Err(Fault::class("TypeError"));
            };
            let capability = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let view = ProxyView {
                session: session.id,
                id: arg(&args, 1),
            };
            let guard = arg(&args, 2);
            let id = session.id;
            let guard_ask = |method: &str| {
                wire::ask(
                    "world",
                    vec![
                        ("session", int(id)),
                        ("capability", text(&capability)),
                        ("seam", text("p5f3_guard")),
                        ("args", Value::Array(vec![guard.clone(), text(method)])),
                    ],
                )
            };
            let shared = shared.clone();
            let errand = shared.enter(|runtime| {
                let cell = runtime
                    .code(&capability)
                    .map_err(|raised| Fault::class(&raised.class))?;
                let mut code = cell.try_borrow_mut().expect("already borrowed");
                match code.tick(&view) {
                    Ok(Said::Errand(errand)) => Ok(Some(errand)),
                    Ok(_) => Ok(None),
                    Err(raised) => Err(Fault::class(&raised.class)),
                }
            })?;
            let Some(errand) = errand else {
                return Ok(Value::Null);
            };
            // core's guard, the test's own: `with guard() as permitted` entered and left around the body
            let mut guards = |body: &mut dyn FnMut(bool) -> Value| {
                let permitted = guard_ask("enter").map_err(|_| HookFailed)?;
                let found = body(matches!(permitted, Value::Bool(true)));
                guard_ask("exit").map_err(|_| HookFailed)?;
                Ok(found)
            };
            errand
                .run(&view, &mut guards)
                .map(|_| Value::Null)
                .map_err(|_| Fault::class("Exception"))
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn steer_send_is_asked_and_its_world_reaches_nothing_of_this_pc() {
        assert_eq!(
            crate::refused::made("steer_send"),
            crate::refused::Made::Asked
        );
        // every look and the write go to the test; nothing here opens a pipe, a backend or a Codex home
        let source = include_str!("ops_proxy5f3.rs");
        let body = &source[..source.find("#[cfg(test)]").expect("tests")];
        for reach in [
            "ipc::steer_turn",
            "Channel::open",
            "car_platform",
            "codex_home",
            "resource_users",
            "inuse::",
        ] {
            assert!(!body.contains(reach), "{reach}");
        }
    }
}
