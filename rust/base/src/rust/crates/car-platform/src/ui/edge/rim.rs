//! The window's edge as pixels: how much of each its own corner covers, the region of those that are wholly its own,
//! and the picture its companion lays round them (SoftWindowShape.cs `WindowShape`). Pure: no window and no Windows.
//!
//! The outline is the caller's, the same one its painter fills ([`crate::ui::Outline`]), so the edge and what is drawn
//! inside it cannot disagree about where the corner runs.

use std::rc::Rc;

use crate::ui::frame::Bounds;
use crate::ui::{Colour, Outline, Piece, Pixels, Point, Rect};

/// The shadow in px at 100 %: how far it reaches past the edge, how much lower than the window it lies, and the light it
/// takes at its darkest.
pub const REACH: f64 = 14.0;
pub const DROP: f64 = 6.0;
pub const PEAK: f64 = 0.17;

/// Points across a pixel's side, and down it, that are counted where the outline passes through it.
const SAMPLES: usize = 16;

/// The shape every box of the design has, in pixels: car-ui's `paint::shape` over car-brand's. Kept as the C# window
/// asks it (the maintainer, 2026-12-23: what is seen stays as it is), so its picture and this one are the same bytes.
pub trait Shape {
    /// A box with corners of `radius`, as the painter fills it.
    fn outline(&self, rect: Rect, radius: f32) -> Outline;
    /// How far (`x`, `y`) from the middle of a box, `half` of whose sides are given, lies outside it; less than nought
    /// inside. car-brand's `shape::distance`.
    fn distance(&self, at: (f64, f64), half: (f64, f64), radius: f64) -> f64;
}

/// What an edge is drawn with.
#[derive(Clone)]
pub struct Look {
    pub shape: Rc<dyn Shape>,
    /// The corner's radius in DIPs.
    pub radius: f32,
    /// What the window's own ground is, under its edge.
    pub ground: Colour,
    /// The hairline.
    pub line: Colour,
    /// The shadow's colour: the ink in light, the theme's all but black in dark.
    pub shade: Colour,
}

/// What of the edge the companion paints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// The hairline, the smooth edge and the shadow: the window is cut off hard, by a region.
    Edge,
    /// The shadow alone: the window's own pixels are smooth already.
    Shade,
}

fn whole(length: f64, scale: f64) -> i32 {
    (length * scale).round_ties_even() as i32
}

/// The top left corner as a line from the top edge down to the left one: the other three are its mirror images.
struct Curve {
    /// Down from the top, each with how far in the outline is there; from (reach, 0) to (0, reach).
    points: Vec<(f64, f64)>,
}

impl Curve {
    /// Of a box `side` large; `pushed` pixels in from its corner.
    fn new(look: &Look, side: f64, radius: f64, pushed: f64) -> Curve {
        let outline = look
            .shape
            .outline(Rect::new(0.0, 0.0, side as f32, side as f32), radius as f32);
        let mut points: Vec<(f64, f64)> = flat(&outline)
            .into_iter()
            .filter(|(x, y)| *x <= side / 2.0 && *y <= side / 2.0)
            .map(|(x, y)| (x.max(0.0) + pushed, y.max(0.0) + pushed))
            .collect();
        points.sort_by(|a, b| a.1.total_cmp(&b.1).then(b.0.total_cmp(&a.0)));
        points.dedup();
        Curve { points }
    }

    /// How far along each edge the corner reaches.
    fn reach(&self) -> f64 {
        self.points.first().map_or(0.0, |point| point.0)
    }

    /// Where the shape begins in the row `y`; None above it.
    fn left(&self, y: f64) -> Option<f64> {
        let first = self.points.first()?;
        if y < first.1 {
            return None;
        }
        let next = self.points.partition_point(|point| point.1 <= y);
        let from = self.points[next - 1];
        Some(match self.points.get(next) {
            Some(to) => from.0 + (to.0 - from.0) * (y - from.1) / (to.1 - from.1),
            None => from.0,
        })
    }

