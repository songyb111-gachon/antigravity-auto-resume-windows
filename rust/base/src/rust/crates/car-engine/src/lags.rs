//! The start of each active lag and the last evidence of lag, even after
//! recovery. They answer different questions about the same conversation.
use std::collections::HashMap;

use car_machine::json::{Map, Value};
use car_machine::pyval::Py;

use crate::py::get;

/// How many conversations seen behind their rollout are remembered.
const LAGS_KEPT: usize = 512;
/// A lag seen within this is still looked at: twice the longest wait between two ticks (car-watcher's MAX_POLL).
const LAG_LOOKED_AT: f64 = 2.0 * 3600.0;

pub(crate) struct Lags {
    since: HashMap<String, f64>,
    seen: HashMap<String, f64>,
    cleared_at: f64,
}

impl Default for Lags {
    fn default() -> Self {
        Self {
            since: HashMap::new(),
            seen: HashMap::new(),
            cleared_at: f64::NEG_INFINITY,
        }
    }
}

impl Lags {
    /// A missing table leaves the clock and memory untouched. A failed
    /// reading is evidence of lag, just like a reading without a fresh flag.
    pub(crate) fn fold(
        &mut self,
        thread_id: &str,
        found: &Py<Map>,
        clock: &dyn Fn() -> f64,
    ) -> Option<bool> {
        if matches!(found, Ok(row) if matches!(get(row, "table"), Value::Bool(false))) {
            return None;
        }
        let now = clock();
        if matches!(found, Ok(row) if matches!(get(row, "fresh"), Value::Bool(true))) {
            if self.since.remove(thread_id).is_some() {
                self.forget_lags(now);
            }
            return Some(true);
        }
        self.since.entry(thread_id.to_owned()).or_insert(now);
        self.seen.insert(thread_id.to_owned(), now);
        self.forget_lags(now);
        Some(false)
    }

    pub(crate) fn since(&self, id: &str) -> Option<f64> {
        self.since.get(id).copied()
    }

    pub(crate) fn last_seen(&self, id: &str) -> f64 {
        self.seen.get(id).copied().unwrap_or(self.cleared_at)
    }

    pub(crate) fn cleared_at(&self) -> f64 {
        self.cleared_at
    }

    #[cfg(any(test, feature = "soak-probe"))]
    pub(crate) fn sizes(&self) -> (usize, usize) {
        (self.since.len(), self.seen.len())
    }

    /// Past `LAGS_KEPT` conversations seen behind, those seen so longest ago are forgotten, over or not, and until when
    /// one of them was behind is kept instead (`cleared_at`). A conversation behind now and still looked at is
    /// never one of them: when its lag began decides whether it is short.
    fn forget_lags(&mut self, now: f64) {
        let over = self.seen.len().saturating_sub(LAGS_KEPT);
        if over == 0 {
            return;
        }
        let mut seen: Vec<(f64, String)> = self
            .seen
            .iter()
            .filter(|(thread, seen)| {
                !(self.since.contains_key(*thread)
                    && (0.0..LAG_LOOKED_AT).contains(&(now - **seen)))
            })
            .map(|(thread, seen)| (*seen, thread.clone()))
            .collect();
        seen.sort_by(|one, other| one.0.total_cmp(&other.0));
        for (seen, thread) in seen.into_iter().take(over) {
            self.since.remove(&thread);
            self.seen.remove(&thread);
            self.cleared_at = self.cleared_at.max(seen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::py::row;
    use std::cell::{Cell, RefCell};

    #[test]
    fn only_false_means_no_table_and_only_true_means_fresh() {
        let mut lags = Lags::default();
        let calls = Cell::new(0);
        let now = || {
            calls.set(calls.get() + 1);
            f64::from(calls.get())
        };
        let missing = Ok(row(vec![
            ("table", Value::Bool(false)),
            ("fresh", Value::Bool(true)),
        ]));
        assert_eq!(lags.fold("a", &missing, &now), None);
        assert_eq!(calls.get(), 0);
        assert_eq!(lags.sizes(), (0, 0));
        for (index, found) in [
            Err("Exception"),
            Ok(Map::new()),
            Ok(row(vec![
                ("table", Value::Null),
                ("fresh", Value::from(1_i64)),
            ])),
            Ok(row(vec![
                ("table", Value::from(0_i64)),
                ("fresh", Value::from("true")),
            ])),
            Ok(row(vec![("fresh", Value::Bool(false))])),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(lags.fold("a", &found, &now), Some(false));
            assert_eq!(calls.get(), index as i32 + 1);
            assert_eq!(lags.since("a"), Some(1.0));
            assert_eq!(lags.last_seen("a"), (index + 1) as f64);
        }
        assert_eq!(lags.fold("a", &missing, &now), None);
        assert_eq!(lags.since("a"), Some(1.0));
        let fresh = Ok(row(vec![("fresh", Value::Bool(true))]));
        assert_eq!(lags.fold("a", &fresh, &now), Some(true));
        assert_eq!(calls.get(), 6);
        assert_eq!(lags.since("a"), None);
        assert_eq!(lags.last_seen("a"), 5.0);
        assert_eq!(lags.sizes(), (0, 1));
    }

    #[test]
    fn each_reading_precedes_its_own_clock_read() {
        let mut lags = Lags::default();
        let log = RefCell::new(Vec::new());
        let read = |id| {
            log.borrow_mut().push(id);
            Err("SourceError")
        };
        let now = || {
            log.borrow_mut().push("clock");
            12.0
        };
        for id in ["a", "b"] {
            assert_eq!(lags.fold(id, &read(id), &now), Some(false));
        }
        assert_eq!(log.into_inner(), ["a", "clock", "b", "clock"]);
    }

    #[test]
    fn active_lags_can_exceed_512_until_the_two_hour_boundary() {
        let mut lags = Lags::default();
        assert_eq!(lags.last_seen("unknown"), f64::NEG_INFINITY);
        for i in 0..=512 {
            lags.fold(&i.to_string(), &Err("Exception"), &|| i as f64);
        }
        assert_eq!(lags.sizes(), (513, 513));
        lags.fold("512", &Err("Exception"), &|| 7199.0);
        assert_eq!(lags.since("0"), Some(0.0));
        lags.fold("512", &Err("Exception"), &|| 7200.0);
        assert_eq!(lags.sizes(), (512, 512));
        assert_eq!(lags.since("0"), None);
        assert_eq!(lags.since("1"), Some(1.0));
        assert_eq!(lags.since("512"), Some(512.0));
        assert_eq!(lags.cleared_at(), 0.0);
        assert_eq!(lags.last_seen("unknown"), 0.0);
    }

    #[test]
    fn a_finished_lag_can_be_forgotten_while_older_active_ones_stay() {
        let mut lags = Lags::default();
        let fresh = Ok(row(vec![("fresh", Value::Bool(true))]));
        for i in 0..=512 {
            lags.fold(&i.to_string(), &Err("Exception"), &|| i as f64);
        }
        lags.fold("511", &fresh, &|| 513.0);
        assert_eq!(lags.sizes(), (512, 512));
        assert_eq!(lags.since("0"), Some(0.0));
        assert_eq!(lags.last_seen("0"), 0.0);
        assert_eq!(lags.cleared_at(), 511.0);
        assert_eq!(lags.last_seen("unknown"), 511.0);
    }
}
