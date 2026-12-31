//! advserve's calls of seat proxy5j2 (proxy completion part 5, the Stop hook's shared claim): call `p5j2`, `session`
//! the forwarder's own (advproxy `proxy5j2_hookclaims`), which answers what car-adv asks back.
//!
//! * `hookclaims.claim` - `hookclaims.claim(paths, failure, turn_key, now, registry=, busy=)`: car-adv's
//!   `engine::hookclaims::claim` over the test's own paths and registry. Its world is asked of the test: the
//!   administrator's policy keys are `control.managed_policy()` as the test has it (a `mock.patch.object(control,
//!   "managed_policy", ...)` included), and where the test replaced `quiet.quiet_until` or the advanced ledger's
//!   `held_by_records` with a function of its own, car-adv's test seam `hookclaims::with_replaced` asks that one in
//!   car-adv's place. A replaced `held_by_records` is handed the claim's own connection as a stand-in of the test's
//!   (`live`): each statement it runs there comes back here (`live.sql`) and runs on car-adv's connection, inside the
//!   claim's `BEGIN IMMEDIATE`. The local clock quiet hours are read by is this PC's (the reference's `time.localtime`).
//! * `hookclaims.blocked_at` - car-adv's, read-only, on the test's paths.
//! * `hookclaims.spent_on` - car-adv's on the connection handed: the test's own (asked statement by statement, seat
//!   proxy5j's route) or the claim's connection a replaced `held_by_records` was handed (`live`).
//! * `live.sql` - one statement of a test's function on the claim's connection it was handed: the rows back, or the
//!   class SQLite raised.
//!
//! * every request (`handle`, main.rs): car-adv's surfaces read the test process's language variables as it says them
//!   now (`l10n_environ`, advproxy proxy5j2_locale.py), through car-adv's test seam `surfaces::with_environ`.
//!
//! Nothing here reaches this PC's Codex, registry or network: the files are the test's scratch folders, and the policy
//! keys are what the test's process answers.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use car_adv::engine::hookclaims::{self, Replaced, World};
use car_adv_store::state::{Error, sql};
use car_machine::json::{Map, Value};
use car_platform::localclock::Crt;
use car_policy::settings::managed::Managed;
use rusqlite::Connection;

use crate::wire::{self, field, text, word};
use crate::{Fault, float, integer, list, object};

