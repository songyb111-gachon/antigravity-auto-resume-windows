//! The core proxy's store (seat coreproxy-store, TESTS-RUST-DESIGN 8 row 3a): the Python `Store` a test builds under
//! CODEX_AR_CORE=rust is a session of car-store's own `Store`, held here across requests, every forwarded method
//! answered by car-store (tests/rustdiff/coreproxy/store.py is the Python side).
//!
//! * `coreproxy.store.open` {session, home, migrate, check, clock}: `Store(home, migrate=..., check=..., clock=...)`.
//!   `clock` true: the store's clock is the test's own, asked back at each read as `{"ask": "coreproxy.clock", "args":
//!   [session]}`; false: the wall clock (the reference's default `time.time`). The reply is `{"migrated_from": n}` or
//!   `{"raised": class, "message": text}`.
//! * `coreproxy.store.call` {session, method, args, kwargs}: one method, named as the Python's, answered as
//!   `store::call` answers it (the value, or `{"raised", "message"}`).
//! * `coreproxy.store.close` {session}: `close()`; the session stays, closed, so a later call meets "Store is closed".
//! * `coreproxy.store.drop` {sessions}: the Python objects let go.
//! * `coreproxy.store.guard_enter` {session, kind, guard, ...} and `coreproxy.store.guard_exit` {guard, raised} (seat
//!   3a2): `submission_guard`, `errand_guard` and `record_guard`, car-store's own, held across requests as the
//!   reference's SQLite transaction is held across its `with` body. The enter's reply (`permitted`) is written from
//!   inside car-store's guard; the requests the body makes are served there ([`serve_until`]) until its exit arrives;
//!   a body that raised is rolled back (car-store's own unwind guard, `session.rs begin`), any other commits.
//! * `coreproxy.store.legacy_open` {session, home}, `legacy_call` {session, method, args, kwargs}, `legacy_close`
//!   {session} (seat 3a2): `LegacyStore`, an older watcher's state, as car-store's `LegacyStore` answers it (store.rs
//!   `operate_legacy`); `coreproxy.store.downgrade` {home, target, now}: `downgrade_state` (car-store `downgrade.rs`).
//! * A plug's own claim ledger (P11: `reserve`, `reserve_detailed`, `reserve_record`, `record_guard`) is asked back:
//!   `{"ask": "coreproxy.claim_ledger", "args": [ledger, record, now, carried]}`, and the statements it runs on the
//!   connection it is handed come back as `coreproxy.store.ledger_execute` {statement, parameters}, run on car-store's
//!   connection under car-store's authorizer while the ask waits.
//!
//! The mutation switch (TESTS-RUST-DESIGN 6, "a forward no test kills is not counted"): `CAR_COREPROXY_FAULT` names a
//! forwarded method (or `open`); that method's answer is changed (`fault`) before it is written, and a method the
//! reference answers None for (WRITES_ONLY) is not run at all. Read here only: this
//! crate is the dev-only harness, never shipped.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::rc::Rc;

use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, HookFailed, Ledger, Plug, Point};
use car_store::{LegacyStore, Options, Store};

use crate::store::raised;

/// The mutation switch's variable.
pub const FAULT: &str = "CAR_COREPROXY_FAULT";

/// A session's store, shared: a guard holds it while the requests of its body are served, which may open, close and
/// drop other sessions.
type Shared = Rc<RefCell<Store>>;

thread_local! {
    static SESSIONS: RefCell<HashMap<i64, Shared>> = RefCell::new(HashMap::new());
    static LEGACY: RefCell<HashMap<i64, LegacyStore>> = RefCell::new(HashMap::new());
}

fn store_of(session: i64) -> Option<Shared> {
    SESSIONS.with(|sessions| sessions.borrow().get(&session).cloned())
}

fn closed() -> Value {
    raised(&car_store::Error::store("Store is closed"))
}

fn session_of(request: &Map) -> i64 {
    match request.get("session") {
        Some(Value::Int(found)) => found.as_i64().unwrap_or(0),
        _ => 0,
    }
}

