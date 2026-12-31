//! The caption buttons as the C# window has them (SoftChrome.cs `ChromeHost.Place` and `CaptionButton`): where they stand
//! in the first card, what their body is filled with in each state, and their glyphs. What `car-ui` adds is the body's
//! own inset shadow (`Skin::body`, where [`Face::well`] says so), the glide from one face to the next, the tooltip and the
//! accessible name; colours come from its theme.

use super::{Button, Look};
use crate::ui::dpi::Dpi;
use crate::ui::edge::rim::Shape;
use crate::ui::painter::{Painter, Stroke};
use crate::ui::{Colour, Drawing, Drawn, Geometry, Outline, Piece, Pixels, Point, Rect, to_dips};

/// The brand's `caption_*` values, in DIPs; a test holds them to it.
pub const WIDTH: f32 = 34.0;
pub const HEIGHT: f32 = 26.0;
pub const GAP: f32 = 4.0;
/// In from the card's top, and from its end.
pub const INSET: (f32, f32) = (10.0, 10.0);
/// A glyph's box, the corner of its squares and its stroke.
const GLYPH: f32 = 10.0;
const GLYPH_CORNER: f32 = 2.0;
const STROKE: f32 = 1.3;

/// Where `shown` stand in `card` (device pixels), named in reading order: from the left minimise, maximise, close, and in
/// a mirrored window the other way about, at the card's left.
pub fn places(shown: &[Button], card: Pixels, mirrored: bool, dpi: Dpi) -> Vec<(Button, Pixels)> {
    let [w, h, gap, top, end] = [WIDTH, HEIGHT, GAP, INSET.0, INSET.1].map(|each| dpi.pixels(each));
    shown
        .iter()
        .enumerate()
        .map(|(at, button)| {
            let from_end = end + (shown.len() - 1 - at) as i32 * (w + gap);
            let x = if mirrored {
                card.x + from_end
            } else {
                card.x + card.w - from_end - w
            };
            (*button, Pixels::new(x, card.y + top, w, h))
        })
        .collect()
}

/// The theme's colours a button is drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Tints {
    /// The glyph at rest; over a day's scene, whatever stands out there.
    pub muted: Colour,
    pub ink: Colour,
    pub inset: Colour,
    pub line: Colour,
    pub danger: Colour,
    pub on_accent: Colour,
    /// High Contrast is on, and these are the person's own.
    pub contrast: Option<Contrast>,
}

#[derive(Clone, Copy, Debug)]
pub struct Contrast {
    pub text: Colour,
    pub grey: Colour,
    pub highlight: Colour,
    pub highlight_text: Colour,
}

/// What a button is painted with: nothing but its glyph at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub fill: Colour,
    pub line: Colour,
    pub ink: Colour,
    /// The body is pressed into the card, as a tab's is; its shadow comes once a glide is half way.
    pub well: bool,
}

impl Face {
    /// `on` is false for what the window does not offer.
    pub fn of(button: Button, look: Look, on: bool, tints: &Tints) -> Face {
        let bare = |ink| Face {
            fill: tints.inset.at(0.0),
            line: tints.inset.at(0.0),
            ink,
            well: false,
        };
        let body = |fill, line, ink| Face {
            fill,
            line,
            ink,
            well: false,
        };
        let muted = tints.contrast.map_or(tints.muted, |own| own.text);
        if !on {
            return bare(tints.contrast.map_or(muted.at(0.43), |own| own.grey));
        }
        if look == Look::Rest {
            return bare(muted);
        }
        if let Some(own) = tints.contrast {
            return body(own.highlight, own.highlight, own.highlight_text);
        }
        let down = look == Look::Down;
        if button == Button::Close {
            let red = if down {
                mix(tints.danger, tints.ink, 0.15)
            } else {
                tints.danger
            };
            return body(red, red, tints.on_accent);
        }
        Face {
            well: true,
            ..body(
                tints.inset,
                if down { tints.line } else { tints.inset },
                tints.ink,
            )
        }
    }
}

