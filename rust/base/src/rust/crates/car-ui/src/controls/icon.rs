//! A caption button (SoftChrome.cs `CaptionButton`): a glyph with nothing round it until the pointer is there, then the
//! well a tab is pressed into; the one that closes is filled with the colour of danger. The keyboard never comes to
//! it, as it does not to Windows' own.

use car_brand::scale::CAPTION_STROKE;
use car_platform::ui::painter::Stroke;
use car_platform::ui::{Colour, Outline, Piece, Point, Rect};

use super::toggle::size;
use super::{
    Ability, Access, Action, Control, Input, Keys, Kind, Paints, Reply, Touch, Where, curve, exact,
};
use crate::clock::Clock;
use crate::layout::{Measuring, Widths};
use crate::paint::{Body, shape};
use crate::theme::{Appearance, Corner, Recipe, Theme, Token, mix};
use crate::tree::{Change, Paint, Widget};

/// How much of its colour the glyph of one that is off keeps.
const FAINT: f64 = 0.43;
/// How far the closing one goes to ink while it is held down.
const DEEPER: f64 = 0.15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Minimise,
    Maximise,
    Restore,
    Close,
}

/// It was pressed, and what it showed then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pressed(pub Glyph);

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    name: String,
    glyph: Glyph,
    touch: Touch,
}

impl Icon {
    /// `name` is Windows' own word for it.
    pub fn new(name: impl Into<String>, glyph: Glyph) -> Icon {
        Icon {
            name: name.into(),
            glyph,
            touch: Touch::new(Keys::None),
        }
    }

    /// Another glyph with its word: Maximise and Restore are one button.
    pub fn show(&mut self, name: &str, glyph: Glyph) -> Option<Change> {
        if self.glyph == glyph && self.name == name {
            return None;
        }
        name.clone_into(&mut self.name);
        self.glyph = glyph;
        Some(Change::Look)
    }

    /// At rest, under the pointer, held down and switched off. What has no body is that body, seen through.
    pub fn paints(&self, theme: &Theme) -> [Paints; 4] {
        let clear = |look: Paints, ink| Paints {
            fill: look.fill.at(0.0),
            edge: look.edge.at(0.0),
            ink,
        };
        let of = |fill, edge, ink| Paints::of(theme, fill, edge, ink);
        if let Appearance::Contrast(system) = theme.appearance() {
            let hot = of(Token::Accent, Token::Accent, Token::OnAccent);
            let rest = clear(hot, system.window_text);
            return [rest, hot, hot, clear(hot, system.grey_text)];
        }
        let muted = theme.colour(Token::Muted);
        let well = of(Token::Inset, Token::Inset, Token::Ink);
        let (hot, down) = if self.glyph == Glyph::Close {
            let red = theme.colour(Token::Danger);
            let ink = theme.colour(Token::OnAccent);
            let of = |fill| Paints {
                fill,
                edge: fill,
                ink,
            };
            (of(red), of(mix(red, theme.colour(Token::Ink), DEEPER)))
        } else {
            (well, of(Token::Inset, Token::Line, Token::Ink))
        };
        let rest = clear(hot, muted);
        [rest, hot, down, clear(well, muted.at(FAINT))]
    }

    /// The glyph in its box of ten, whose corner is at `at`.
    fn draw(&self, with: &Paint<'_, '_>, at: Point, ink: Colour) {
        let width = CAPTION_STROKE.f() as f32;
        let stroke = Stroke {
            width: width.max(1.0 / with.painter.scale()),
            round: true,
        };
        let to = |x: f32, y: f32| Point::new(at.x + x, at.y + y);
        let painter = with.painter;
        let corner = size("caption_glyph_corner");
        let draw = |outline: &Outline| {
            if let Some(shape) = curve(with, outline) {
                painter.stroke_shape(&shape, ink, stroke);
            }
        };
        let square = |x, y, side| {
            let at = to(x, y);
            shape::outline(Rect::new(at.x, at.y, side, side), corner, 0.0)
        };
        match self.glyph {
            Glyph::Minimise => painter.line(to(0.5, 5.5), to(9.5, 5.5), ink, stroke),
            Glyph::Close => {
                painter.line(to(1.0, 1.0), to(9.0, 9.0), ink, stroke);
                painter.line(to(9.0, 1.0), to(1.0, 9.0), ink, stroke);
            }
            Glyph::Maximise => draw(&square(0.65, 0.65, 8.7)),
            Glyph::Restore => {
                draw(&square(0.65, 2.35, 7.0));
                let (left, top, right, bottom) = (2.35, 0.65, 9.35, 7.65);
                let arc = |x, y| Piece::Arc {
                    to: to(x, y),
                    radius: corner,
                    large: false,
                };
                // What shows of the one behind, above and beside the one in front.
                draw(&Outline {
                    start: to(left, 2.35),
                    pieces: vec![
                        Piece::Line(to(left, top + corner)),
                        arc(left + corner, top),
                        Piece::Line(to(right - corner, top)),
                        arc(right, top + corner),
                        Piece::Line(to(right, bottom - corner)),
                        arc(right - corner, bottom),
                        Piece::Line(to(7.65, bottom)),
                    ],
                    closed: false,
                });
            }
        }
    }
}

impl Widget for Icon {
    fn name(&self) -> &str {
        &self.name
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let width = exact(size("caption_button_w"), with.scale);
        Widths {
            least: width,
            ideal: width,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        exact(size("caption_button_h"), with.scale)
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let theme = with.skin.theme();
        let looks = self.touch.looks(with.clock);
        let paints = Paints::between(self.paints(theme), looks);
        let press = self.touch.press();
        // The shadow inside cannot fade: it comes when the fill is half there.
        let well = self.glyph != Glyph::Close
            && self.touch.is_ready()
            && (press.over() || press.is_down())
            && looks.hot.max(looks.down) >= 0.5;
        with.skin.body(
            with.painter,
            rect,
            Body {
                corner: Corner::Small,
                fill: paints.fill,
                edge: paints.edge,
                depth: well.then_some(Recipe::Inset),
            },
        );
        let side = size("caption_glyph");
        let at = with.painter.snap(Point::new(
            rect.x + (rect.w - side) / 2.0,
            rect.y + (rect.h - side) / 2.0,
        ));
        self.draw(with, at, paints.ink);
    }
}

impl Control for Icon {
    type Event = Pressed;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Pressed> {
        let (felt, change) = self.touch.feel(at, input);
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(Pressed(self.glyph)),
            change,
        }
    }

    fn access(&self) -> Access<'_> {
        Access {
            tab_stop: false,
            ..Access::pressed(Kind::Button, &self.name, Action::Press, &self.touch)
        }
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn hand(&self) -> bool {
        false
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)
    }
}