fn flag(request: &Map, name: &str, default: bool) -> bool {
    match request.get(name) {
        Some(Value::Bool(on)) => *on,
        _ => default,
    }
}

/// The test's clock, asked back; what cannot be read is NaN, which the store's own check refuses as Python's would.
fn asked_clock(session: i64) -> f64 {
    match &crate::engine::ask("coreproxy.clock", vec![Value::from(session)]) {
        Ok(Value::Float(found)) => *found,
        Ok(Value::Int(found)) => found.as_i64().map_or(f64::NAN, |whole| whole as f64),
        _ => f64::NAN,
    }
}

fn open(request: &Map) -> Value {
    let session = session_of(request);
    let Some(home) = request.get("home").and_then(car_store::value::text) else {
        return raised(&car_store::Error::Python(
            "TypeError",
            "home is required".into(),
        ));
    };
    let options = Options {
        migrate: flag(request, "migrate", false),
        check: flag(request, "check", true),
        clock: if flag(request, "clock", false) {
            Box::new(move || asked_clock(session))
        } else {
            Box::new(car_store::session::wall_clock)
        },
        links: crate::links::for_store(),
    };
    match Store::open_with(Path::new(home), options) {
        Ok(store) => {
            let mut map = Map::new();
            map.insert(
                Str::new("migrated_from"),
                store.migrated_from.map_or(Value::Null, Value::from),
            );
            SESSIONS.with(|sessions| {
                sessions
                    .borrow_mut()
                    .insert(session, Rc::new(RefCell::new(store)))
            });
            Value::Object(map)
        }
        Err(error) => raised(&error),
    }
}

/// `reserve` and `reserve_detailed` with what `store::call` leaves at its default: `plugged` (`not guard(ledger).null`)
/// and `carried` (the points the send carries), sent beside the arguments, and `ledger`, the number of a plug whose own
/// `claim_ledger` is asked back ([`LedgerAsk`]); a plug with the base hook's (DEFER) sends none, and its claim's ledger
/// defers as car-store's does with no ledger.
fn claim(store: &Store, method: &str, request: &Map) -> Value {
    let call = crate::store::Call::of(request);
    let found = (|| -> Result<Value, car_store::Error> {
        let key = call.text(0, "interruption_id")?;
        let now = call.number(1, "now")?;
        let mut options = call.claim()?;
        options.plugged = flag(request, "plugged", false);
        if let Some(Value::Array(points)) = request.get("carried") {
            options.carried = points
                .iter()
                .filter_map(|point| car_store::value::text(point).and_then(Point::parse))
                .collect();
        }
        let ledger = asked_ledger(request);
        let claimed = store.reserve_ledgered(&key, now, &options, ledger.as_ref())?;
        Ok(if method == "reserve" {
            Value::Bool(claimed.0)
        } else {
            crate::store::claimed(claimed)
        })
    })();
    found.unwrap_or_else(|error| raised(&error))
}

fn call(request: &Map) -> Value {
    let session = session_of(request);
    let method = request
        .get("method")
        .and_then(car_store::value::text)
        .unwrap_or_default();
    let Some(shared) = store_of(session) else {
        return closed();
    };
    let store = shared.borrow();
    match method {
        "reserve" | "reserve_detailed" => claim(&store, method, request),
        "reserve_record" => reserve_record(&store, request),
        _ => crate::store::call(&store, request),
    }
}

/// An argument by position, else by keyword.
fn argument(request: &Map, index: usize, name: &str) -> Value {
    let positional = match request.get("args") {
        Some(Value::Array(args)) => args.get(index).cloned(),
        _ => None,
    };
    positional
        .or_else(|| match request.get("kwargs") {
            Some(Value::Object(kwargs)) => kwargs.get(name).cloned(),
            _ => None,
        })
        .unwrap_or(Value::Null)
}

fn number(value: &Value, name: &str) -> Result<f64, car_store::Error> {
    match value {
        Value::Int(_) | Value::Float(_) => {
            car_store::value::number(value).ok_or_else(|| type_error(name))
        }
        _ => Err(type_error(name)),
    }
}

fn type_error(name: &str) -> car_store::Error {
    car_store::Error::Python("TypeError", format!("{name} must be a number"))
}

