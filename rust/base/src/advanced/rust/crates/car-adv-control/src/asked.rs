//! A module function a test patched, asked of the test (the advanced proxy, seat page; a test seam the product never
//! installs). The reference's control code looks its module functions up when it calls them (`latest_status(...)`,
//! `from .sendnow import wake; wake(paths)`), so a test's `patch.object(steer, "latest_status", ...)` or
//! `patch.object(sendnow, "wake", return_value=True)` decides what that call answers. car-adv calls its own; where
//! advserve installed an asker for the thread, each such call first asks it by the reference's dotted name: `None` is
//! "not patched" (the call goes on as car-adv's own), `Some(Ok(value))` the patch's answer, `Some(Err(class))` its raise.
//! Nothing installs an asker in the product, so every call is car-adv's own, unchanged.

use std::cell::RefCell;
use std::rc::Rc;

use car_machine::json::Value;

/// What advserve installs: the reference's dotted name and the call's arguments to the test's answer, or None.
/// Held as an `Rc`, so an answer that calls car-adv again (a nested call) may ask or install again.
pub type Asker = Rc<dyn Fn(&str, &[Value]) -> Option<Result<Value, String>>>;

thread_local! {
    static ASKER: RefCell<Option<Asker>> = const { RefCell::new(None) };
}

/// Install `asker` for this thread (None takes it away); the one before it comes back.
pub fn install(asker: Option<Asker>) -> Option<Asker> {
    ASKER.with(|held| held.replace(asker))
}

/// The test's answer for `name(args)` where it patched `name`; None where it did not, or where no asker is installed.
pub fn ask(name: &str, args: &[Value]) -> Option<Result<Value, String>> {
    let asker = ASKER.with(|held| held.borrow().clone());
    asker.and_then(|asker| asker(name, args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_installed_asks_nothing_and_an_asker_answers_only_what_it_names() {
        assert!(ask("control.sendnow.wake", &[]).is_none());
        let before = install(Some(Rc::new(|name: &str, _args: &[Value]| {
            (name == "control.sendnow.wake").then(|| Ok(Value::Bool(true)))
        })));
        assert!(before.is_none());
        assert!(matches!(
            ask("control.sendnow.wake", &[]),
            Some(Ok(Value::Bool(true)))
        ));
        assert!(ask("control.steer.latest_status", &[]).is_none());
        assert!(install(None).is_some());
        assert!(ask("control.sendnow.wake", &[]).is_none());
    }
}
