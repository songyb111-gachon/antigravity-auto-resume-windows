//! A check box (SoftFields.cs `SoftCheck` with `Box`): which of a list's items apply. Empty it is a well, checked the
//! accent with a tick that is drawn along its stroke; the colours are car-brand's `check_box`.

use car_brand::checkbox::{check_box, check_box_system, check_mark};
use car_platform::ui::painter::Stroke;
use car_platform::ui::{Colour, Outline, Piece, Point, Rect};

use super::toggle::{Glyph, Toggle, Turned, size};
use super::{
    Ability, Access, Action, Control, Input, Kind, RING, Reply, Touch, Value, Where, curve, read,
    ring, system,
};
use crate::clock::Clock;
use crate::layout::{Measuring, Widths};
use crate::paint::Body;
use crate::theme::{Appearance, Corner, Recipe, Theme, Token, hairline};
use crate::tree::{Change, Paint, Widget};

/// How much of the next colour lies over the box under the pointer, and over an empty one held down.
const WARM: f64 = 0.8;
const HELD_EMPTY: f64 = 0.25;

#[derive(Clone, Debug, PartialEq)]
pub struct Check(Toggle);

/// How a box is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub fill: Colour,
    pub edge: Colour,
    pub mark: Option<Colour>,
    pub well: bool,
}

/// car-brand's box in this look.
pub fn look(theme: &Theme, on: bool, usable: bool) -> Look {
    let name = match theme.appearance() {
        Appearance::Contrast(colours) => {
            let (fill, edge, mark) = check_box_system(on, usable);
            return Look {
                fill: system(&colours, fill),
                edge: system(&colours, edge),
                mark: mark.map(|mark| system(&colours, mark)),
                well: false,
            };
        }
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    };
    let design = Some(theme.design().name());
    let made = check_box(on, usable, Some(name), design).expect("a theme and a design it has");
    Look {
        fill: read(made.fill),
        edge: read(made.edge),
        mark: made.mark.map(read),
        well: made.well,
    }
}

/// The tick's line in a box whose corner is `at`, as far along it as `length` (0 to 1).
pub fn tick(at: Point, length: f64) -> Vec<Point> {
    let line: Vec<Point> = check_mark(1.0, f64::from(at.x), f64::from(at.y))
        .iter()
        .map(|(x, y)| Point::new(*x as f32, *y as f32))
        .collect();
    if length >= 1.0 {
        return line;
    }
    let long = |two: &[Point]| (two[1].x - two[0].x).hypot(two[1].y - two[0].y);
    let whole: f32 = line.windows(2).map(long).sum();
    let mut left = whole * length.max(0.0) as f32;
    let mut drawn = vec![line[0]];
    for two in line.windows(2) {
        let part = (left / long(two)).min(1.0);
        if part > 0.0 {
            drawn.push(Point::new(
                two[0].x + (two[1].x - two[0].x) * part,
                two[0].y + (two[1].y - two[0].y) * part,
            ));
        }
        left -= long(two);
    }
    drawn
}

/// Draws the tick in a box at `at`: its ends flat, its corner sharp.
pub(super) fn mark(with: &Paint<'_, '_>, at: Point, length: f64, colour: Colour) {
    let line = tick(at, length);
    if line.len() < 2 {
        return;
    }
    let outline = Outline {
        start: line[0],
        pieces: line[1..].iter().map(|to| Piece::Line(*to)).collect(),
        closed: false,
    };
    if let Some(shape) = curve(with, &outline) {
        let stroke = Stroke::plain(size("check_stroke"));
        with.painter.stroke_shape(&shape, colour, stroke);
    }
}

impl Check {
    pub fn new(text: impl Into<String>, on: bool) -> Check {
        Check(Toggle::new(text.into(), on))
    }

    pub fn is_on(&self) -> bool {
        self.0.on
    }

    /// Checks it or not: it was asked for and is so now.
    pub fn set_on(&mut self, clock: &Clock, on: bool) -> Option<Change> {
        self.0.set_on(clock, on)
    }