fn mix(from: Colour, to: Colour, amount: f64) -> Colour {
    let part = |from: u8, to: u8| {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * amount).round_ties_even() as u8
    };
    Colour::rgb(part(from.r, to.r), part(from.g, to.g), part(from.b, to.b))
}

/// A button's glyph at one place, made once for as long as it stands there.
pub struct Glyph {
    lines: Vec<Geometry>,
    stroke: Stroke,
}

impl Glyph {
    /// `restores`: the maximise button of a maximised window, two squares. `shape` rounds the squares as it does all else.
    pub fn new(
        drawing: &Drawing,
        button: Button,
        restores: bool,
        at: Pixels,
        dpi: Dpi,
        shape: &dyn Shape,
    ) -> Drawn<Glyph> {
        Self::scaled(drawing, button, restores, at, dpi, shape, 1.)
    }
    pub fn scaled(
        drawing: &Drawing,
        button: Button,
        restores: bool,
        at: Pixels,
        dpi: Dpi,
        shape: &dyn Shape,
        factor: f32,
    ) -> Drawn<Glyph> {
        let lines = outlines(button, restores, at, dpi, shape, factor)
            .iter()
            .map(|outline| drawing.geometry(outline))
            .collect::<Drawn<_>>()?;
        Ok(Glyph {
            lines,
            // Never under a device pixel.
            stroke: Stroke {
                width: (STROKE * factor).max(1.0 / dpi.scale()),
                round: true,
            },
        })
    }

    pub fn draw(&self, painter: &Painter<'_>, ink: Colour) {
        for line in &self.lines {
            painter.stroke_shape(line, ink, self.stroke);
        }
    }
}

fn outlines(
    button: Button,
    restores: bool,
    at: Pixels,
    dpi: Dpi,
    shape: &dyn Shape,
    factor: f32,
) -> Vec<Outline> {
    let scale = dpi.scale();
    // The box is centred on a whole pixel.
    let from = |start: i32, length: i32| {
        let room = f64::from(length) - f64::from(GLYPH * factor) * f64::from(scale);
        to_dips(start + (room / 2.0).round_ties_even() as i32, scale)
    };
    let (left, top) = (from(at.x, at.w), from(at.y, at.h));
    let point = |x: f32, y: f32| Point::new(left + x * factor, top + y * factor);
    let line = |from: (f32, f32), to: (f32, f32)| Outline {
        start: point(from.0, from.1),
        pieces: vec![Piece::Line(point(to.0, to.1))],
        closed: false,
    };
    let square = |y: f32, side: f32| {
        let at = point(0.65, y);
        shape.outline(
            Rect::new(at.x, at.y, side * factor, side * factor),
            GLYPH_CORNER * factor,
        )
    };
    match button {
        Button::Minimise => vec![line((0.5, 5.5), (9.5, 5.5))],
        Button::Close => vec![line((1.0, 1.0), (9.0, 9.0)), line((9.0, 1.0), (1.0, 9.0))],
        Button::Maximise if !restores => vec![square(0.65, 8.7)],
        // The square behind is what shows of it above and to the right of the front one.
        Button::Maximise => {
            let c = GLYPH_CORNER;
            let arc = |x: f32, y: f32| Piece::Arc {
                to: point(x, y),
                radius: c * factor,
                large: false,
            };
            let behind = Outline {
                start: point(2.35, 2.35),
                pieces: vec![
                    Piece::Line(point(2.35, 0.65 + c)),
                    arc(2.35 + c, 0.65),
                    Piece::Line(point(9.35 - c, 0.65)),
                    arc(9.35, 0.65 + c),
                    Piece::Line(point(9.35, 7.65 - c)),
                    arc(9.35 - c, 7.65),
                    Piece::Line(point(7.65, 7.65)),
                ],
                closed: false,
            };
            vec![square(2.35, 7.0), behind]
        }
    }
}

#[cfg(test)]
mod tests;
