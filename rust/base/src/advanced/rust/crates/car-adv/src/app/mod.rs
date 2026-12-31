//! The installed application's advanced parts. The registry, makers, receipts and controls
//! must belong to the same installation. A missing maker must never select the native one.

mod codex;
mod table;
#[cfg(test)]
mod tests;
mod unavailable;
pub(crate) use codex::{codex, native};
use std::sync::Arc;
pub use table::{Capability, Product, for_app, plug_in};

use crate::capabilities::Said;
use crate::runtime::{Py, Runtime};
use car_config::Paths;
use car_machine::json::Value;
use car_policy::plug::{HookFailed, Surface, View};
use std::collections::BTreeSet;

pub(crate) trait Installation: Parts {
    fn options(self: Arc<Self>, paths: &Paths) -> crate::runtime::Options;
}

/// Questions outside normal capability dispatch. They must also be answered for an
/// empty registry, before the runtime exists, and after a switch has been turned off.
pub(crate) trait Parts: Send + Sync {
    fn surface(
        &self,
        runtime: &Runtime,
        name: Surface,
        facts: &Value,
    ) -> Result<Option<Value>, HookFailed>;

    fn tell(&self, _paths: &Paths, _exe: &str, _home: &str) -> Result<(), HookFailed> {
        Ok(())
    }

    fn elsewhere(&self, _paths: &Paths) -> BTreeSet<String> {
        BTreeSet::new()
    }

    fn permits_resubmission(&self) -> bool {
        false
    }

    fn owns_flights(&self) -> bool {
        false
    }

    fn in_flight(&self, _runtime: &Runtime, _view: &dyn View) -> Py<Vec<Value>> {
        Ok(Vec::new())
    }

    fn route_allowed(&self, _runtime: &Runtime, _record: &Value, _answer: &Said) -> bool {
        false
    }

    fn refused_empty(&self) -> bool {
        false
    }

    fn clear_refusal(&self) {}
}
