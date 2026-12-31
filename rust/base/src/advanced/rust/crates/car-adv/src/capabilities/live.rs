//! The runtime as the control layer's cards are lent it (`control::context`): borrowed, inside its turn, never copied.

use std::sync::{Arc, Weak};

use car_config::Paths;
use car_machine::json::{Map, Value};
use car_policy::plug::Point;

use crate::arming::{Arming, States};
use crate::control::context::{Context, Live, Made, Owner, Window};
use crate::control::meter;
use crate::control::opencodex::OpenCodexButton;
use crate::control::{fleet as fleet_card, powertasks as power_card};
use crate::engine::{fleet, powertasks, usage};
use crate::registry::Registry;
use crate::report::flow::Flow;
use crate::runtime::measurement::Measuring;
use crate::runtime::{Runtime, Shared};
use crate::state::faults::Faults;
use crate::state::sql::Row;
use crate::state::{AdvancedState, Error};
use crate::vocabulary::{Measurement, Verdict};

impl Context for Runtime {
    fn state(&self) -> &AdvancedState {
        &self.state
    }

    fn faults(&self) -> &Faults {
        &self.faults
    }

    fn registry(&self) -> &Registry {
        &self.registry
    }

    fn paths(&self) -> &Paths {
        &self.paths
    }

    fn now(&self) -> f64 {
        Runtime::now(self)
    }

    fn states(&self, fresh: bool, live: &[&str]) -> States {
        Runtime::states(self, fresh, live)
    }

    fn arming(&self) -> Arming<'_> {
        Runtime::arming(self)
    }

    fn wants(&self, point: Point) -> bool {
        Runtime::wants(self, point)
    }

    fn owner(&self) -> Weak<dyn Owner> {
        self.me.borrow().clone()
    }

    fn fleet(&self) -> &'static dyn fleet_card::Files {
        &FleetFiles
    }

    fn power_tasks(&self) -> Box<dyn power_card::Stand> {
        Box::new(powertasks::of(&self.paths))
    }

    fn faulted(&self, method: &str) -> Result<(), Error> {
        Runtime::faulted(self, method)
    }
}

/// A capability's code, downcast to its own type, and `act` on it; None where it cannot be made or is not that type.
fn code_of<T: 'static, R>(
    runtime: &Runtime,
    capability: &str,
    act: impl FnOnce(&mut T) -> R,
) -> Option<R> {
    let definition = runtime.registry.get(capability)?;
    runtime
        .call(definition, |code| {
            Ok(code
                .as_any()
                .and_then(|any| any.downcast_mut::<T>())
                .map(act))
        })
        .ok()
        .flatten()
}

impl Live for Runtime {
    fn courier(&self) -> &dyn crate::courier::main::Runtime {
        self
    }

    fn current_windows(&self, rows: &[(Window, Row)]) -> Option<Vec<Window>> {
        let bound = usage::Bound::of(super::Binding {
            runtime: self.me.borrow().clone(),
            capability: meter::METER.to_owned(),
            scope: None,
        });
        let kept =
            usage::of_account(&usage::World::installed(), rows, &self.paths, Some(&bound)).ok()?;
        let get = |row: &Row, name: &str| row.get(name).cloned().unwrap_or(Value::Null);
        Some(
            kept.iter()
                .map(|row| (get(row, "bucket"), get(row, "minutes")))
                .collect(),
        )
    }

    fn stop_notices(&self, now: f64) -> Option<Vec<Value>> {
        code_of(
            self,
            meter::PAUSE,
            |stop: &mut crate::engine::usagestop::UsageStop| stop.with(|inner| inner.notices(now)),
        )
    }

    fn opens_codex(&self) -> Option<bool> {
        let cell = self.action(crate::control::opencodex::CAPABILITY).ok()?;
        let mut code = cell.try_borrow_mut()?;
        let button = code.as_any()?.downcast_mut::<OpenCodexButton>()?;
        Some(button.available())
    }

    fn update_offered(&self) -> Option<(String, bool)> {
        use crate::engine::updatecheck::{CAPABILITY, IdleUpdateCheck};
        code_of(self, CAPABILITY, |code: &mut IdleUpdateCheck| {
            code.offered()
        })
        .flatten()
    }

    fn account_notice(&self) -> Option<Value> {
        use crate::engine::account::{AccountWatch, CAPABILITY};
        code_of(self, CAPABILITY, |code: &mut AccountWatch| {
            code.notice_view()
        })
    }

    fn autoswitch_notice(&self) -> Option<Value> {
        use crate::engine::autoswitch::{AutoSwitch, CAPABILITY};
        code_of(self, CAPABILITY, |code: &mut AutoSwitch| code.notice_view())
    }

    fn agents_wait(&self, thread: &Value, sdk: Option<&str>, origin: bool) -> bool {
        Runtime::agents_wait(self, thread, sdk, origin)
    }

    fn report(&self) -> Result<(Arc<Flow>, Arc<dyn crate::report::seam::Runtime>), ()> {
        let cell = self.action(crate::surfaces::REPORT).map_err(|_| ())?;
        let flow = {
            let mut code = cell.try_borrow_mut().ok_or(())?;
            let any = code.as_any().ok_or(())?;
            any.downcast_mut::<super::report::ReportCode>()
                .ok_or(())?
                .flow()
                .clone()
        };
        let shared = self.me.borrow().upgrade().ok_or(())?;
        Ok((flow, shared))
    }

    fn measure(
        &self,
        made: Made,
        measurement: Measurement,
        thread: Option<&Value>,
        may_spend: bool,
    ) -> Result<Map, ()> {
        let mut measuring = made.downcast::<Measuring>().map_err(|_| ())?;
        self.run_measurement(&mut measuring, measurement, thread, may_spend)
            .map_err(|_| ())
    }

    fn complete_measure(
        &self,
        made: Made,
        measurement: Measurement,
        verdict: Verdict,
        note: &str,
    ) -> Result<Map, ()> {
        let mut measuring = made.downcast::<Measuring>().map_err(|_| ())?;
        self.complete_measurement(&mut measuring, measurement, verdict, note)
            .map_err(|_| ())
    }
}

impl Owner for Shared {
    fn enter(&self, body: &mut dyn FnMut(&dyn Context)) {
        Shared::enter(self, |runtime| body(runtime));
    }
}

/// The fleet's own file calls (`engine::fleet`), which a test may stand in for on the calling thread.
struct FleetFiles;

impl fleet_card::Files for FleetFiles {
    fn guarded(&self, paths: &Paths) -> Vec<String> {
        fleet::installed().guarded(paths)
    }

    fn folder_problem(&self, folder: &Value, guarded: &[String]) -> Option<&'static str> {
        fleet::folder_problem(folder, guarded)
    }

    fn read_seen(&self, paths: &Paths) -> Option<Value> {
        fleet::read_seen(paths)
    }

    fn forget_seen(&self, paths: &Paths) {
        fleet::forget_seen(paths);
    }

    fn remove_old_name(&self, folder: &str, alias: &str, proof: &Value) -> bool {
        fleet::remove_if_owned(folder, alias, proof)
    }
}

impl power_card::Stand for powertasks::PowerAfterTasks {
    fn stand(&mut self, document: &Value) -> Result<Vec<&'static str>, String> {
        powertasks::PowerAfterTasks::stand(self, document).map_err(|error| error.class.to_string())
    }
}
