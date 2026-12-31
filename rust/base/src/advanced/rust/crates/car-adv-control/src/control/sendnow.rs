//! `control/sendnow.py` (seat S7.3a): Send now - one waiting recovery a person chose, sent at the watcher's next look
//! (v0.6.14). The request (`request`, the bridge's advanced-send-now) is a FORCE_ONCE override of that record, renewed
//! by a second click, that lapses after LIFETIME; the hook at P7 (`capabilities::sendnow`) answers SEND_NOW only for a record core holds as
//! waiting with such a request made since the capability last stood where it stands ([`fresh`], which the claim
//! ledger checks again: `ledger.rs`).

use car_config::Paths;
use car_machine::domain::ids;
use car_machine::json::Value;

use super::context::Context;
use super::kit::{object, text};
use crate::vocabulary::{ArmingState, OverrideKind, Refusal};

pub const CAPABILITY: &str = "send_now";
use crate::state::freshness::LIFETIME;
pub const REQUESTED: &str = "requested";

/// `wake(paths)`: wake the watcher, as Retry now does (core's control/actions.py); Err where the event cannot be
/// made, as the reference raises.
#[allow(clippy::result_unit_err)] // the reference raises; what it raises is not read
pub fn wake(paths: &Paths) -> Result<bool, ()> {
    // A test's patch of the reference's `sendnow.wake` answers first (crate::asked; never in the product): its value
    // as the reference's callers read it, or its raise.
    if let Some(found) = crate::asked::ask("control.sendnow.wake", &[]) {
        return found
            .map(|value| car_machine::pyval::truthy(&value))
            .map_err(|_| ());
    }
    if let Some(wake) = WAKE.get() {
        return wake(paths);
    }
    event_wake(paths)
}

/// A wake that answers [`wake`] instead of the watcher's named event.
pub type Wake = dyn Fn(&Paths) -> Result<bool, ()> + Send + Sync;

static WAKE: std::sync::OnceLock<Box<Wake>> = std::sync::OnceLock::new();

/// A test seam, given once: the advanced proxy (advserve `ops_proxy4b`) answers [`wake`] with the test's patch of
/// `control.sendnow.wake`, else [`event_wake`]. The product installs none.
pub fn install_wake(wake: Box<Wake>) {
    let _ = WAKE.set(wake);
}

/// [`wake`] by the watcher's named event of `paths`' state folder.
#[allow(clippy::result_unit_err)] // the reference raises; what it raises is not read
pub fn event_wake(paths: &Paths) -> Result<bool, ()> {
    let name = &paths.state_dir;
    car_platform::sync::WakeEvent::new(name)
        .map(|found| found.signal())
        .map_err(|_| ())
}

/// `request(runtime, interruption_id)`: advanced-send-now.
pub fn request(runtime: &dyn Context, interruption_id: &Value) -> super::resets::Result<Value> {
    let refusal = |refusal: Refusal| Ok(super::resets::refusal(refusal));
    if !ids::is_interruption_id(interruption_id, false) {
        return refusal(Refusal::InvalidRequest);
    }
    if runtime.registry().get(CAPABILITY).is_none() {
        return refusal(Refusal::UnknownCapability);
    }
    if runtime.states(true, &[]).state_of(CAPABILITY) != ArmingState::Armed {
        return refusal(Refusal::NotOn);
    }
    let now = runtime.now();
    let at = Value::Float(now);
    let wrote = super::resets::call(
        runtime,
        "renew_override",
        &[
            interruption_id.clone(),
            text(CAPABILITY),
            text(OverrideKind::ForceOnce.as_str()),
        ],
        &[("at", at.clone())],
    )
    .and_then(|_| {
        super::resets::call(
            runtime,
            "counted",
            &[text(CAPABILITY), text(REQUESTED)],
            &[("at", at)],
        )
    });
    match wrote {
        Ok(_) => {}
        Err(error) if error.is_state() => return refusal(Refusal::StateUnavailable),
        Err(error) => return Err(error),
    }
    let _ = wake(runtime.paths());
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("expires_at", Value::Float(now + LIFETIME as f64)),
    ]))
}
