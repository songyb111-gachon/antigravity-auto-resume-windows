//! A link (SoftFields.cs `SoftLink`): words in the accent, underlined under the pointer, while they are held and while
//! the keyboard is on them.

use car_platform::ui::painter::Stroke;
use car_platform::ui::text::Align;
use car_platform::ui::{Point, Rect};

use super::{
    Ability, Access, Action, Control, Focus, Input, Keys, Kind, RING, Reply, Touch, Where, exact,
    off,
    words::{Margin, Words},
};
use crate::clock::{Clock, Glide, PRESS, TRANSITION};
use crate::layout::{Measuring, Widths};
use crate::theme::{Corner, Role, Token, hairline, mix};
use crate::tree::{Change, Paint, Widget};

/// What is free on each side of the words.
const PAD: f32 = 3.0;
const RING_GAP: f32 = 2.0;
const RING_LINE: f32 = 2.0;

/// It was followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Followed;

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    words: Words,
    touch: Touch,
    line: Glide<f32>,
}

impl Link {
    pub fn new(text: impl Into<String>) -> Link {
        Link {
            words: Words::new(text, Role::Body, Align::Start, Margin::After),
            touch: Touch::new(Keys::Link),
            line: Glide::at(0.0),
        }
    }

    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        self.words.set(text)
    }

    fn underlined(&self) -> bool {
        let press = self.touch.press();
        press.over() || press.is_down() || press.focus() == Focus::Shown
    }
}

impl Widget for Link {
    fn name(&self) -> &str {
        self.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let words = self.words.widths(with);
        let around = exact(2.0 * PAD, with.scale);
        Widths {
            least: words.least + around,
            ideal: words.ideal + around,
        }
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        let around = exact(2.0 * PAD, with.scale);
        self.words.extent(with, width - around).height + around
    }

    fn overhang(&self) -> f32 {
        RING
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let looks = self.touch.looks(with.clock);
        let colour = |token| with.skin.colour(token);
        let ink = mix(
            colour(Token::Accent),
            colour(Token::AccentPressed),
            looks.down,
        );
        let [pad, around] = [PAD, 2.0 * PAD].map(|free| exact(free, with.painter.scale()));
        let room = Rect::new(pad, 0.0, rect.w - around, rect.h);
        let room = with.flow.place(room, rect.w).moved(rect.x, rect.y);
        self.words.draw(with, room, ink);
        let setting = self.words.setting(with.text, room.w);
        let Ok(words) = with.setter.paragraph(self.words.text(), &setting) else {
            return;
        };
        let extent = words.extent();
        let scale = with.painter.scale();
        let top = with
            .painter
            .snap(Point::new(room.x, room.y + (room.h - extent.height) / 2.0));
        // The box of the words has what is free after them in it, and so has the line under them.
        let lines = words.lines();
        let line = lines.first().map_or(0.0, |line| line.height);
        let free = self.words.margins(line, scale).1;
        let wide = |width: f32| ((width * scale - 1e-3).ceil() / scale + free).min(room.w);
        let block = Rect::new(0.0, 0.0, wide(extent.width), extent.height);
        let block = with.flow.place(block, room.w).moved(room.x, top.y);
        let shown = f64::from(self.line.value(with.clock));
        if shown > 0.0 {
            // Under each line, along its own words.
            let thin = hairline(scale);
            for line in &lines {
                let Ok(boxes) = words.boxes(line.range.clone()) else {
                    continue;
                };
                let long = boxes.iter().map(|part| part.w).sum();
                let under = Rect::new(0.0, line.top + line.height - thin, wide(long), thin);
                let under = with.flow.place(under, room.w).moved(room.x, top.y);
                with.painter.fill(under, ink.at(shown));
            }
        }
        if self.touch.shows_ring(with.clock) {
            // Soft.FocusRing, the older ring: its line 2 out from a pixel round the words, on a corner half as round.
            let theme = with.skin.theme();
            let ring = block.grown(1.0 / scale + RING_GAP);
            let radius = theme.radius(Corner::Small, f32::MAX) / 2.0 + RING_GAP;
            if let Some(line) = off(with, ring, radius) {
                let stroke = Stroke::plain(RING_LINE);
                with.painter
                    .stroke_shape(&line, theme.colour(Token::Focus), stroke);
            }
        }
    }
}

impl Control for Link {
    type Event = Followed;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Followed> {
        let before = self.touch.press();
        let (felt, change) = self.touch.feel(at, input);
        let pressed = before.is_down() != self.touch.press().is_down();
        let takes = if pressed { PRESS } else { TRANSITION };
        let line = if self.underlined() { 1.0 } else { 0.0 };
        self.line.go(at.clock, line, takes);
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(Followed),
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access::pressed(Kind::Link, self.words.text(), Action::Press, &self.touch)
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}