thread_local! {
    /// The claim connections a test's function was handed, by number, while it runs (`live`).
    static LIVE: RefCell<HashMap<i64, *const Connection>> = RefCell::new(HashMap::new());
    static NEXT: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

/// `connection` as `live` number N for as long as `body` runs.
fn lent<R>(connection: &Connection, body: impl FnOnce(i64) -> R) -> R {
    struct Gone(i64);
    impl Drop for Gone {
        fn drop(&mut self) {
            LIVE.with(|live| live.borrow_mut().remove(&self.0));
        }
    }
    let number = NEXT.with(|next| {
        next.set(next.get() + 1);
        next.get()
    });
    LIVE.with(|live| {
        live.borrow_mut()
            .insert(number, std::ptr::from_ref(connection))
    });
    let _gone = Gone(number);
    body(number)
}

/// `body` on the claim's connection lent as `number`.
fn on_live<R>(number: i64, body: impl FnOnce(&Connection) -> R) -> Result<R, Fault> {
    let found = LIVE.with(|live| live.borrow().get(&number).copied());
    let Some(pointer) = found else {
        return Err(Fault::new(
            "ProgrammingError",
            "Cannot operate on a closed database.",
        ));
    };
    // SAFETY: a number is in LIVE only while `lent` runs, inside the claim's own borrow of the connection, on this one
    // thread (advserve answers every request on its main thread, a nested one inside the ask that lent it).
    Ok(body(unsafe { &*pointer }))
}

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// The test's `paths`: a `Paths(home)` with every folder and file it says replaced (the hook's own view of the
/// installation sets `state_dir` to where core's file is).
fn paths_of(line: &Value) -> Result<car_config::Paths, Fault> {
    let said = field(line, "paths");
    let mut paths = crate::paths_of(&object([("home", field(said, "home").clone())]))?;
    let put = |name: &str, slot: &mut String| {
        if let Some(found) = word(field(said, name)) {
            found.clone_into(slot);
        }
    };
    put("state_dir", &mut paths.state_dir);
    put("logs_dir", &mut paths.logs_dir);
    put("settings_file", &mut paths.settings_file);
    put("advanced_dir", &mut paths.advanced_dir);
    Ok(paths)
}

/// `control.managed_policy()`'s answer as car-policy's `Managed` (its dataclass's fields by name).
fn managed_of(value: &Value) -> Managed {
    let flag = |name: &str| car_machine::pyval::truthy(field(value, name));
    Managed {
        disable_auto_resume: flag("disable_auto_resume"),
        force_observe_only: flag("force_observe_only"),
        disable_update_check: flag("disable_update_check"),
        disable_status_file: flag("disable_status_file"),
        max_recovery_attempts: match field(value, "max_recovery_attempts") {
            Value::Int(number) => number.as_i64(),
            _ => None,
        },
        quiet_hours: list(field(value, "quiet_hours"))
            .into_iter()
            .filter_map(|each| each.into_object().ok())
            .collect(),
        disable_power_action: flag("disable_power_action"),
    }
}

fn ask(session: &Value, kind: &str, mut fields: Vec<(&str, Value)>) -> Result<Value, Error> {
    fields.insert(0, ("session", session.clone()));
    wire::ask(kind, fields).map_err(|_| Error::python("RuntimeError", kind))
}

fn claim(line: &Value) -> Result<Value, Fault> {
    let session = field(line, "session").clone();
    let paths = paths_of(line)?;
    let (registry, _shipped) = crate::registry_of(line)?;
    let registry = Arc::new(registry);
    let failure = match field(line, "failure") {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    let turn_key = word(field(line, "turn_key")).unwrap_or_default().to_owned();
    let now = float(field(line, "now"));
    // sqlite3's `timeout=` takes a number (a bool is one); any other is the reference's TypeError, caught: None.
    let busy = match field(line, "busy") {
        Value::Bool(flag) => f64::from(u8::from(*flag)),
        number @ (Value::Int(_) | Value::Float(_)) => float(number),
        _ => return Ok(Value::Null),
    };
    let replaced = field(line, "replaced");
    let asked = |name: &str| matches!(field(replaced, name), Value::Bool(true));
    let mut seams = Replaced::default();
    if asked("quiet_until") {
        let session = session.clone();
        seams.quiet_until = Some(Box::new(move |now: &Value, source: &Value| {
            ask(
                &session,
                "p5j2_quiet",
                vec![("now", now.clone()), ("source", source.clone())],
            )
            .map_err(|_| ())
        }));
    }
    if asked("held_by_records") {
        let session = session.clone();
        seams.held_by_records = Some(Box::new(
            move |connection: &Connection, thread: &Value, now: f64, own: &[&str]| {
                lent(connection, |number| {
                    let answer = ask(
                        &session,
                        "p5j2_held",
                        vec![
                            ("live", Value::from(number)),
                            ("thread_id", thread.clone()),
                            ("now", Value::Float(now)),
                            (
                                "own",
                                Value::Array(own.iter().map(|each| text(each)).collect()),
                            ),
                        ],
                    )?;
                    Ok(car_machine::pyval::truthy(&answer))
                })
            },
        ));
    }
    let managed_session = session.clone();
    let managed = move || -> car_adv_store::state::errors::Result<Managed> {
        ask(&managed_session, "p5j2_managed", Vec::new()).map(|found| managed_of(&found))
    };
    let world = World {
        managed: &managed,
        clock: &Crt,
        tokens: Arc::new(car_adv_platform::credentials::SystemTokens),
    };
    let found = hookclaims::with_replaced(seams, || {
        hookclaims::claim(&paths, &failure, &turn_key, now, &registry, busy, &world)
    });
    Ok(found.map_or(Value::Null, |outcome| text(outcome.as_str())))
}

fn spent(found: Result<(i64, Value), Error>) -> Result<Value, Fault> {
    let (count, last) = found?;
    Ok(Value::Array(vec![Value::from(count), last]))
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    match method.as_str() {
        "hookclaims.claim" => claim(line),
        "hookclaims.blocked_at" => {
            let paths = paths_of(line)?;
            Ok(hookclaims::blocked_at(&paths, &arg(&args, 0)).map_or(Value::Null, Value::Float))
        }
        "hookclaims.spent_on" => {
            let schema = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let thread = arg(&args, 1);
            let now = float(&arg(&args, 2));
            match field(line, "live") {
                Value::Null => {
                    let session = field(line, "session").clone();
                    let found = crate::ops_proxy5j::on_asked(&session, |stand_in| {
                        car_adv_store::state::seam::hooks::spent_on(stand_in, &schema, &thread, now)
                    })?;
                    spent(found)
                }
                live => on_live(integer(live), |connection| {
                    spent(car_adv_store::state::seam::hooks::spent_on(
                        connection, &schema, &thread, now,
                    ))
                })?,
            }
        }
        "live.sql" => {
            let statement = word(&arg(&args, 0)).unwrap_or_default().to_owned();
            let parameters = list(&arg(&args, 1));
            on_live(integer(field(line, "live")), |connection| {
                sql::tuples(connection, &statement, &parameters)
                    .map(|rows| Value::Array(rows.into_iter().map(Value::Array).collect()))
                    .map_err(Fault::from)
            })?
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}

/// `body` with car-adv's surfaces reading the language variables the test process has now (`l10n_environ`, said with
/// every request: advproxy pipe.py), not advserve's own - a test that sets `CODEX_AUTO_RESUME_LANG` after advserve
/// started (scripts/build/advanced_shots.py `read_answers`) has its pages answered in that language, as the reference's
/// `_locale` reads it in the test's own process. A request that says none reads advserve's own environment.
pub fn with_environ_of<R>(line: &Value, body: impl FnOnce() -> R) -> R {
    let environ = match field(line, "l10n_environ") {
        Value::Object(map) => Some(
            map.iter()
                .filter_map(|(name, value)| {
                    Some((name.as_str()?.to_owned(), word(value)?.to_owned()))
                })
                .collect::<HashMap<String, String>>(),
        ),
        _ => None,
    };
    car_adv_control::surfaces::with_environ(environ, body)
}