fn record_of(value: Value) -> Result<Map, car_store::Error> {
    match value.into_object() {
        Ok(record) => Ok(record),
        _ => Err(car_store::Error::Python(
            "TypeError",
            "record must be a dict".into(),
        )),
    }
}

/// `reserve_record(record, now, *, ledger=None, quiet_until=None)` (P2's own records, plugclaims.rs).
fn reserve_record(store: &Store, request: &Map) -> Value {
    let found = (|| -> Result<Value, car_store::Error> {
        let record = record_of(argument(request, 0, "record"))?;
        let now = number(&argument(request, 1, "now"), "now")?;
        let quiet_until = match argument(request, usize::MAX, "quiet_until") {
            Value::Null => None,
            other => Some(number(&other, "quiet_until")?),
        };
        let ledger = ledger_of(request);
        Ok(crate::store::claimed(store.reserve_record(
            &record,
            now,
            &ledger,
            quiet_until,
        )?))
    })();
    found.unwrap_or_else(|error| raised(&error))
}

fn close(request: &Map) -> Value {
    let session = session_of(request);
    if let Some(shared) = store_of(session) {
        // a store closed inside its own guard: the reference's transaction then fails as it ends
        let Ok(mut store) = shared.try_borrow_mut() else {
            return raised(&car_store::Error::store("State transaction failed"));
        };
        store.close();
    }
    Value::Null
}

fn drop_sessions(request: &Map) -> Value {
    if let Some(Value::Array(gone)) = request.get("sessions") {
        SESSIONS.with(|sessions| {
            let mut sessions = sessions.borrow_mut();
            for each in gone {
                if let Value::Int(found) = each
                    && let Some(key) = found.as_i64()
                {
                    sessions.remove(&key);
                    LEGACY.with(|legacy| legacy.borrow_mut().remove(&key));
                }
            }
        });
    }
    Value::Null
}

// ------------------------------------------------------------------ an older watcher's state, and going back to it

fn home_of(request: &Map) -> Option<&str> {
    request.get("home").and_then(car_store::value::text)
}

fn legacy_open(request: &Map) -> Value {
    let Some(home) = home_of(request) else {
        return raised(&car_store::Error::Python(
            "TypeError",
            "home is required".into(),
        ));
    };
    match LegacyStore::open(Path::new(home), &crate::links::Probe) {
        Ok(store) => {
            let version = Value::from(store.version);
            LEGACY.with(|legacy| legacy.borrow_mut().insert(session_of(request), store));
            crate::object([("version", version)])
        }
        Err(error) => raised(&error),
    }
}

fn legacy_call(request: &Map) -> Value {
    let method = request
        .get("method")
        .and_then(car_store::value::text)
        .unwrap_or_default();
    let found = LEGACY.with(|legacy| {
        legacy.borrow().get(&session_of(request)).map(|store| {
            crate::store::operate_legacy(store, method, &crate::store::Call::of(request))
                .unwrap_or_else(|error| raised(&error))
        })
    });
    // the reference's closed LegacyStore meets None as its connection: AttributeError
    let found = found.unwrap_or_else(|| {
        raised(&car_store::Error::Python(
            "AttributeError",
            "'NoneType' object has no attribute 'execute'".into(),
        ))
    });
    if faulted(&format!("LegacyStore.{method}")) {
        fault(found)
    } else {
        found
    }
}

fn legacy_close(request: &Map) -> Value {
    LEGACY.with(|legacy| {
        if let Some(store) = legacy.borrow_mut().get_mut(&session_of(request)) {
            store.close();
        }
    });
    Value::Null
}

/// `downgrade_state(state_dir, target)`, `now` the reference's `time.time()` as the test's process reads it.
fn downgrade(request: &Map) -> Value {
    let Some(home) = home_of(request) else {
        return raised(&car_store::Error::Python(
            "TypeError",
            "home is required".into(),
        ));
    };
    let found = crate::store::downgrade(Path::new(home), request);
    if faulted("downgrade_state") {
        fault(found)
    } else {
        found
    }
}

// ------------------------------------------------------------------ requests served while car-store waits

