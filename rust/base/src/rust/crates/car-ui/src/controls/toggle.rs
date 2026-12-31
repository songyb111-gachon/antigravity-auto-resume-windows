//! What a switch and a check box have in common (SoftFields.cs `SoftCheck`): a glyph with its words after it, the two
//! ways it can stand, and how it gets from one to the other.
//!
//! A press asks to be turned ([`Turned`]) and turns nothing: a caller that has to ask first, or whose change may fail,
//! turns it with `set_on` once it is so.

use car_brand::checkbox::LAYOUT;
use car_platform::ui::Rect;
use car_platform::ui::text::Align;

use super::{
    Ability, Keys, Reply, Touch, Where, exact, middle,
    touch::Input,
    words::{Margin, Words},
};
use crate::clock::{Clock, Glide, TRANSITION};
use crate::layout::{Flow, Measuring, Widths};
use crate::theme::{Role, Token};
use crate::tree::{Change, Paint};

/// It was pressed, and is to be this way from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turned(pub bool);

/// What is kept free after the words, and above and below the taller of the glyph and the words together.
const ROOM: f32 = 6.0;

/// The glyph's size, and how far from it the words are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Glyph {
    pub width: f32,
    pub height: f32,
    pub gap: f32,
}

impl Glyph {
    /// Where the words start.
    fn beside(self, scale: f32) -> f32 {
        exact(self.width, scale) + exact(self.gap, scale)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Toggle {
    pub words: Words,
    pub touch: Touch,
    pub on: bool,
    pub turn: Glide<f32>,
}

/// One of car-brand's sizes.
pub(super) fn size(key: &str) -> f32 {
    LAYOUT.at(key).f() as f32
}

impl Toggle {
    pub fn new(text: String, on: bool) -> Toggle {
        Toggle {
            words: Words::new(text, Role::Label, Align::Start, Margin::Kept),
            touch: Touch::new(Keys::Space),
            on,
            turn: Glide::at(if on { 1.0 } else { 0.0 }),
        }
    }

    pub fn set_on(&mut self, clock: &Clock, on: bool) -> Option<Change> {
        if on == self.on {
            return None;
        }
        self.on = on;
        self.turn.go(clock, if on { 1.0 } else { 0.0 }, TRANSITION);
        Some(Change::Look)
    }

    pub fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Turned> {
        let (felt, change) = self.touch.feel(at, input);
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(Turned(!self.on)),
            change,
        }
    }

    pub fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }

    pub fn widths(&self, glyph: Glyph, with: &Measuring<'_>) -> Widths {
        let words = self.words.widths(with);
        let beside = glyph.beside(with.scale) + exact(ROOM, with.scale);
        Widths {
            least: beside + words.least,
            ideal: beside + words.ideal,
        }
    }

    pub fn height(&self, glyph: Glyph, with: &Measuring<'_>, width: f32) -> f32 {
        let beside = glyph.beside(with.scale) + exact(ROOM, with.scale);
        self.words
            .extent(with, width - beside)
            .height
            .max(exact(glyph.height, with.scale))
            + exact(ROOM, with.scale)
    }

    /// Where the glyph is drawn in `rect`: at its start, in the middle of its height, on whole pixels.
    pub fn glyph(&self, glyph: Glyph, with: &Paint<'_, '_>, rect: Rect) -> Rect {
        let scale = with.painter.scale();
        let (width, height) = (exact(glyph.width, scale), exact(glyph.height, scale));
        let placed = with.flow.place(Rect::new(0.0, 0.0, width, height), rect.w);
        let top = middle(rect.h, height, scale);
        placed.moved(rect.x, rect.y + top)
    }

    /// Draws the words: in ink, and muted once it is off and looks it. That changes at once, as in the C# window.
    pub fn write(&self, glyph: Glyph, with: &Paint<'_, '_>, rect: Rect) {
        let beside = glyph.beside(with.painter.scale());
        let room = Rect::new(beside, 0.0, rect.w - beside, rect.h);
        let ink = if self.touch.looks_ready(with.clock) {
            Token::Ink
        } else {
            Token::Muted
        };
        let room = with.flow.place(room, rect.w).moved(rect.x, rect.y);
        self.words.draw_toggle(with, room, with.skin.colour(ink));
    }
}

/// `x` along a box `width` wide, counted from the side it is read from, for something `wide` wide.
pub(super) fn from_start(flow: Flow, width: f32, x: f32, wide: f32) -> f32 {
    match flow {
        Flow::LeftToRight => x,
        Flow::RightToLeft => width - x - wide,
    }
}
