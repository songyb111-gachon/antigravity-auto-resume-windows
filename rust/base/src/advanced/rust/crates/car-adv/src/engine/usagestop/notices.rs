//! What the stop has to say to the icon.

use car_machine::json::{Map, Value};

use super::super::resetwatch::Row;
use super::super::usage::{Bound, cell};
use super::{NOTICES_KEPT, StopInner};
use crate::control::meter::NOTICE_FOR;

/// A notice for the icon (`_notices`): its key, kind, window and reset, and when.
#[derive(Clone, Debug)]
pub struct Notice {
    pub key: String,
    pub kind: String,
    pub window_minutes: Value,
    pub at: f64,
    pub reset_at: Value,
}

impl StopInner {
    /// `_notice(kind, window)`: a notice for the icon, once by its key - whether it is new.
    pub fn notice(&mut self, kind: &str, window: &Row) -> bool {
        let now = self
            .bound()
            .map_or_else(crate::state::session::wall_clock, Bound::now);
        let minutes = cell(window, "minutes").clone();
        let reset = cell(window, "reset_at").clone();
        let tail = if car_machine::pyval::truthy(&reset) {
            car_machine::pytext::py_str(&reset)
        } else {
            format!("{}", (now / NOTICE_FOR).floor() as i64)
        };
        let key = format!("{kind}:{}:{tail}", car_machine::pytext::py_str(&minutes));
        if self.notices.iter().any(|notice| notice.key == key) {
            return false;
        }
        self.notices.push(Notice {
            key,
            kind: kind.to_owned(),
            window_minutes: minutes,
            at: now,
            reset_at: reset,
        });
        if self.notices.len() > NOTICES_KEPT {
            let extra = self.notices.len() - NOTICES_KEPT;
            self.notices.drain(..extra);
        }
        true
    }

    /// `notices(now)`: what the stop has to say to the icon now - the notices of the last NOTICE_FOR seconds.
    pub fn notices(&self, now: f64) -> Vec<Value> {
        self.notices
            .iter()
            .filter(|notice| (0.0..NOTICE_FOR).contains(&(now - notice.at)))
            .map(|notice| {
                let mut map = Map::new();
                map.insert("key".into(), Value::from(notice.key.as_str()));
                map.insert("kind".into(), Value::from(notice.kind.as_str()));
                map.insert("window_minutes".into(), notice.window_minutes.clone());
                map.insert("reset_at".into(), notice.reset_at.clone());
                Value::Object(map)
            })
            .collect()
    }
}