    pub fn set_text(&mut self, text: &str) -> Option<Change> {
        self.0.words.set(text)
    }

    fn glyph() -> Glyph {
        Glyph {
            width: size("check_size"),
            height: size("check_size"),
            gap: size("check_gap"),
        }
    }

    /// The box, `turned` of the way to checked: the empty one with the checked one over it.
    fn body(with: &Paint<'_, '_>, face: Rect, turned: f64, usable: bool) {
        let draw = |on: bool| {
            let look = look(with.skin.theme(), on, usable);
            let body = Body {
                corner: Corner::Check,
                fill: look.fill,
                edge: look.edge,
                depth: look.well.then_some(Recipe::Inset),
            };
            with.skin.body(with.painter, face, body);
        };
        if turned < 1.0 {
            draw(false);
        }
        if turned >= 1.0 {
            draw(true);
        } else if turned > 0.0 {
            with.painter.faded(turned as f32, |_| draw(true));
        }
    }

    fn draw(&self, with: &Paint<'_, '_>, face: Rect) {
        let theme = with.skin.theme();
        let looks = self.0.touch.looks(with.clock);
        let turned = f64::from(self.0.turn.value(with.clock));
        if looks.live < 1.0 {
            Check::body(with, face, turned, false);
        }
        if looks.live >= 1.0 {
            Check::body(with, face, turned, true);
            if !theme.is_contrast() {
                let (warm, held, most) = if turned >= 0.5 {
                    (Token::AccentHover, Token::AccentPressed, 1.0)
                } else {
                    (Token::Surface, Token::Accent, HELD_EMPTY)
                };
                // Over the body and under the tick, inside the line.
                let inside = face.grown(-hairline(with.painter.scale()));
                for (token, amount) in [(warm, looks.hot * WARM), (held, looks.down * most)] {
                    let colour = theme.colour(token).at(amount);
                    with.skin.fill(with.painter, inside, Corner::Check, colour);
                }
            }
        } else if looks.live > 0.0 {
            with.painter.faded(looks.live as f32, |_| {
                Check::body(with, face, turned, true);
            });
        }
        if let Some(colour) = look(theme, true, looks.live >= 0.5).mark {
            mark(with, face.at(), turned, colour);
        }
    }
}

impl Widget for Check {
    fn name(&self) -> &str {
        self.0.words.text()
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        self.0.widths(Check::glyph(), with)
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        self.0.height(Check::glyph(), with, width)
    }

    fn overhang(&self) -> f32 {
        RING
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let glyph = Check::glyph();
        let face = self.0.glyph(glyph, with, rect);
        self.draw(with, face);
        ring(with, &self.0.touch, face, Corner::Check);
        self.0.write(glyph, with, rect);
    }
}

impl Control for Check {
    type Event = Turned;

    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Turned> {
        self.0.handle(at, input)
    }

    fn access(&self) -> Access<'_> {
        Access {
            value: Value::On(self.0.on),
            ..Access::pressed(
                Kind::CheckBox,
                self.0.words.text(),
                Action::Toggle,
                &self.0.touch,
            )
        }
    }

    fn touch(&self) -> &Touch {
        &self.0.touch
    }

    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.0.set_ability(clock, ability)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_is_drawn_along_its_stroke() {
        let at = Point::new(0.0, 0.0);
        assert_eq!(tick(at, 0.0).len(), 1);
        let whole = tick(at, 1.0);
        let ends: Vec<_> = whole.iter().map(|point| (point.x, point.y)).collect();
        assert_eq!(ends, [(4.5, 8.75), (7.5, 11.75), (13.5, 5.75)]);
        // Its first side is a third of it.
        let start = tick(at, 0.2);
        assert_eq!(start.len(), 2);
        assert!(start[1].x > 4.5 && start[1].x < 7.5 && start[1].y > 8.75);
        let half = tick(at, 0.5);
        assert_eq!(half.len(), 3);
        assert!(half[2].x > 7.5 && half[2].x < 13.5);
    }
}
