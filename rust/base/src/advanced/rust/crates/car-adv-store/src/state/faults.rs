//! State patch data shared by the store and the runtime adapter.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};

use crate::seam::StateResult;
use car_machine::json::Value;

/// What a test replaced a state read with on the runtime's state itself (`runtime.state.continuations_in_flight =
/// lambda: [...]`, seat proxy5a3): the rows it gives, asked of the test at each read. A test seam: the product replaces
/// none, and [`Faults::replaced`] is then always None.
pub type Replaced = dyn Fn() -> crate::state::Result<Vec<crate::state::sql::Row>> + Send + Sync;

/// The state methods that raise, by name; the reads a test replaced (seat proxy5a3); and the methods a test replaced
/// with a function of its own (seat proxy5j: [`ReplacedCall`]).
#[derive(Default)]
pub struct Faults(
    Mutex<BTreeSet<String>>,
    Mutex<BTreeMap<String, Arc<Replaced>>>,
    Mutex<BTreeSet<String>>,
);

impl Faults {
    /// `method`'s rows are `read`'s from now on (Some), or the state's own again (None). A test seam (seat proxy5a3).
    pub fn replace(&self, method: &str, read: Option<Arc<Replaced>>) {
        let mut held = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        match read {
            Some(read) => {
                held.insert(method.to_owned(), read);
            }
            None => {
                held.remove(method);
            }
        }
    }

    /// The read a test replaced `method` with, if any.
    pub fn replaced(&self, method: &str) -> Option<Arc<Replaced>> {
        let held = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        held.get(method).cloned()
    }

    /// `method` raises from now on (`true`) or no more (`false`).
    pub fn set(&self, method: &str, raises: bool) {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if raises {
            held.insert(method.to_owned());
        } else {
            held.remove(method);
        }
    }

    /// `method` is answered by the test's own function from now on (`true`) or no more (`false`): see
    /// [`install_replaced`].
    pub fn replace_call(&self, method: &str, replaced: bool) {
        let mut held = self.2.lock().unwrap_or_else(PoisonError::into_inner);
        if replaced {
            held.insert(method.to_owned());
        } else {
            held.remove(method);
        }
    }

    /// The installed replacement for this runtime, if enabled. No lock crosses the call.
    pub fn replacement(&self, method: &str) -> Option<&'static ReplacedCall> {
        let held = self.2.lock().unwrap_or_else(PoisonError::into_inner);
        if !held.contains(method) {
            return None;
        }
        drop(held);
        REPLACED.get().map(Box::as_ref)
    }

    /// Whether `method` raises now: named here, or by the installed class-level patches (see [`install_class`]).
    pub fn raises(&self, method: &str) -> bool {
        if CLASS.get().is_some_and(|class| class(method)) {
            return true;
        }
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        !held.is_empty() && held.contains(method)
    }
}

/// What a test patched to raise on the state's class itself (`patch.object(AdvancedState, "journal", ...)`), for every
/// runtime at once while it lasts.
pub type Class = dyn Fn(&str) -> bool + Send + Sync;

static CLASS: std::sync::OnceLock<Box<Class>> = std::sync::OnceLock::new();

/// A test seam, given once: the advanced proxy (advserve `ops_proxy4b2`) answers [`Faults::raises`] also from the
/// state methods a test patched on the reference's class for the request being answered. The product installs none.
pub fn install_class(class: Box<Class>) {
    let _ = CLASS.set(class);
}

/// Whether a test patched `method` to raise on the state's class (test seam, seat proxy5g: the state's own methods a
/// code reaches through its Scoped - `restart_noted`, `restarts_since` - consult it, as the reference's patched class
/// method raises for every caller). Always false in the product, which installs none.
pub fn class_raises(method: &str) -> bool {
    CLASS.get().is_some_and(|class| class(method))
}

/// A state method a test replaced with a function of its own (`state.move = move`, test_advanced_ledger's
/// SubmissionUnknownTests: it raises the first time, then calls the real one): asked with the call's arguments by the
/// reference's names (`move(capability, target, *, actor, reason, ..., at)`), its answer the call's - a value, or the
/// fault it raised. The advanced proxy's test seam (seat proxy5j), given once; [`Faults::replace_call`] names the methods
/// of one runtime it answers. The product installs none.
pub type ReplacedCall =
    dyn Fn(&str, Vec<(&'static str, Value)>) -> StateResult<Value> + Send + Sync;

static REPLACED: std::sync::OnceLock<Box<ReplacedCall>> = std::sync::OnceLock::new();

/// The test seam above, given once (advserve `ops_proxy5j`).
pub fn install_replaced(replaced: Box<ReplacedCall>) {
    let _ = REPLACED.set(replaced);
}
