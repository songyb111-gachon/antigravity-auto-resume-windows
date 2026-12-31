//! A button (SoftTheme.cs `SoftButton`, SettingsPage.cs `MakeButton`): raised on its card, filled with the accent when
//! it is the page's one primary action, or named in the colour of danger when what it does cannot be taken back.
//!
//! One that is off looks the same whatever it is, so the accent never marks a dead control.

use car_brand::checkbox::LAYOUT;
use car_platform::ui::Rect;
use car_platform::ui::text::Align;

use super::{
    Ability, Access, Action, Control, Input, Keys, Kind, LIFT, OWN, Paints, Reply, Touch, Where,
    exact, ring,
    words::{Margin, Words},
};
use crate::clock::Clock;
use crate::layout::{Measuring, Widths};
use crate::paint::Body;
use crate::theme::{Corner, Recipe, Role, Theme, Token};
use crate::tree::{Change, Paint, Widget};

/// The narrowest a button stands: a short word's button is this wide.
pub const LEAST_WIDTH: f32 = 112.0;

/// What a button is to its page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weight {
    #[default]
    Plain,
    /// The one thing the page is for.
    Primary,
    /// It takes something away for good.
    Danger,
}

/// It was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed;

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    words: Words,
    /// What a screen reader says after them (AccessibleDescription).
    help: String,
    weight: Weight,
    touch: Touch,
}

fn pad() -> (f32, f32) {
    let pad = LAYOUT.at("button_pad").list();
    (pad[0].f() as f32, pad[1].f() as f32)
}

impl Button {
    pub fn new(text: impl Into<String>, weight: Weight) -> Button {
        Button {
            words: Words::new(text, Role::Button, Align::Centre, Margin::Kept),
            help: String::new(),
            weight,
            touch: Touch::new(Keys::Button),
        }
    }

    /// Whose it is, where its words are the same as another's: `View logs...`.
    pub fn describe(&mut self, help: impl Into<String>) {
        self.help = help.into()
    }

    pub fn set_weight(&mut self, weight: Weight) -> Option<Change> {
        (self.weight != weight).then(|| {
            self.weight = weight;
            Change::Look
        })
    }
    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        self.words.set(text)
    }

    /// At rest, under the pointer, held down and switched off.
    pub fn paints(&self, theme: &Theme) -> [Paints; 4] {
        let of = |fill, edge, ink| Paints::of(theme, fill, edge, ink);
        let off = of(Token::Surface, Token::Line, Token::Muted);
        let filled = |accent| of(accent, accent, Token::OnAccent);
        let raised = |fill| {
            let ink = match self.weight {
                Weight::Danger => Token::Danger,
                _ => Token::Ink,
            };
            of(fill, Token::Line, ink)
        };
        match self.weight {
            Weight::Primary => [
                filled(Token::Accent),
                filled(Token::AccentHover),
                filled(Token::AccentPressed),
                off,
            ],
            _ => [
                raised(Token::Raised),
                raised(Token::Surface),
                raised(Token::Inset),
                off,
            ],
        }
    }

    /// The shadow it has now: it stands on the card, lies in it while it is held, and is flat when it is off. That
    /// changes at once; only colours glide.
    fn depth(&self, clock: &Clock) -> Option<Recipe> {
        let recipe = if self.touch.press().is_down() {
            Recipe::Inset
        } else {
            Recipe::Control
        };
        self.touch.looks_ready(clock).then_some(recipe)
    }
}

impl Widget for Button {
    fn name(&self) -> &str {
        self.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let across = 2.0 * exact(pad().1, with.scale) + OWN / with.scale;
        let least = exact(LEAST_WIDTH, with.scale);
        let words = self.words.widths(with);
        // GetPreferredSize measures a single line. The wrapping allowance in
        // Words::widths must not add another device pixel to that line.
        let ideal = (self.words.line(with, Role::Button).width + across).max(least);
        Widths {
            least: (words.least + across).max(least).min(ideal),
            ideal,
        }
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        let (down, across) = pad();
        let words = self.words.extent(with, width - 2.0 * across).height;
        (words + 2.0 * down).max(exact(LAYOUT.at("button_height").f() as f32, with.scale))
    }

    fn overhang(&self) -> f32 {
        LIFT
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let looks = self.touch.looks(with.clock);
        let paints = Paints::between(self.paints(with.skin.theme()), looks);
        with.skin.body(
            with.painter,
            rect,
            Body {
                corner: Corner::Control,
                fill: paints.fill,
                edge: paints.edge,
                depth: self.depth(with.clock),
            },
        );
        ring(with, &self.touch, rect, Corner::Control);
        let across = pad().1;
        let inner = Rect::new(rect.x + across, rect.y, rect.w - 2.0 * across, rect.h);
        self.words.draw(with, inner, paints.ink);
    }
}

impl Control for Button {
    type Event = Pressed;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Pressed> {
        let (felt, change) = self.touch.feel(at, input);
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(Pressed),
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            help: &self.help,
            ..Access::pressed(Kind::Button, self.words.text(), Action::Press, &self.touch)
        }
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}
