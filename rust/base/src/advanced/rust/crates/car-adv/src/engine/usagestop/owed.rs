//! The stop of a window newly held, until it is made or the person is told it was not (bug hunt ADVE-8).
//!
//! Which conversations run cannot always be told at the very tick a window becomes held. The stop is owed then: tried
//! again each tick, for OWED_FOR. It is marked beside the choices too, from the tick the window becomes held until the stop
//! has been made, so a watcher that ends in between leaves it to the next one.

use car_policy::plug::View;

use super::super::resetwatch::Row;
use super::super::stopkept::eq;
use super::super::usage::{Bound, cell, is_time, meter_rows, windows};
use super::{StopInner, Targets};

/// How long a stop whose running turns cannot be told is tried again, each tick, before a notice says so.
pub const OWED_FOR: f64 = 300.0;
const CAPABILITY: &str = "usage_pause";
/// The mark of since when a stop is owed.
const SINCE: &str = "owed:since";

/// A stop still owed: its window, since when, and the conversations asked already.
struct Owed {
    window: Row,
    since: f64,
    asked: Vec<String>,
}

/// What of it this process knows.
#[derive(Default)]
pub struct Kept {
    owed: Option<Owed>,
    /// Whether the mark is there; None until it was looked at.
    marked: Option<bool>,
}

impl StopInner {
    /// The turns to stop now: those running as a window becomes held, and - where they could not all be told then - the
    /// rest at a later tick while it is held, until OWED_FOR has passed and the person is told.
    pub(super) fn due(&mut self, view: &dyn View, newly: &[Row]) -> (Targets, Option<Row>) {
        let nothing = (Vec::new(), None);
        let now = self
            .bound()
            .map_or_else(crate::state::session::wall_clock, Bound::now);
        if let Some(window) = newly.first() {
            self.owed.owed = Some(Owed {
                window: window.clone(),
                since: now,
                asked: Vec::new(),
            });
            self.mark_owed(Some(now));
        } else if self.owed.marked.is_none() {
            self.owed.owed = self.owed_before();
        }
        let held = self.owed.owed.is_some() && !matches!(self.core.holding(), Ok(false));
        let Some(mut owed) = self.owed.owed.take().filter(|_| held) else {
            self.mark_owed(None);
            return nothing;
        };
        if !(0.0..OWED_FOR).contains(&(now - owed.since)) {
            // Too late: what runs now may be work begun since. Nothing is stopped any more, and that is said.
            self.not_stopped(&owed.window);
            self.mark_owed(None);
            return nothing;
        }
        let window = Some(owed.window.clone());
        let (mut found, all) = self.running(view).unwrap_or_default();
        found.retain(|(thread, _)| !owed.asked.contains(thread));
        if !all {
            owed.asked
                .extend(found.iter().map(|(thread, _)| thread.clone()));
            self.owed.owed = Some(owed);
        }
        if all && found.is_empty() {
            self.mark_owed(None);
        }
        (found, window)
    }

    /// The stop a watcher that ended left owed, its window the one held.
    fn owed_before(&mut self) -> Option<Owed> {
        let bound = self.bound()?.clone();
        let Ok(since) = bound.call(|scoped| scoped.state.mark(CAPABILITY, SINCE)) else {
            return None;
        };
        self.owed.marked = Some(since.is_some());
        let since = since?;
        let rows = bound.call(meter_rows).ok()?;
        let window = windows(&rows).into_iter().find(|row| {
            let held = cell(row, "paused_reset_at");
            is_time(held) && eq(held, cell(row, "reset_at"))
        })?;
        Some(Owed {
            window,
            since: since as f64,
            asked: Vec::new(),
        })
    }

    /// Clear the mark once the entire list was read and processed.
    pub(super) fn stopped_all(&mut self) {
        if self.owed.owed.is_none() {
            self.mark_owed(None);
        }
    }

    fn mark_owed(&mut self, since: Option<f64>) {
        if since.is_none() && self.owed.marked != Some(true) {
            return;
        }
        let Some(bound) = self.bound() else { return };
        let at = since.map(|since| since.trunc() as i64);
        if bound.call(|scoped| scoped.state.stop_owed(at)).is_ok() {
            self.owed.marked = Some(at.is_some());
        }
    }

    pub(super) fn not_stopped(&mut self, window: &Row) {
        self.count("not_stopped");
        self.notice("not_stopped", window);
    }
}
