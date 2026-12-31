//! A measurement's one send, handed on as every send is (STANDARDS A1, seat a1b17): the advanced edition's m2b-try asks the
//! plug for its sender and hands the words to the channel it names here, beside `dispatch` (dispatch.rs) and
//! `dispatch_record` (plugrecords.rs), the engine's other dispatch entries.

use car_machine::json::{Str, Value};
use car_machine::pyval::Py;
use car_policy::plug::{Guarded, Sender};

use crate::Engine;
use crate::seam::LaunchGuard;

/// A measurement's launch guard: no record of the watcher's is claimed for a measurement's throwaway conversation, so
/// nothing can refuse its launch (the measurement asked the person for that conversation, and runs once).
struct MeasurementGuard;

impl LaunchGuard for MeasurementGuard {
    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        Ok(body(true))
    }
}

impl Engine {
    /// A measurement's one send (A1, seat a1b17): the advanced edition's m2b-try tries the Goal channel on a throwaway
    /// conversation the person named, outside the watcher's records (v0.6.27 beta, GOAL-FALLBACK). It is handed on here
    /// as every send is: `plug` is asked once for its sender (P5) for `record`, and the words go to the channel it names
    /// through the same hand-over as a record's ([`guarded_send`](crate::plugrecords)), under a guard that refuses
    /// nothing. No claim, no store, no gate: a measurement is no record of the watcher's. `starting` runs once the
    /// channel is named, before the send (the measurement takes the moment it sent at there). None where the plug names
    /// core's own backend: a measurement is never sent through core's `codex queue`.
    pub fn dispatch_measurement(
        plug: &Guarded,
        record: &Value,
        thread_id: &str,
        words: &Str,
        client_id: Option<&str>,
        starting: &mut dyn FnMut(),
    ) -> Option<Value> {
        let Sender::Channel { channel, .. } = plug.sender(record) else {
            return None;
        };
        starting();
        Some(
            crate::plugrecords::guarded_send(
                channel.as_ref(),
                thread_id,
                words,
                client_id,
                &MeasurementGuard,
            )
            .unwrap_or_else(|_| crate::plugrecords::refused_launch()),
        )
    }
}
