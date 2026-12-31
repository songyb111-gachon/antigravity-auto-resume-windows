//! AdvancedPage.cs, HoldTabs: the window is no narrower than the edition's tabs in one row, on a screen that has the room.
use super::*;
use crate::pages;

/// `at` as wide as `row` on a screen with `work` to stand in, from the same left edge as far as that leaves it on the screen.
fn widened(at: Pixels, row: i32, work: Pixels) -> Pixels {
    let w = at.w.max(row.min(work.w));
    let x = at.x.min(work.x + work.w - w).max(work.x.min(at.x));
    Pixels { x, w, ..at }
}

impl Surface<'_> {
    /// Held again before the window is laid out: the edition's words may have come, or the Chat tab with its listing. The
    /// least width only grows, as in C#.
    pub(super) fn hold_tabs(&mut self, window: &Window, data: &Data) {
        let m = crate::page::measure(&self.setter, self.room);
        let row = pages::needed(data, self.locale, self.plug, self.book.tabs_ready(), &m);
        let (sizes, dpi, at) = (window.sizes(), window.dpi(), window.place());
        window.hold_width(dpi.dips(row));
        let frame = (at.w - sizes.client(dpi).0).max(0);
        if window.stance() != Stance::Normal || at.w - frame >= row {
            return;
        }
        let Some(work) = Screens::now().of(at).map(|screen| screen.work) else {
            return;
        };
        let to = widened(at, row + frame, work);
        if to != at {
            window.move_to(to);
            self.room.width = to.w - frame;
        }
    }
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
