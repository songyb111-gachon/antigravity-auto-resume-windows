//! SettingsApp.BuildColumns. The outside slot is a page, but only its
//! children scroll. A short window can need a track on the rail as well.
use super::{NodeId, Pass, Pixels};

impl Pass<'_> {
    pub(super) fn height_of_all(&mut self, children: &[NodeId], width: i32) -> i32 {
        self.tallest_filled(children.iter().map(|child| (*child, width)))
    }

    pub(super) fn page_columns(&mut self, ids: &[NodeId], at: Pixels, start: f32, rail: f32) {
        let Some((&first, pages)) = ids.split_first() else {
            return;
        };
        let width = self.near(rail);
        let split = (self.near(start) + width).min(at.w);
        // Keep the body fixed. If the track and the full-width tabs need
        // more than the column, take it from the outside margin.
        let needed = if self.height(first, width) > at.h {
            self.widths(first).0.max(width)
        } else {
            width
        };
        let left = (split - needed).max(0);
        self.place(first, Pixels::new(at.x + left, at.y, split - left, at.h));
        let room = Pixels::new(at.x + split, at.y, at.w - split, at.h);
        if let Some((&body, layers)) = pages.split_first() {
            // FitSections reserves the bar even for a short section, and
            // recalculates that width from the current viewport on resize.
            self.place_with_gutter(body, room, true);
            for &layer in layers {
                self.place(layer, Pixels::new(room.x, room.y, 0, 0));
            }
        }
    }
}