fn ok(value: Value) -> Value {
    crate::object([("ok", Value::Bool(true)), ("value", value)])
}

fn id_of(request: &Map) -> Value {
    match request.get("id") {
        Some(Value::Int(int)) => int.as_i64().map_or(Value::Null, Value::from),
        _ => Value::Null,
    }
}

fn call_of(request: &Map) -> Option<&str> {
    request.get("call").and_then(car_store::value::text)
}

/// One line on stdout, written as the serve loop writes its replies (main.rs `serve`).
fn write_line(message: &Value) {
    use car_machine::json::{Options as Json, to_string};
    let text = to_string(message, &Json::wire())
        .or_else(|_| to_string(message, &Json::new()))
        .unwrap_or_else(|_| "{\"id\": null, \"reply\": {\"ok\": false}}".into());
    let mut stdout = std::io::stdout().lock();
    let _ = writeln!(stdout, "{text}").and_then(|()| stdout.flush());
}

fn reply(id: Value, reply: Value) {
    write_line(&crate::object([("id", id), ("reply", reply)]));
}

/// What a line read while car-store waits is to the one waiting.
enum Seen<R> {
    /// What it waited for.
    Done(R),
    /// A request it answered itself.
    Answered,
    /// Anything else: a request is served as the serve loop serves it.
    Pass,
}

/// Lines read and requests served while car-store waits inside a guard or a ledger's ask, as the serve loop would serve
/// them, until `seen` finds what it waits for; None where stdin ended.
fn serve_until<R>(mut seen: impl FnMut(&Map) -> Seen<R>) -> Option<R> {
    loop {
        let line = crate::engine::read_line()?;
        let line = line.trim_start_matches('\u{feff}').trim();
        let Some(message) = car_machine::compat::loads(line)
            .ok()
            .and_then(|v| v.into_object().ok())
        else {
            continue;
        };
        match seen(&message) {
            Seen::Done(found) => return Some(found),
            Seen::Answered => {}
            Seen::Pass if message.contains_key("call") => {
                let (id, answer) = crate::coreproxy_line(line).unwrap_or_else(|| {
                    (
                        id_of(&message),
                        crate::rejected("this call is not ported", crate::NOT_PORTED),
                    )
                });
                reply(id, answer);
            }
            Seen::Pass => {}
        }
    }
}

/// A question to the Python side whose answer may make requests first (a plug's ledger running statements, an
/// errand's `held` reading the store): those are served, `answered` taking the ones it knows, until the answer comes.
fn ask_serving(
    name: &str,
    args: Vec<Value>,
    mut answered: impl FnMut(&Map) -> Option<Value>,
) -> Result<Value, HookFailed> {
    write_line(&crate::object([
        ("ask", Value::from(name)),
        ("args", Value::Array(args)),
    ]));
    let answer = serve_until(|message| {
        if !message.contains_key("call") {
            return Seen::Done(message.clone());
        }
        match answered(message) {
            Some(value) => {
                reply(id_of(message), ok(value));
                Seen::Answered
            }
            None => Seen::Pass,
        }
    })
    .ok_or(HookFailed)?;
    if answer.contains_key("raise") {
        return Err(HookFailed);
    }
    Ok(answer.get("value").cloned().unwrap_or(Value::Null))
}

// ------------------------------------------------------------------ P11: a plug's own claim ledger, asked back

/// A plug of the test's whose own `claim_ledger` is asked back by its number (store.py `_LEDGERS`); every other hook
/// is the base plug's DEFER, as the claims ask none of them.
struct LedgerAsk(i64);

impl Plug for LedgerAsk {
    fn claim_ledger(
        &self,
        connection: &mut dyn Ledger,
        record: &Value,
        now: f64,
        carried: &[Point],
    ) -> Hook<Alternative> {
        let carried = carried
            .iter()
            .map(|point| Value::from(point.as_str()))
            .collect();
        let args = vec![
            Value::from(self.0),
            record.clone(),
            Value::Float(now),
            Value::Array(carried),
        ];
        let found = ask_serving("coreproxy.claim_ledger", args, |message| {
            (call_of(message) == Some("coreproxy.store.ledger_execute"))
                .then(|| ledger_execute(connection, message))
        })?;
        Ok(
            match car_store::value::text(&found).and_then(Alternative::parse) {
                Some(word) => Answer::Is(word),
                None => Answer::Defer,
            },
        )
    }
}

