//! The P12 workers of the scenario proxy's engine (seat proxy5h2): car-engine's pool sends from threads of its own
//! (`engine/launches.py`, car-engine `launches.rs`), and each worker's store and send are the test's Python objects.
//!
//! The reference's workers are Python threads: each opens the engine's `open_store()` and calls
//! `backend.send(thread, words, launch_guard=store.submission_guard(key))` beside the tick thread, which goes on
//! claiming. Here the tick thread is car-harness's, waiting inside car-engine (its pool's sleep and join), so a worker
//! cannot ask through it: each worker asks the Python side on its own -
//!
//! * a line `{"worker": n, "session": s, "ask": name, "args": [...]}` written beside the tick thread's (one line under
//!   stdout's lock), answered by the line `{"worker_answer": n, "value": v}` / `{"raise": class}`, which ONE reader
//!   thread of stdin hands to that worker; every other line goes to the tick thread ([`next_line`]), as before.
//! * engineproxy.py answers every ask of worker `n` on a Python thread of its own, in order: `worker.open_store` (the
//!   engine's `open_store()` as the test set it), `worker.send` (the test's backend's send with that store's launch
//!   guard), `worker.guard_enter`/`worker.guard_exit` (a channel's send: the guard entered here) and `worker.close` -
//!   the reference's `_work` on a thread of the test's process, as its workers are.
//!
//! What the worker decides stays car-engine's (`launches.rs work`: a store that cannot be opened launched nothing, a
//! send that raised may have gone). Nothing here calls car-harness from inside an ask: a worker's asks never wait on the
//! tick thread, and the tick thread's never on a worker.

use std::cell::Cell;
use std::collections::HashMap;
use std::io::BufRead;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use car_engine::launches::{Opener, WorkerStore};
use car_engine::seam::WorkerSend;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;

/// Every line of stdin, read by one thread: a worker's answer to that worker, everything else to the tick thread.
struct Router {
    main: Mutex<Receiver<Option<String>>>,
    workers: Arc<Mutex<HashMap<i64, Sender<Map>>>>,
}

static ROUTER: OnceLock<Router> = OnceLock::new();
static NEXT_WORKER: AtomicI64 = AtomicI64::new(0);

fn router() -> &'static Router {
    ROUTER.get_or_init(|| {
        let (main, lines) = channel();
        let workers: Arc<Mutex<HashMap<i64, Sender<Map>>>> = Arc::default();
        let routed = Arc::clone(&workers);
        let _ = std::thread::Builder::new()
            .name("stdin".into())
            .spawn(move || {
                loop {
                    let mut line = String::new();
                    match std::io::stdin().lock().read_line(&mut line) {
                        Ok(0) | Err(_) => {
                            let _ = main.send(None);
                            routed
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .clear();
                            return;
                        }
                        Ok(_) => {}
                    }
                    if let Some((worker, answer)) = worker_answer(&line) {
                        let found = routed
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .get(&worker)
                            .cloned();
                        if let Some(found) = found {
                            let _ = found.send(answer);
                        }
                        continue;
                    }
                    if main.send(Some(line)).is_err() {
                        return;
                    }
                }
            });
        Router {
            main: Mutex::new(lines),
            workers,
        }
    })
}

/// `{"worker_answer": n, ...}`: worker n's answer.
fn worker_answer(line: &str) -> Option<(i64, Map)> {
    if !line.contains("\"worker_answer\"") {
        return None;
    }
    let answer = car_machine::compat::loads(line.trim_start_matches('\u{feff}').trim())
        .ok()?
        .into_object()
        .ok()?;
    let worker = match answer.get("worker_answer") {
        Some(Value::Int(worker)) => worker.as_i64()?,
        _ => return None,
    };
    Some((worker, answer))
}

/// The next line of stdin that is not a worker's answer (the serve loop's request, an ask's answer); None at its end.
pub fn next_line() -> Option<String> {
    router()
        .main
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .recv()
        .ok()
        .flatten()
}

thread_local! {
    /// This thread's worker and its engine's session, from its store's opening to its close.
    static WORKER: Cell<Option<(i64, i64)>> = const { Cell::new(None) };
}

/// One question of this thread's worker to the Python side, answered there on the worker's own thread.
fn ask(name: &str, args: Vec<Value>) -> Py<Value> {
    let Some((worker, session)) = WORKER.with(Cell::get) else {
        return Err("RuntimeError");
    };
    let (answers, answer) = channel();
    router()
        .workers
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(worker, answers);
    crate::proxy::write_worker_line(&crate::object([
        ("worker", Value::from(worker)),
        ("session", Value::from(session)),
        ("ask", Value::from(name)),
        ("args", Value::Array(args)),
    ]))?;
    let answer = answer.recv().map_err(|_| "OSError")?;
    if let Some(Value::Str(raised)) = answer.get("raise") {
        return Err(crate::proxy::class_word(
            raised.as_str().unwrap_or("Exception"),
        ));
    }
    if answer.contains_key("panic") {
        panic!("the Python side asked this worker's call to panic: {name}");
    }
    Ok(answer.get("value").cloned().unwrap_or(Value::Null))
}

fn ended() {
    if let Some((worker, _)) = WORKER.with(|held| held.replace(None)) {
        router()
            .workers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&worker);
    }
}

/// `open_store` of the engine of `session` (P12): on the worker's thread, the test's `engine.open_store()` opened on a
/// Python thread of that worker's own.
pub fn opener(session: i64) -> Opener {
    Arc::new(move || -> Py<Box<dyn WorkerStore>> {
        let worker = NEXT_WORKER.fetch_add(1, Ordering::SeqCst) + 1;
        WORKER.with(|held| held.set(Some((worker, session))));
        match ask("worker.open_store", Vec::new()) {
            Ok(_) => Ok(Box::new(AskWorkerStore) as Box<dyn WorkerStore>),
            Err(raised) => {
                ended();
                Err(raised)
            }
        }
    })
}

/// The worker's store, the Python side's: its launch guard entered there for a channel's send, and `close`.
struct AskWorkerStore;

impl WorkerStore for AskWorkerStore {
    fn submission_guard(&self, key: &str, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        let permitted = match ask("worker.guard_enter", vec![Value::from(key)])? {
            Value::Bool(permitted) => permitted,
            _ => return Err("TypeError"),
        };
        let found = body(permitted);
        ask("worker.guard_exit", Vec::new())?;
        Ok(found)
    }

    fn close(&self) -> Py<()> {
        let closed = ask("worker.close", Vec::new()).map(|_| ());
        ended();
        closed
    }
}

/// The test backend's send as a worker calls it (`Backend::worker_send`): the worker's own store's launch guard, by
/// its key, entered by the test's backend on the Python side (as AskBackend's inline send hands the key).
pub fn send() -> WorkerSend {
    Arc::new(
        |thread_id: &str, prompt: &Str, guard: &dyn car_engine::LaunchGuard| {
            ask(
                "worker.send",
                vec![
                    Value::from(thread_id),
                    Value::Str(prompt.clone()),
                    guard.key().map_or(Value::Null, Value::from),
                ],
            )
        },
    )
}
