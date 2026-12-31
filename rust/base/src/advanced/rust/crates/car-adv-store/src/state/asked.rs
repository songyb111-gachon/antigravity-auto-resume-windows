//! A state method a test replaced on one state of its own (test seam, seat proxy5h): `patch.object(runtime.state,
//! "stamped", failing)` replaces the reference's method on that one `AdvancedState`, and every `Scoped` of it then
//! calls the replacement - its closures look the method up on the state at each call (`state.stamped(capability,
//! key)`, `state/choices.py`). The advanced proxy installs [`install`] once and answers, for the state at that address,
//! whether the method is replaced now - and if so, what the test's replacement answers or raises. The product installs
//! nothing: every `Scoped` read below then goes to the state as before.

use std::sync::OnceLock;

use car_machine::json::Value;

use super::errors::Result;
use super::session::AdvancedState;

/// `state.<method>(*args)` as the test replaced it on `state`: None where it replaced nothing (the state's own then).
pub type Asked = dyn Fn(&AdvancedState, &str, Vec<Value>) -> Option<Result<Value>> + Send + Sync;

static ASKED: OnceLock<Box<Asked>> = OnceLock::new();

/// A test seam, given once (advserve): the state methods a test replaced, asked of it.
pub fn install(asked: Box<Asked>) {
    let _ = ASKED.set(asked);
}

/// What the test's replacement of `method` on `state` answers, where it replaced it.
pub(crate) fn asked(
    state: &AdvancedState,
    method: &str,
    args: Vec<Value>,
) -> Option<Result<Value>> {
    ASKED.get().and_then(|asked| asked(state, method, args))
}