/// A plug of the test's whose `claim_ledger` is the base hook's: not NULL, and its ledger defers.
struct Deferring;

impl Plug for Deferring {}

/// One statement of a plug's ledger on the claim's connection: its rows, or `{"raised": class, "message": ""}`.
fn ledger_execute(connection: &mut dyn Ledger, request: &Map) -> Value {
    let statement = request
        .get("statement")
        .and_then(car_store::value::text)
        .unwrap_or_default();
    let parameters = match request.get("parameters") {
        Some(Value::Array(parameters)) => parameters.clone(),
        _ => Vec::new(),
    };
    match connection.execute(statement, &parameters) {
        Ok(rows) => Value::Array(rows.into_iter().map(Value::Array).collect()),
        Err(failed) => crate::object([
            ("raised", Value::from(failed.0)),
            ("message", Value::from("")),
        ]),
    }
}

/// The plug a request names: `ledger` (asked back) or `plugged` (the base hook's), else NULL's.
fn ledger_of(request: &Map) -> Guarded {
    match request.get("ledger") {
        Some(Value::Int(found)) => Guarded::new(Box::new(LedgerAsk(found.as_i64().unwrap_or(0)))),
        _ if flag(request, "plugged", false) => Guarded::new(Box::new(Deferring)),
        _ => Guarded::null(),
    }
}

/// A claim's ledger, where one is asked back; None where it defers (car-store's claim with no ledger).
fn asked_ledger(request: &Map) -> Option<Guarded> {
    matches!(request.get("ledger"), Some(Value::Int(_))).then(|| ledger_of(request))
}

// ------------------------------------------------------------------ the guards, held across requests

/// The unwind that rolls back a guard whose body raised (car-store `session.rs begin`'s `RollbackOnUnwind`).
struct Rollback;

/// `coreproxy.store.guard_enter`: `(id, reply)` of the request that ends it - the exit's, or the enter's where the guard
/// raised before its body. None for every other call.
pub fn guarded(call: &str, request: &Map) -> Option<(Value, Value)> {
    if call != "coreproxy.store.guard_enter" {
        return None;
    }
    let enter = id_of(request);
    let Some(shared) = store_of(session_of(request)) else {
        return Some((enter, ok(closed())));
    };
    let store = shared.borrow();
    let kind = request
        .get("kind")
        .and_then(car_store::value::text)
        .unwrap_or_default();
    let token = request.get("guard").cloned().unwrap_or(Value::Null);
    let turned = faulted(&format!("{kind}_guard"));
    let entered = Cell::new(false);
    let exit = RefCell::new(None::<Value>);
    let body = |permitted: bool| {
        entered.set(true);
        reply(enter.clone(), ok(Value::Bool(permitted != turned)));
        let ended = serve_until(|message| {
            if call_of(message) == Some("coreproxy.store.guard_exit")
                && message.get("guard") == Some(&token)
            {
                Seen::Done((id_of(message), flag(message, "raised", false)))
            } else {
                Seen::Pass
            }
        });
        let Some((id, raised)) = ended else {
            resume_unwind(Box::new(Rollback));
        };
        *exit.borrow_mut() = Some(id);
        if raised {
            resume_unwind(Box::new(Rollback));
        }
    };
    let outcome = catch_unwind(AssertUnwindSafe(|| match kind {
        "submission" => {
            let key = car_store::value::text(&argument(request, 0, "interruption_id"))
                .unwrap_or_default()
                .to_owned();
            store.submission_guard(&key, body)
        }
        "errand" => {
            if flag(request, "held", false) {
                let mut held = || -> Result<bool, &'static str> {
                    ask_serving("coreproxy.errand_held", vec![token.clone()], |_| None)
                        .map(|found| car_store::value::truthy(&found))
                        .map_err(|_| "RuntimeError")
                };
                store.errand_guard(Some(&mut held), body)
            } else {
                store.errand_guard(None, body)
            }
        }
        "record" => {
            let record = record_of(argument(request, 0, "record"));
            let now = number(&argument(request, 2, "now"), "now");
            match (record, now) {
                (Ok(record), Ok(now)) => {
                    store.record_guard(&record, &ledger_of(request), now, body)
                }
                (Err(error), _) | (_, Err(error)) => Err(error),
            }
        }
        _ => Err(car_store::Error::Python(
            "ValueError",
            format!("no guard {kind}"),
        )),
    }));
    let exit = exit.into_inner().unwrap_or(Value::Null);
    Some(match outcome {
        Ok(Ok(())) => (exit, ok(Value::Null)),
        Ok(Err(error)) if entered.get() => (exit, ok(raised(&error))),
        Ok(Err(error)) => (enter, ok(raised(&error))),
        Err(unwound) if unwound.is::<Rollback>() => (exit, ok(Value::Null)),
        Err(unwound) => resume_unwind(unwound),
    })
}

