//! A mirrored native list can mirror the subitem but keep its chip
//! anchored at the physical left. Text inside still reads right to left.
use super::List;
use crate::{
    controls::{chip::Chip, exact},
    layout::{Flow, Measuring},
};
use car_platform::ui::Rect;

impl List {
    pub(super) fn chip_box(&self, chip: &Chip, m: &Measuring<'_>, cell: Rect, flow: Flow) -> Rect {
        if self.left_chips && flow == Flow::RightToLeft {
            // Undo the mirrored four-DIP inset and use the ten-DIP inset.
            let offset = exact(10., m.scale) - exact(4., m.scale);
            chip.in_cell(m, cell.moved(offset, 0.), Flow::LeftToRight)
        } else {
            chip.in_cell(m, cell, flow)
        }
    }
}
