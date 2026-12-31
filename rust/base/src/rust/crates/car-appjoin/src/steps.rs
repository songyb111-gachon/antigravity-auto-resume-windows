//! A step number names a position. Only the app can say which attempt is there now.
use crate::join::{Join, UNREAD};
use crate::memory::Stop;
use car_machine::app::error::Answer;
use car_machine::app::evidence::Check;
use car_machine::domain::ids::interruption_id;
use car_machine::json::Value;
use car_machine::pyval::Py;

impl Stop {
    pub(crate) fn matches(&self, thread: &str, identity: f64) -> bool {
        let Some((id, home)) = &self.record else {
            return self.identity_at == identity;
        };
        interruption_id(
            &Value::from(thread),
            &Value::from(self.anchor.event.as_str()),
            &Value::Float(identity),
            &Value::from(self.anchor.index.get()),
            &Value::from(home.as_str()),
        )
        .as_deref()
            == Ok(id.as_str())
    }

    pub(crate) fn same(&self, thread: &str, other: &Self) -> bool {
        self.anchor == other.anchor
            && (!self.step
                || match (&self.record, &other.record) {
                    (Some(a), Some(b)) => a == b,
                    (_, None) => self.matches(thread, other.identity_at),
                    _ => other.matches(thread, self.identity_at),
                })
    }
}

impl Join {
    pub(crate) fn identify(&self, thread: &str, mut stop: Stop, seen: Check) -> Py<(Stop, Check)> {
        if stop.step && seen.still_stopped().holds(|yes| *yes) {
            let Answer::Known(identity) = self.app.step_identity(&seen) else {
                return Err(UNREAD);
            };
            // An edit between scans can supersede an old row. Only a scan
            // may register the replacement and only its own proof can send it.
            if let Some(current) = self.memory.borrow().step(thread, &stop, identity.seconds()) {
                stop = current;
            }
            stop.identity_at = identity.seconds();
        }
        Ok((stop, seen))
    }
}
