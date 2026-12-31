//! What a card of `control/` is lent of the advanced runtime (`runtime` in the reference): the runtime itself, seen
//! through this, for one call inside its turn. Nothing here is a copy: each answer is the runtime's own at the ask.

#![allow(clippy::result_unit_err)] // the reference raises; what it raises is not read

use std::sync::{Arc, Weak};

use car_config::Paths;
use car_machine::json::{Map, Value};
use car_policy::plug::Point;

use crate::arming::{Arming, States};
use crate::registry::Registry;
use crate::report::flow::Flow;
use crate::state::faults::Faults;
use crate::state::sql::Row;
use crate::state::{AdvancedState, Error};
use crate::vocabulary::{Measurement, Verdict};

pub trait Context {
    fn state(&self) -> &AdvancedState;
    /// What a test made a state method raise (the advanced proxy's `patch.object`).
    fn faults(&self) -> &Faults;
    fn registry(&self) -> &Registry;
    fn paths(&self) -> &Paths;
    /// `runtime.clock()`.
    fn now(&self) -> f64;
    /// `runtime.states(fresh=, live=)`: what every capability stands at.
    fn states(&self, fresh: bool, live: &[&str]) -> States;
    /// `runtime.arming`, over the same state, faults, views and memo as the runtime's own.
    fn arming(&self) -> Arming<'_>;
    /// `runtime.wants(point)`: whether a capability that stands on answers there.
    fn wants(&self, point: Point) -> bool;
    /// The runtime's owner, for a job that outlives this call. Weak: a job never keeps the runtime, nor its database.
    fn owner(&self) -> Weak<dyn Owner>;
    /// `fleet`'s calls on this PC's files.
    fn fleet(&self) -> &'static dyn super::fleet::Files;
    /// `powertasks.make(paths)` as the card holds it: the capability's own reading of each task.
    fn power_tasks(&self) -> Box<dyn super::powertasks::Stand>;
    /// A state method a test made raise, as the state's own refusal.
    fn faulted(&self, method: &str) -> Result<(), Error>;
}

/// Who holds the runtime while a job runs on a thread of its own.
pub trait Owner: Send + Sync {
    /// `body` with the runtime, inside its turn.
    fn enter(&self, body: &mut dyn FnMut(&dyn Context));
}

/// The seams of one measurement run, which the engine makes and reads: a surface only hands them on.
pub type Made = Box<dyn std::any::Any>;

/// A window of the meter: its bucket and its minutes.
pub type Window = (Value, Value);

/// What a surface asks beyond a card: the capabilities' own code, which the engine makes and holds, each asked by name.
/// None is what the reference's surface leaves out: a code that cannot be made, is busy or raised.
pub trait Live: Context {
    /// The runtime as the courier's and the remote's cards take it.
    fn courier(&self) -> &dyn crate::courier::main::Runtime;
    /// `usage.of_account(rows, paths, state.stamped)`: the windows read since the account in use was changed.
    fn current_windows(&self, rows: &[(Window, Row)]) -> Option<Vec<Window>>;
    /// usage_pause's stop: what it has to say to the icon now.
    fn stop_notices(&self, now: f64) -> Option<Vec<Value>>;
    /// open_codex_button's `available()`.
    fn opens_codex(&self) -> Option<bool>;
    /// The weekly update check's offer: the version, and whether it is a pre-release.
    fn update_offered(&self) -> Option<(String, bool)>;
    /// account_switch's and account_auto_switch's notices.
    fn account_notice(&self) -> Option<Value>;
    fn autoswitch_notice(&self) -> Option<Value>;
    /// Whether a conversation of VS Code's Agent Host still waits for its own engine.
    fn agents_wait(&self, thread: &Value, sdk: Option<&str>, origin: bool) -> bool;
    /// compat_report's flow, and the runtime as the flow asks it; `Err` where either is not there.
    fn report(&self) -> Result<(Arc<Flow>, Arc<dyn crate::report::seam::Runtime>), ()>;
    /// One measurement run, or completed, over what the entry point made for it (`surfaces::World::measuring`).
    fn measure(
        &self,
        made: Made,
        measurement: Measurement,
        thread: Option<&Value>,
        may_spend: bool,
    ) -> Result<Map, ()>;
    fn complete_measure(
        &self,
        made: Made,
        measurement: Measurement,
        verdict: Verdict,
        note: &str,
    ) -> Result<Map, ()>;
}
