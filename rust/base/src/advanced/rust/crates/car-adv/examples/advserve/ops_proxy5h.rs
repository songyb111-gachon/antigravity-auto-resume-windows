//! advserve's calls of seat proxy5h (the files that ran and differed, completion part 5), forwarded by advproxy's
//! `proxy5h_*.py`.
//!
//! * [`code_call`] - a hook a test calls by name on the runtime's code (worlds.py RustCode `SAID`): goal_continuation's
//!   P3 `gate(name, record, facts)`, its answer said as the reference's (DEFER or the word); and (seat proxy5h2)
//!   window_anchor's `_scoped` the test set to None (`WindowAnchor::unbind`).
//! * [`power_code`] - power_after_tasks' code with its world asked of the test (refused.rs ASKED): core's records are the
//!   code's `_records()` the test set, else the module's `core_records(paths)` as the test patched it (the reference
//!   resolves the name at each call); the turn history is the code's `_turns`, else `PowerAfterTasks.turns(code)` as the
//!   test patched it, else `Turns(inuse.home(paths))` of the run's own Codex home (advproxy `proxy5h_power.py`, the lane
//!   guard's `_inside_run`: this PC's Codex home is never read). Each `status` and `latest` of the history asked of the
//!   object the test handed back, by number.
//! * [`told`] / [`install`] - a state method a test replaced on the runtime's state (`patch.object(runtime.state,
//!   "stamped", failing)`, advproxy `proxy5h_state.py`): car-adv's `Scoped` of that state asks the test's replacement
//!   (`{"ask": "p5h_state", "method", "args"}`) while it stands (car-adv test seam `state::asked`).
//! * [`methods`] - a code's own method a test replaced on the reference's class (`patch.object(WindowAnchor, "_stamp",
//!   noted)`): each request names them (`"p5h_methods": [[capability, method], ...]`, advproxy `proxy5h_state.py`),
//!   and car-adv's code asks the replacement (`{"ask": "p5h_method", ...}`) of the request's session while it stands
//!   (car-adv test seam `capabilities::replaced`).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use car_adv::capabilities::{Code, Raised};
use car_adv::engine::powertasks::{PowerAfterTasks, TurnHistory};
use car_adv_store::state::session::AdvancedState;
use car_config::Paths;
use car_machine::json::Value;

use crate::Fault;
use crate::proxied::int;
use crate::wire::{self, field, text, word};

