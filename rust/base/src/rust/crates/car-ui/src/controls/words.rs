//! The words on a control: what they are, how much room they take, and drawing them in a colour that is on its way.
//!
//! The C# window writes with GDI, which keeps a sixth of the line's height free left of a text and a quarter right of it,
//! whichever way it is read. Every width of its controls has that in it, so [`Margin::Kept`] keeps it here.

use car_platform::ui::text::{Align, Extent, Fit, Setting};
use car_platform::ui::{Colour, Point, Rect};

use crate::layout::{Flow, Measuring, Widths};
use crate::theme::{Role, TextSize};
use crate::tree::{Change, Paint};

/// A line measured to fit is given this much more, or its own rounding could break it.
const HAIR: f32 = 0.02;

/// What is free before and after the words, beyond a control's own room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Margin {
    None,
    Kept,
    /// Both after them.
    After,
}

/// A control's words. Where the room is too small they go on in the next line; they are never cut.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    text: String,
    role: Role,
    align: Align,
    margin: Margin,
}

/// `length` in the next whole pixels up, in DIPs.
fn up(length: f32, scale: f32) -> f32 {
    (length * scale - 1e-3).ceil() / scale
}

impl Words {
    pub fn new(text: impl Into<String>, role: Role, align: Align, margin: Margin) -> Words {
        Words {
            text: text.into(),
            role,
            align,
            margin,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn set(&mut self, text: &str) -> Option<Change> {
        (self.text != text).then(|| {
            text.clone_into(&mut self.text);
            Change::Size
        })
    }

    pub fn setting(&self, text: TextSize, room: f32) -> Setting {
        Setting {
            style: self.role.style(text),
            fit: Fit::Words,
            align: self.align,
            room: room.max(0.0),
        }
    }

    /// Where they are in `room` across: from its left on, and how wide.
    fn across(&self, room: f32, line: f32, scale: f32, flow: Flow) -> (f32, f32) {
        let (before, after) = self.margins(line, scale);
        let wide = room - before - after;
        let left = match (self.margin, flow) {
            (Margin::After, Flow::RightToLeft) => after,
            _ => before,
        };
        (left, wide)
    }

    /// What is free beside them, where a line of theirs is `line` tall: left and right of them, or before and after
    /// where it is all after them.
    pub fn margins(&self, line: f32, scale: f32) -> (f32, f32) {
        match self.margin {
            Margin::None => (0.0, 0.0),
            Margin::Kept => (up(line / 6.0, scale), up(line / 4.0, scale)),
            Margin::After => (0.0, up(line / 6.0, scale) + up(line / 4.0, scale)),
        }
    }

    pub fn widths(&self, with: &Measuring<'_>) -> Widths {
        if self.text.is_empty() {
            return Widths::default();
        }
        let style = self.role.style(with.text);
        let line = with.measure.extent(&self.text, &Setting::line(style));
        let (before, after) = self.margins(line.height, with.scale);
        let whole = |width: f32| before + up(width, with.scale) + after + HAIR;
        Widths {
            least: whole(with.measure.narrowest(&self.text, style)),
            ideal: whole(line.width),
        }
    }

    /// How much room they take in `room` across, which holds what is free beside them too.
    pub fn extent(&self, with: &Measuring<'_>, room: f32) -> Extent {
        if self.text.is_empty() {
            return Extent::default();
        }
        let style = self.role.style(with.text);
        let line = with.measure.extent(&self.text, &Setting::line(style));
        let (before, after) = self.margins(line.height, with.scale);
        with.measure
            .extent(&self.text, &self.setting(with.text, room - before - after))
    }

    /// Draws them in `rect`, in the middle of its height.
    pub fn draw(&self, with: &Paint<'_, '_>, rect: Rect, ink: Colour) {
        self.set_in(with, rect, ink, |tall| (rect.h - tall) / 2.0);
    }

    /// SoftCheck centres the whole block in device pixels, including when it wraps.
    pub(super) fn draw_toggle(&self, with: &Paint<'_, '_>, rect: Rect, ink: Colour) {
        self.set_in(with, rect, ink, |tall| {
            super::middle(rect.h, tall, with.painter.scale())
        });
    }

    /// Draws them down from the top of `rect`.
    pub fn draw_down(&self, with: &Paint<'_, '_>, rect: Rect, ink: Colour) {
        self.set_in(with, rect, ink, |_| 0.0);
    }

    /// Draws them in one line in the middle of the height of `rect`, an ellipsis where they do not fit, `role` for their
    /// weight.
    pub fn draw_line(&self, with: &Paint<'_, '_>, rect: Rect, role: Role, ink: Colour) {
        self.single(with, rect, role, ink, false)
    }

    /// VerticalCenter in a SoftCombo or a section tab leaves an odd pixel below the text.
    pub(crate) fn draw_field_line(
        &self,
        with: &Paint<'_, '_>,
        rect: Rect,
        role: Role,
        ink: Colour,
    ) {
        self.single(with, rect, role, ink, true)
    }

    fn single(&self, with: &Paint<'_, '_>, rect: Rect, role: Role, ink: Colour, snap: bool) {
        let style = role.style(with.text);
        let Ok(line) = with.setter.paragraph(&self.text, &Setting::line(style)) else {
            return;
        };
        let tall = line.extent().height;
        let (left, wide) = self.across(rect.w, tall, with.painter.scale(), with.flow);
        let mut room = Rect::new(rect.x + left, rect.y, wide.max(0.0), rect.h);
        if snap {
            room.y += super::middle(rect.h, tall, with.painter.scale());
            room.h = tall;
        }
        let setting = Setting {
            style,
            fit: Fit::Ellipsis,
            ..self.setting(with.text, room.w)
        };
        self.write(with, room, &setting, ink);
    }

    /// How wide one line of them is in `role`, with what is free beside it, and how tall.
    pub fn line(&self, with: &Measuring<'_>, role: Role) -> Extent {
        let line = with
            .measure
            .extent(&self.text, &Setting::line(role.style(with.text)));
        let (before, after) = self.margins(line.height, with.scale);
        Extent {
            width: before + up(line.width, with.scale) + after,
            height: up(line.height, with.scale),
            lines: line.lines,
        }
    }

    /// Draws them in `rect` laid out by `setting`, in the middle of its height.
    pub fn write(&self, with: &Paint<'_, '_>, rect: Rect, setting: &Setting, ink: Colour) {
        if let Ok(words) = with.setter.paragraph(&self.text, setting) {
            let top = rect.y + (rect.h - words.extent().height) / 2.0;
            with.painter.text(&words, Point::new(rect.x, top), ink);
        }
    }

    pub(crate) fn write_cell(
        &self,
        with: &Paint<'_, '_>,
        rect: Rect,
        setting: &Setting,
        ink: Colour,
    ) {
        if let Ok(words) = with.setter.paragraph(&self.text, setting) {
            let top = rect.y + super::middle(rect.h, words.extent().height, with.painter.scale());
            with.painter.text(&words, Point::new(rect.x, top), ink);
        }
    }

    fn set_in(&self, with: &Paint<'_, '_>, rect: Rect, ink: Colour, down: impl Fn(f32) -> f32) {
        if self.text.is_empty() {
            return;
        }
        let one = Setting::line(self.role.style(with.text));
        // What cannot be laid out is not drawn; the layout gave it no room either.
        let Ok(line) = with.setter.paragraph(&self.text, &one) else {
            return;
        };
        let tall = line.extent().height;
        let (left, wide) = self.across(rect.w, tall, with.painter.scale(), with.flow);
        let setting = self.setting(with.text, wide);
        if let Ok(words) = with.setter.paragraph(&self.text, &setting) {
            let top = rect.y + down(words.extent().height);
            with.painter
                .text(&words, Point::new(rect.x + left, top), ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_space_below_a_tab_switch_or_field_does_not_alternate_with_its_origin() {
        let scale = 1.5;
        for (height, inset) in [(48., 11.), (39., 7.), (52., 13.)] {
            let y = super::super::middle(height / scale, 25. / scale, scale);
            assert!((y * scale - inset).abs() < 0.001);
        }
    }

    #[test]
    fn a_sixth_of_the_line_is_free_left_of_words_and_a_quarter_right_whichever_way_they_are_read() {
        let across = |margin, flow| {
            Words::new("words", Role::Body, Align::Start, margin).across(100.0, 24.0, 1.0, flow)
        };
        for (margin, flow, at) in [
            (Margin::Kept, Flow::LeftToRight, (4.0, 90.0)),
            (Margin::Kept, Flow::RightToLeft, (4.0, 90.0)),
            (Margin::After, Flow::LeftToRight, (0.0, 90.0)),
            (Margin::After, Flow::RightToLeft, (10.0, 90.0)),
            (Margin::None, Flow::LeftToRight, (0.0, 100.0)),
            (Margin::None, Flow::RightToLeft, (0.0, 100.0)),
        ] {
            assert_eq!(across(margin, flow), at, "{margin:?} {flow:?}");
        }
    }
}
