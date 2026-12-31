//! MQR's add (seat mqrdisp, 2026-12-10): handed on by car-engine's `Engine::dispatch_measurement` as every send is (A1),
//! as m2b-try's is - through a one-channel plug whose channel is core's Backend on the second route the probe measures.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use car_codex::transport::{Backend, Raised as GuardRaised};
use car_machine::json::{Str, Value};

use super::super::{get, is_str_eq, object};

/// The step's backend, shared by the step's own reads and deletes and the channel MQR's plug names for the add.
pub(super) type Shared = Arc<Mutex<Backend>>;

pub(super) fn lock(backend: &Shared) -> MutexGuard<'_, Backend> {
    backend.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Core's Backend on the second route as a channel: `send_within` with a stub launch guard that permits (the engine's
/// measurement guard, which refuses nothing, is entered around it first). Named only by [`RoutePlug`].
struct RouteChannel(Shared);

impl car_policy::plug::Channel for RouteChannel {
    fn send(
        &self,
        thread_id: &str,
        prompt: &Str,
        _client_id: Option<&str>,
        _still: car_policy::plug::Still,
    ) -> Value {
        let mut scope = |body: &mut dyn FnMut(bool)| -> Result<(), GuardRaised> {
            body(true);
            Ok(())
        };
        Value::Object(lock(&self.0).send_within(thread_id, &Value::Str(prompt.clone()), &mut scope))
    }
}

/// The plug MQR hands car-engine's dispatch (A1, seat mqrdisp: the add is handed on by `Engine::dispatch_measurement`,
/// as m2b-try's is): it names the one channel, core's Backend on the route the probe measures, for any record.
struct RoutePlug(Shared);

impl car_policy::plug::Plug for RoutePlug {
    fn sender(
        &self,
        _record: &Value,
    ) -> car_policy::plug::Hook<Box<dyn car_policy::plug::Channel>> {
        Ok(car_policy::plug::Answer::Is(Box::new(RouteChannel(
            Arc::clone(&self.0),
        ))))
    }
}

/// The add, handed on by `Engine::dispatch_measurement` to [`RoutePlug`]'s channel: the answer's outcome and the queued
/// id. The throwaway conversation is the measurement's own, no record of the watcher's.
pub(super) fn add(backend: &Shared, thread: &str, words: &str) -> (bool, Option<String>) {
    let plug = car_policy::plug::Guarded::new(Box::new(RoutePlug(Arc::clone(backend))));
    let record = object(vec![("thread_id", Value::from(thread))]);
    let Some(answer) = car_engine::Engine::dispatch_measurement(
        &plug,
        &record,
        thread,
        &Str::from(words),
        None,
        &mut || {},
    ) else {
        return (false, None);
    };
    let accepted = is_str_eq(get(&answer, "outcome"), "accepted");
    let id = match get(&answer, "queue_id") {
        Some(Value::Str(id)) if accepted => id.as_str().map(str::to_owned),
        _ => None,
    };
    (accepted, id)
}

/// [`withdraw_ours`](super::withdraw_ours) on the step's shared backend, held for the deletes and reads alone.
pub(super) fn withdrawn(
    backend: &Shared,
    reads: &super::Reads<'_>,
    answered: &[String],
) -> Option<bool> {
    super::withdraw_ours(&mut lock(backend), reads, answered)
}