    /// How much of each pixel of the corner's square the shape covers, row by row.
    fn tile(&self, side: usize) -> Vec<f64> {
        let part = |of: usize| (of as f64 + 0.5) / SAMPLES as f64;
        let mut tile = vec![0.0; side * side];
        for (y, row) in tile.chunks_exact_mut(side.max(1)).enumerate() {
            for down in 0..SAMPLES {
                let Some(left) = self.left(y as f64 + part(down)) else {
                    continue;
                };
                for (x, covered) in row.iter_mut().enumerate() {
                    let inside = (0..SAMPLES).filter(|across| x as f64 + part(*across) >= left);
                    *covered += inside.count() as f64;
                }
            }
            row.iter_mut()
                .for_each(|covered| *covered /= (SAMPLES * SAMPLES) as f64);
        }
        tile
    }
}

/// An outline as points close enough together that a line between two is the curve, to a hundred-thousandth of a pixel:
/// with 64 parts a point that lies on the outline fell to the other side of it, and the edge was not today's.
fn flat(outline: &Outline) -> Vec<(f64, f64)> {
    const PARTS: usize = 1024;
    let of = |point: Point| (f64::from(point.x), f64::from(point.y));
    let mut at = of(outline.start);
    let mut points = vec![at];
    for piece in &outline.pieces {
        match *piece {
            Piece::Line(to) => at = of(to),
            Piece::Bezier([one, two, to]) => {
                let (one, two, to) = (of(one), of(two), of(to));
                for part in 1..PARTS {
                    let t = part as f64 / PARTS as f64;
                    let s = 1.0 - t;
                    let mix = |a: f64, b: f64, c: f64, d: f64| {
                        s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
                    };
                    points.push((mix(at.0, one.0, two.0, to.0), mix(at.1, one.1, two.1, to.1)));
                }
                at = to;
            }
            Piece::Arc { to, radius, large } => {
                let (to, radius) = (of(to), f64::from(radius));
                let (dx, dy) = (to.0 - at.0, to.1 - at.1);
                let chord = dx.hypot(dy);
                if chord > 0.0 {
                    // Clockwise on the screen: the middle is to the right of the way there, or to its left for the
                    // longer way round.
                    let away = (radius * radius - chord * chord / 4.0).max(0.0).sqrt();
                    let away = if large { -away } else { away };
                    let middle = (
                        (at.0 + to.0) / 2.0 - dy / chord * away,
                        (at.1 + to.1) / 2.0 + dx / chord * away,
                    );
                    let from = (at.1 - middle.1).atan2(at.0 - middle.0);
                    let sweep = ((to.1 - middle.1).atan2(to.0 - middle.0) - from)
                        .rem_euclid(std::f64::consts::TAU);
                    for part in 1..PARTS {
                        let angle = from + sweep * part as f64 / PARTS as f64;
                        points.push((
                            middle.0 + radius * angle.cos(),
                            middle.1 + radius * angle.sin(),
                        ));
                    }
                }
                at = to;
            }
        }
        points.push(at);
    }
    points
}

/// The corner at one scale: the same at every size of the window that has room for four.
struct Corner {
    scale: f32,
    radius: f64,
    /// The box it was cut from: past twice the corner's reach a larger one changes nothing.
    side: i32,
    hair: i32,
    reach: i32,
    drop: i32,
    tile: i32,
    curve: Curve,
    outer: Vec<f64>,
    inner: Vec<f64>,
}

impl Corner {
    fn new(look: &Look, side: i32, scale: f32) -> Corner {
        let wide = f64::from(scale);
        let radius = f64::from(look.radius) * wide;
        let hair = hairline(scale);
        let (room, inset) = (f64::from(side), f64::from(hair));
        let curve = Curve::new(look, room, radius, 0.0);
        let within = Curve::new(
            look,
            (room - 2.0 * inset).max(0.0),
            (radius - inset).max(0.0),
            inset,
        );
        let tile = curve.reach().ceil() as i32 + hair + 1;
        Corner {
            scale,
            radius,
            side,
            hair,
            reach: whole(REACH, wide).max(1),
            drop: whole(DROP, wide),
            tile,
            outer: curve.tile(tile as usize),
            inner: within.tile(tile as usize),
            curve,
        }
    }
}

/// How thick the hairline round a window is: one whole pixel for each 100 %.
pub fn hairline(scale: f32) -> i32 {
    ((f64::from(scale) + 1e-6).floor() as i32).max(1)
}

/// How far the companion reaches past the window on every side.
pub fn margin(scale: f32) -> i32 {
    let scale = f64::from(scale);
    whole(REACH, scale).max(1) + whole(DROP, scale)
}

/// The corner kept from one size to the next, so that a window being dragged larger works out its size alone.
#[derive(Default)]
pub struct Corners(Option<Rc<Corner>>);