/// Whether an answer is a raise (`{"raised", "message"}`, `store::raised`'s shape).
fn is_raise(value: &Value) -> bool {
    matches!(value, Value::Object(map) if map.len() == 2 && map.contains_key("raised") && map.contains_key("message"))
}

/// The methods the reference's Store answers None (`-> None`): under the mutation switch they are not run at all (their
/// answer is no evidence; what they write is).
const WRITES_ONLY: &[&str] = &[
    "set_enabled",
    "set_thread_enabled",
    "update",
    "record_gates",
    "cancel_thread",
    "usage_not_checked",
    "early_check_taken",
    "heartbeat",
];

/// The answer changed, as the mutation switch asks: a raise becomes no raise, and any value another of its kind (a row
/// or a mapping emptied).
pub fn fault(mut value: Value) -> Value {
    if is_raise(&value) {
        return Value::Null;
    }
    match &mut value {
        Value::Bool(on) => Value::Bool(!*on),
        Value::Int(found) => Value::from(found.as_i64().map_or(1, |whole| whole.wrapping_add(1))),
        Value::Float(found) => Value::Float(*found + 1.0),
        Value::Str(found) => {
            Value::from(format!("{}!", found.as_str().unwrap_or_default()).as_str())
        }
        Value::Null => Value::from("fault"),
        Value::Array(items) => {
            if items.pop().is_none() {
                items.push(Value::Null);
            }
            value
        }
        Value::Object(map) if map.is_empty() => {
            map.insert(Str::new("coreproxy_fault"), Value::Bool(true));
            value
        }
        Value::Object(_) => Value::Object(Map::new()),
    }
}

fn faulted(name: &str) -> bool {
    std::env::var(FAULT).is_ok_and(|named| named == name)
}

/// `coreproxy.store.<op>`.
pub fn answer(op: &str, request: &Map) -> Value {
    match op {
        "open" => {
            let found = open(request);
            if faulted("open") { fault(found) } else { found }
        }
        "call" => {
            let method = request
                .get("method")
                .and_then(car_store::value::text)
                .unwrap_or_default();
            if !faulted(method) {
                return call(request);
            }
            if WRITES_ONLY.contains(&method) {
                return Value::Null;
            }
            fault(call(request))
        }
        "close" => close(request),
        "drop" => drop_sessions(request),
        "legacy_open" => legacy_open(request),
        "legacy_call" => legacy_call(request),
        "legacy_close" => legacy_close(request),
        "downgrade" => downgrade(request),
        _ => crate::rejected("this call is not ported", crate::NOT_PORTED),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_changes_every_kind_of_answer() {
        assert_eq!(fault(Value::Bool(true)), Value::Bool(false));
        assert_eq!(fault(Value::from(2_i64)), Value::from(3_i64));
        assert_eq!(fault(Value::Null), Value::from("fault"));
        assert_eq!(
            fault(Value::Array(Vec::new())),
            Value::Array(vec![Value::Null])
        );
        let raise = raised(&car_store::Error::store("no"));
        assert_eq!(fault(raise), Value::Null);
    }
}