fn arg(args: &Value, at: usize) -> Value {
    match args {
        Value::Array(items) => items.get(at).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// `code.<method>(*arguments)` on a code of the runtime's, for the hooks this seat forwards; None for any other method
/// (main.rs `code_call` goes on with its own).
pub fn code_call(
    code: &mut dyn Code,
    method: &Value,
    arguments: &Value,
) -> Option<Result<Value, Fault>> {
    match word(method)? {
        "gate" => Some(
            code.gate(&arg(arguments, 0), &arg(arguments, 1), &arg(arguments, 2))
                .map(crate::ops_proxy4a::said)
                .map_err(|raised| Fault::class(&raised.class)),
        ),
        // seat proxy5h2: the test's `code._scoped = None` (worlds.py RustCode `UNBINDS`) - window_anchor's state gone,
        // its next read raises AttributeError (car-adv test seam `WindowAnchor::unbind`)
        "_scoped" => Some(
            code.as_any()
                .and_then(|any| any.downcast_mut::<car_adv::engine::anchor::WindowAnchor>())
                .map(|anchor| {
                    anchor.unbind();
                    Value::Null
                })
                .ok_or_else(|| Fault::new("AttributeError", "no such method of this code")),
        ),
        _ => None,
    }
}

// ------------------------------------------------------------------ power_after_tasks' asked world

fn ask(session: i64, capability: &str, seam: &str, args: Vec<Value>) -> Result<Value, Raised> {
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

/// The turn history the test handed back (`{"object": n, "latest": bool}`): its `status` and `latest` asked by number.
struct AskedTurns {
    session: i64,
    capability: String,
    object: Value,
    latest: bool,
}

impl TurnHistory for AskedTurns {
    fn status(&mut self, thread: &Value, turn: &Value) -> Result<Value, Raised> {
        ask(
            self.session,
            &self.capability,
            "p5h_power_turn",
            vec![
                self.object.clone(),
                text("status"),
                thread.clone(),
                turn.clone(),
            ],
        )
    }
    fn has_latest(&self) -> bool {
        self.latest
    }
    fn latest(&mut self, thread: &Value) -> Result<Value, Raised> {
        ask(
            self.session,
            &self.capability,
            "p5h_power_turn",
            vec![
                self.object.clone(),
                text("latest"),
                thread.clone(),
                Value::Null,
            ],
        )
    }
}

/// power_after_tasks' code over the asked world (worlds.rs `make`).
pub fn power_code(paths: &Paths, session: i64, capability: &str) -> Box<dyn Code> {
    let (records_of, turns_of) = (capability.to_owned(), capability.to_owned());
    Box::new(PowerAfterTasks::new(
        paths.clone(),
        Box::new(move || {
            ask(session, &records_of, "p5h_power_records", Vec::new())?
                .into_array()
                .map_err(|_| Raised::new("TypeError"))
        }),
        Box::new(move || {
            let found = ask(session, &turns_of, "p5h_power_turns", Vec::new())?;
            Ok(Box::new(AskedTurns {
                session,
                capability: turns_of.clone(),
                object: field(&found, "object").clone(),
                latest: matches!(field(&found, "latest"), Value::Bool(true)),
            }) as Box<dyn TurnHistory>)
        }),
    ))
}

// ------------------------------------------------------------------ the state methods a test replaced

/// By the address of a runtime's state: its session, its file (a state at the same address later is another's) and
/// the methods replaced now.
type Replaced = HashMap<usize, (i64, PathBuf, BTreeSet<String>)>;

static REPLACED: Mutex<Option<Replaced>> = Mutex::new(None);

fn address(state: &AdvancedState) -> usize {
    state as *const AdvancedState as usize
}

/// The runtime call `p5h_replaced(method, on)`: `method` of `state` (the runtime's, of `session`) replaced by the test
/// from now on, or no more.
pub fn told(session: i64, state: &AdvancedState, args: &[Value]) -> Result<Value, Fault> {
    let method = word(&args.first().cloned().unwrap_or(Value::Null))
        .ok_or_else(|| Fault::class("TypeError"))?
        .to_owned();
    let on = matches!(args.get(1), Some(Value::Bool(true)));
    let mut held = REPLACED.lock().unwrap_or_else(PoisonError::into_inner);
    let table = held.get_or_insert_with(HashMap::new);
    let entry = table
        .entry(address(state))
        .or_insert_with(|| (session, state.path.clone(), BTreeSet::new()));
    if entry.0 != session || entry.1 != state.path {
        *entry = (session, state.path.clone(), BTreeSet::new());
    }
    if on {
        entry.2.insert(method);
    } else {
        entry.2.remove(&method);
    }
    Ok(Value::Null)
}

fn replaced(
    state: &AdvancedState,
    method: &str,
    args: Vec<Value>,
) -> Option<car_adv_store::state::errors::Result<Value>> {
    let session = {
        let held = REPLACED.lock().unwrap_or_else(PoisonError::into_inner);
        let (session, path, methods) = held.as_ref()?.get(&address(state))?;
        if *path != state.path || !methods.contains(method) {
            return None;
        }
        *session
    };
    Some(
        wire::ask(
            "p5h_state",
            vec![
                ("session", int(session)),
                ("method", text(method)),
                ("args", Value::Array(args)),
            ],
        )
        .map_err(|raised| car_adv_store::state::standin::raised(&raised.class)),
    )
}

// ------------------------------------------------------------------ a code's own methods a test replaced

thread_local! {
    /// (capability, method) of each code method the request being answered names as replaced.
    static METHODS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// The code methods a request names as replaced (none where it names none): advserve `handle`.
pub fn methods(line: &Value) {
    let found = match field(line, "p5h_methods") {
        Value::Array(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Array(parts) if parts.len() == 2 => {
                    Some((word(&parts[0])?.to_owned(), word(&parts[1])?.to_owned()))
                }
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    METHODS.with(|methods| *methods.borrow_mut() = found);
}

fn method_replaced(
    capability: &str,
    method: &str,
    args: Vec<Value>,
    on: Option<bool>,
) -> Option<Result<Value, Raised>> {
    let named = METHODS.with(|methods| {
        methods
            .borrow()
            .iter()
            .any(|(each, name)| each == capability && name == method)
    });
    if !named {
        return None;
    }
    let session = crate::ops_proxy4b::current()?;
    Some(wire::ask(
        "p5h_method",
        vec![
            ("session", session),
            ("capability", text(capability)),
            ("method", text(method)),
            ("args", Value::Array(args)),
            ("on", on.map_or(Value::Null, Value::Bool)),
        ],
    ))
}

/// What advserve installs at its start (main).
pub fn install() {
    car_adv_store::state::asked::install(Box::new(replaced));
    car_adv::capabilities::replaced::install(Box::new(method_replaced));
}