/// The largest box a corner is cut from: no radius of a design reaches half of it at any scale Windows has.
const ROOM: i32 = 1024;

impl Corners {
    /// The edge of a window of `size` at `scale`.
    pub fn rim(&mut self, look: &Look, size: (i32, i32), scale: f32) -> Rim {
        let side = size.0.min(size.1).clamp(0, ROOM);
        let kept = self.0.take().filter(|corner| {
            corner.scale == scale
                && (corner.side == side
                    || corner.side.min(side) as f64 >= 2.0 * corner.curve.reach())
        });
        let corner = kept.unwrap_or_else(|| Rc::new(Corner::new(look, side, scale)));
        self.0 = Some(corner.clone());
        Rim { size, corner }
    }

    /// The design changed, or the window is hidden.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

/// A window's edge at one size and scale. Its pixel (x, y) lies between x and x + 1.
#[derive(Clone)]
pub struct Rim {
    size: (i32, i32),
    corner: Rc<Corner>,
}

impl Rim {
    pub fn margin(&self) -> i32 {
        self.corner.reach + self.corner.drop
    }

    /// How far along each edge the cut-away corner reaches ([`super::super::frame::Grip::All`]).
    pub fn span(&self) -> i32 {
        self.corner.tile
    }

    /// Whether four corners have room; a window smaller than that has none of its own.
    pub fn fits(&self) -> bool {
        let room = 2 * (self.corner.tile + self.corner.drop) + 2;
        self.size.0 >= room && self.size.1 >= room && self.corner.curve.reach() > 0.0
    }

    /// The companion's size.
    pub fn companion(&self) -> (i32, i32) {
        (
            self.size.0 + 2 * self.margin(),
            self.size.1 + 2 * self.margin(),
        )
    }

    /// From the nearest corner, or None outside the window.
    fn folded(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let (w, h) = self.size;
        (x >= 0 && y >= 0 && x < w && y < h).then(|| (x.min(w - 1 - x), y.min(h - 1 - y)))
    }

    fn in_tile(&self, tile: &[f64], x: i32, y: i32) -> Option<f64> {
        let side = self.corner.tile;
        (x < side && y < side).then(|| tile[(y * side + x) as usize])
    }

    /// How much of the pixel the window's outline covers, 0 to 1.
    pub fn outer(&self, x: i32, y: i32) -> f64 {
        self.folded(x, y).map_or(0.0, |(x, y)| {
            self.in_tile(&self.corner.outer, x, y).unwrap_or(1.0)
        })
    }

    /// How much of it the outline a hairline further in covers.
    pub fn inner(&self, x: i32, y: i32) -> f64 {
        self.folded(x, y).map_or(0.0, |(x, y)| {
            self.in_tile(&self.corner.inner, x, y)
                .unwrap_or(if x.min(y) >= self.corner.hair {
                    1.0
                } else {
                    0.0
                })
        })
    }

    /// Whether the pixel is wholly the window's: inside its region. The hairline's are, so that the outermost pixel of a
    /// side is the window's own and resizes it.
    pub fn own(&self, x: i32, y: i32) -> bool {
        self.outer(x, y) >= 1.0
    }

    /// The light the shadow takes at the pixel: layers of the outline, moved down, each a little.
    pub fn shadow(&self, x: i32, y: i32, look: &Look) -> f64 {
        let corner = &self.corner;
        let half = (f64::from(self.size.0) / 2.0, f64::from(self.size.1) / 2.0);
        let at = (
            f64::from(x) + 0.5 - half.0,
            f64::from(y - corner.drop) + 0.5 - half.1,
        );
        let distance = look.shape.distance(at, half, corner.radius);
        let reach = f64::from(corner.reach);
        1.0 - (1.0 - PEAK / reach).powf((reach - distance).clamp(0.0, reach))
    }

    /// The companion's pixel at the window's (x, y), which may lie outside it: blue, green, red, alpha, premultiplied.
    pub fn pixel(&self, x: i32, y: i32, look: &Look, cover: Cover) -> [u8; 4] {
        let (outer, inner) = (self.outer(x, y), self.inner(x, y));
        let clear = match cover {
            Cover::Edge => inner >= 1.0,
            Cover::Shade => outer >= 1.0,
        };
        if clear {
            return [0; 4];
        }
        let shadow = if outer >= 1.0 {
            0.0
        } else {
            self.shadow(x, y, look)
        };
        let edge = outer - inner;
        // What is seen in the end is the window's colours at their covering, and behind the rest of the pixel the
        // desktop in shadow. Painted over a window that is smooth itself, that takes the whole shadow as the alpha and
        // gives the window back what it loses by it.
        let (alpha, own) = match cover {
            Cover::Edge => (outer + shadow * (1.0 - outer), 1.0),
            Cover::Shade => (shadow, shadow),
        };
        let top = byte(alpha * 255.0);
        let channel = |of: fn(&Colour) -> u8| {
            let [ground, line, shade] =
                [&look.ground, &look.line, &look.shade].map(|colour| f64::from(of(colour)));
            byte(own * (ground * inner + line * edge) + shade * shadow * (1.0 - outer)).min(top)
        };
        [
            channel(|colour| colour.b),
            channel(|colour| colour.g),
            channel(|colour| colour.r),
            top,
        ]
    }

    /// The window's region: a box for each run of rows that begin at the same pixel. The shape is convex, so a row is
    /// one span.
    pub fn region(&self) -> Vec<Pixels> {
        let (wide, high) = self.size;
        let first = |y: i32| (0..self.corner.tile.min(wide)).find(|x| self.own(*x, y));
        let mut boxes: Vec<Pixels> = Vec::new();
        for y in 0..high {
            let Some(left) = first(y) else { continue };
            match boxes.last_mut() {
                Some(last) if last.x == left && last.bottom() == y => last.h += 1,
                _ => boxes.push(Pixels::new(left, y, wide - 2 * left, 1)),
            }
        }
        boxes
    }

    /// The companion's picture into `bytes`, [`Rim::companion`] pixels of four bytes with no gap between rows. Only the
    /// corners are worked out: between them a row, or a column, is one pixel said again.
    pub fn compose(&self, look: &Look, cover: Cover, bytes: &mut [u8]) {
        let (wide, high) = self.companion();
        assert_eq!(
            bytes.len(),
            (wide * high * 4) as usize,
            "the picture's size"
        );
        let margin = self.margin();
        let zone = if self.fits() {
            // The shadow's corner lies lower than the window's.
            margin + self.corner.tile + self.corner.drop
        } else {
            wide.max(high)
        };
        let row_bytes = (wide * 4) as usize;
        let mut straight: Option<usize> = None;
        for y in 0..high {
            let start = y as usize * row_bytes;
            let between = y >= zone && y < high - zone;
            if let (true, Some(from)) = (between, straight) {
                bytes.copy_within(from..from + row_bytes, start);
                continue;
            }
            straight = between.then_some(start);
            let row = &mut bytes[start..start + row_bytes];
            let (left, right) = (zone.min(wide), (wide - zone).max(zone.min(wide)));
            let mut put = |x: i32, pixel: [u8; 4]| {
                row[(x * 4) as usize..(x * 4 + 4) as usize].copy_from_slice(&pixel);
            };
            // Left and right are mirror images, whatever is above and below.
            for x in 0..left {
                let pixel = self.pixel(x - margin, y - margin, look, cover);
                put(x, pixel);
                if right < wide {
                    put(wide - 1 - x, pixel);
                }
            }
            if right > left {
                let pixel = self.pixel(left - margin, y - margin, look, cover);
                (left..right).for_each(|x| put(x, pixel));
            }
        }
    }

    /// A picture of the window alone, cut as the screen shows it: `bytes` are its pixels, blue, green, red, alpha and
    /// not premultiplied. The smooth edge becomes alpha; there is no shadow.
    pub fn cut_still(&self, look: &Look, bytes: &mut [u8]) {
        for (at, pixel) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (at as i32 % self.size.0, at as i32 / self.size.0);
            let (outer, inner) = (self.outer(x, y), self.inner(x, y));
            pixel[3] = byte(outer * 255.0);
            if outer <= 0.0 {
                *pixel = [0; 4];
            } else if inner < 1.0 {
                for (channel, line) in pixel
                    .iter_mut()
                    .zip([look.line.b, look.line.g, look.line.r])
                {
                    let mixed = f64::from(*channel) * inner + f64::from(line) * (outer - inner);
                    *channel = byte(mixed / outer);
                }
            }
        }
    }
}

fn byte(value: f64) -> u8 {
    value.round_ties_even().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
pub(in crate::ui) mod tests;
