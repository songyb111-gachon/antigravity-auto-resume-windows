//! The shadows of the soft design (SoftDepth.cs): the brand's recipes as CSS draws them, a blur of B being a Gaussian
//! of B / 2, laid round a box from one small picture of its corners.
//!
//! A shadow along the straight part of a side is the same all the way, so a picture is made of a box just large
//! enough for its corners not to feel each other, and stretched ([`Stamp`]). A box shorter than that has a picture of
//! its own length. The pictures are bytes and are kept here, by all they depend on, up to [`KEPT`]; a target makes its
//! own bitmaps of them. [`Depth::forget`] drops them when the window is hidden or its look changes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use car_brand::elevation::Shadow;
use car_brand::pyfmt::erfc;
use car_platform::ui::painter::{Painter, Stamp};
use car_platform::ui::{Colour, Pixels};

use super::shape::Mask;
use crate::theme::{Recipe, Theme, Token};

/// How many pictures are kept; past it the half not used for the longest goes.
pub const KEPT: usize = 128;

/// Where the shadow falls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Side {
    /// Round the box, under it.
    Out,
    /// In the box, along its edges.
    In,
}

/// Which shadows of a look are drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cast {
    pub recipe: Recipe,
    pub side: Side,
    /// Whether those that lighten the top and the left are drawn; a scroll bar's pill has none.
    pub lights: bool,
}

/// All a picture depends on. Lengths are device pixels; those that are not whole are kept to the step they are drawn
/// in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    side: Side,
    colour: Colour,
    /// In 1/65536.
    alpha: u32,
    /// In 1/1024 of a pixel.
    sigma: u32,
    /// In [`EIGHTHS`] of a pixel.
    offset: (i32, i32),
    /// In 1/1024 of a pixel.
    radius: u32,
    smoothing: u32,
    size: (usize, usize),
}

/// The part of a pixel a shadow's offset is kept to.
const EIGHTHS: f64 = 8.0;
const FINE: f64 = 1024.0;

struct Kept {
    stamp: Rc<Stamp>,
    used: u64,
}

#[derive(Default)]
struct Shelf {
    stamps: HashMap<Key, Kept>,
    asked: u64,
}

#[derive(Default)]
pub(crate) struct Depth {
    shelf: RefCell<Shelf>,
}

/// How far a blur of `sigma` pixels is seen: 3 sigma, past which it is under a four-hundredth.
fn spread(sigma: f64) -> usize {
    (3.0 * sigma - 1e-9).ceil().max(0.0) as usize
}

/// The weights of a Gaussian over whole pixels, moved by `shift` (0 to 1) of one. The first is that of the pixel
/// `spread` before.
fn kernel(sigma: f64, shift: f64) -> Vec<f64> {
    if sigma <= 0.0 {
        return vec![1.0 - shift, shift];
    }
    let reach = spread(sigma) as isize;
    let below = |x: f64| 0.5 * erfc(-x / (sigma * std::f64::consts::SQRT_2));
    let mut weights: Vec<f64> = (-reach..=reach + 1)
        .map(|at| {
            let x = at as f64 - shift;
            below(x + 0.5) - below(x - 0.5)
        })
        .collect();
    let whole: f64 = weights.iter().sum();
    weights.iter_mut().for_each(|weight| *weight /= whole);
    weights
}

/// `box_size` pixels of a mask blurred by `sigma` and moved by `offset`, as the values of `out` pixels that start at
/// `from` (each way) from the box's own corner. Nothing is outside the box.
fn blurred(
    mask: &Mask,
    box_size: (usize, usize),
    sigma: f64,
    offset: (f64, f64),
    from: isize,
    out: (usize, usize),
) -> Vec<f64> {
    let (wide, high) = box_size;
    let whole = (offset.0.floor(), offset.1.floor());
    let across = kernel(sigma, offset.0 - whole.0);
    let down = kernel(sigma, offset.1 - whole.1);
    let reach = if sigma <= 0.0 {
        0
    } else {
        spread(sigma) as isize
    };
    let source: Vec<f64> = (0..high)
        .flat_map(|y| (0..wide).map(move |x| (x, y)))
        .map(|(x, y)| mask.coverage(x as isize, y as isize))
        .collect();
    // Across first: each row of the box as the columns of the answer.
    let mut rows = vec![0.0; out.0 * high];
    for y in 0..high {
        let row = &source[y * wide..(y + 1) * wide];
        for x in 0..out.0 {
            let at = from + x as isize - whole.0 as isize + reach;
            rows[y * out.0 + x] = across
                .iter()
                .enumerate()
                .filter_map(|(k, weight)| {
                    let column = usize::try_from(at - k as isize).ok()?;
                    row.get(column).map(|value| value * weight)
                })
                .sum();
        }
    }
    let mut answer = vec![0.0; out.0 * out.1];
    for y in 0..out.1 {
        let at = from + y as isize - whole.1 as isize + reach;
        let line = &mut answer[y * out.0..(y + 1) * out.0];
        for (k, weight) in down.iter().enumerate() {
            let Some(row) = usize::try_from(at - k as isize)
                .ok()
                .filter(|row| *row < high)
            else {
                continue;
            };
            let from = &rows[row * out.0..(row + 1) * out.0];
            for (to, value) in line.iter_mut().zip(from) {
                *to += value * weight;
            }
        }
    }
    answer
}

/// One pixel of `colour` at `alpha`, premultiplied, as Direct2D keeps it.
fn pixel(colour: Colour, alpha: f64) -> [u8; 4] {
    let a = (255.0 * alpha).round().clamp(0.0, 255.0) as u32;
    let of = |channel: u8| ((u32::from(channel) * a + 127) / 255) as u8;
    [of(colour.b), of(colour.g), of(colour.r), a as u8]
}

/// How far, in whole pixels, a shadow reaches past where it would lie straight under its box's edge.
fn reach(key: &Key) -> usize {
    let far = key.offset.0.abs().max(key.offset.1.abs());
    spread(f64::from(key.sigma) / FINE) + (f64::from(far) / EIGHTHS).ceil() as usize + 1
}

/// How much larger than its box a picture is on each side.
fn pad(key: &Key) -> usize {
    match key.side {
        Side::Out => reach(key),
        Side::In => 0,
    }
}

/// The picture a key names. For [`Side::Out`] it is larger than the box by [`pad`] on every side.
fn made(key: &Key) -> Option<Stamp> {
    let (wide, high) = key.size;
    let sigma = f64::from(key.sigma) / FINE;
    let offset = (
        f64::from(key.offset.0) / EIGHTHS,
        f64::from(key.offset.1) / EIGHTHS,
    );
    let mask = Mask::new(
        wide,
        high,
        f64::from(key.radius) / FINE,
        f64::from(key.smoothing) / FINE,
    );
    let pad = pad(key);
    let out = (wide + 2 * pad, high + 2 * pad);
    let values = blurred(&mask, key.size, sigma, offset, -(pad as isize), out);
    let alpha = f64::from(key.alpha) / 65536.0;
    let mut pixels = Vec::with_capacity(out.0 * out.1 * 4);
    for y in 0..out.1 {
        for x in 0..out.0 {
            let (column, row) = (x as isize - pad as isize, y as isize - pad as isize);
            let value = values[y * out.0 + x];
            let value = match key.side {
                // Nothing of it is seen under the middle of a box that is filled, and nothing is drawn there. Two
                // pixels in, the box covers whatever its own soft edge leaves.
                Side::Out if deep(&mask, column, row) => 0.0,
                Side::Out => value,
                Side::In => (1.0 - value) * mask.coverage(column, row),
            };
            pixels.extend_from_slice(&pixel(key.colour, alpha * value));
        }
    }
    let middle = |length: usize| {
        let first = (length - 1) / 2;
        (first as u32, (length - 1 - first) as u32)
    };
    Stamp::new(
        out.0 as u32,
        out.1 as u32,
        pixels,
        middle(out.0),
        middle(out.1),
    )
}

/// Whether a pixel and all within two of it are wholly in the box.
fn deep(mask: &Mask, x: isize, y: isize) -> bool {
    [(-2, -2), (2, -2), (-2, 2), (2, 2)]
        .into_iter()
        .all(|(dx, dy)| mask.coverage(x + dx, y + dy) >= 1.0)
}

/// A shadow whose extent and ink come from the notification surface.
pub struct Floating {
    pub shift: (f64, f64),
    pub blur: f64,
    pub colour: Colour,
    pub alpha: f64,
}
impl super::Skin {
    /// A floating surface already has its own outer shadow.
    pub fn inner_edge(
        &self,
        painter: &Painter<'_>,
        rect: car_platform::ui::Rect,
        corner: crate::theme::Corner,
        recipe: Recipe,
    ) {
        self.shadows(
            painter,
            rect,
            corner,
            Cast {
                recipe,
                side: Side::In,
                lights: true,
            },
        )
    }
    /// Reuse the normal corner cache and Gaussian on a floating surface.
    /// The bounds and radius are pixels. The recipe lengths are DIPs.
    pub fn floating(&self, painter: &Painter<'_>, bounds: Pixels, radius: f64, shadow: Floating) {
        let scale = f64::from(painter.scale());
        let offset = |v: f64| (v * scale * EIGHTHS).round() as i32;
        let key = Key {
            side: Side::Out,
            colour: shadow.colour,
            alpha: (shadow.alpha * 65536.).round() as u32,
            sigma: (shadow.blur * scale * FINE / 2.).round() as u32,
            offset: (offset(shadow.shift.0), offset(shadow.shift.1)),
            radius: (radius * FINE).round() as u32,
            smoothing: (self.theme().smoothing() * FINE).round() as u32,
            size: (0, 0),
        };
        if let Some(stamp) = self.depth.stamp(key, (bounds.w, bounds.h)) {
            let p = pad(&key) as i32;
            painter.stamp(
                &stamp,
                Pixels::new(
                    bounds.x - p,
                    bounds.y - p,
                    bounds.w + 2 * p,
                    bounds.h + 2 * p,
                ),
            )
        }
    }
}
impl Depth {
    fn stamp(&self, mut key: Key, size: (i32, i32)) -> Option<Rc<Stamp>> {
        let (wide, high) = (usize::try_from(size.0).ok()?, usize::try_from(size.1).ok()?);
        if wide == 0 || high == 0 {
            return None;
        }
        let corner = Mask::new(
            wide,
            high,
            f64::from(key.radius) / FINE,
            f64::from(key.smoothing) / FINE,
        )
        .corner_length();
        // Past its corner and the shadow's reach, a side is the same all the way: one pixel of it is enough.
        let canonical = 2 * (corner.ceil() as usize + reach(&key)) + 1;
        key.size = (wide.min(canonical), high.min(canonical));
        let shelf = &mut *self.shelf.borrow_mut();
        shelf.asked += 1;
        if let Some(kept) = shelf.stamps.get_mut(&key) {
            kept.used = shelf.asked;
            return Some(kept.stamp.clone());
        }
        let stamp = Rc::new(made(&key)?);
        if shelf.stamps.len() >= KEPT {
            let mut used: Vec<u64> = shelf.stamps.values().map(|kept| kept.used).collect();
            used.sort_unstable();
            let middle = used[used.len() / 2];
            shelf.stamps.retain(|_, kept| kept.used > middle);
        }
        shelf.stamps.insert(
            key,
            Kept {
                stamp: stamp.clone(),
                used: shelf.asked,
            },
        );
        Some(stamp)
    }

    /// Draws what `cast` names round, or in, `bounds` with corners of `radius` device pixels; the last shadow of a
    /// recipe lies lowest.
    pub fn draw(
        &self,
        painter: &Painter<'_>,
        theme: &Theme,
        cast: Cast,
        bounds: Pixels,
        radius: f64,
    ) {
        let Cast {
            recipe,
            side,
            lights,
        } = cast;
        let falls = |shadow: &&Shadow| shadow.inset == (side == Side::In);
        let scale = f64::from(painter.scale());
        for shadow in theme.shadows(recipe).iter().rev().filter(falls) {
            let (dx, dy) = (shadow.dx.f() * scale, shadow.dy.f() * scale);
            if !lights && (dx < 0.0 || dy < 0.0) {
                continue;
            }
            let sigma = shadow.blur.f() * scale / 2.0;
            let key = Key {
                side,
                colour: theme.colour(if shadow.token == "shadow_light" {
                    Token::ShadowLight
                } else {
                    Token::ShadowDark
                }),
                alpha: (shadow.alpha.f() * 65536.0).round() as u32,
                sigma: (sigma * FINE).round() as u32,
                offset: ((dx * EIGHTHS).round() as i32, (dy * EIGHTHS).round() as i32),
                radius: (radius * FINE).round() as u32,
                smoothing: (theme.smoothing() * FINE).round() as u32,
                size: (0, 0),
            };
            let Some(stamp) = self.stamp(key, (bounds.w, bounds.h)) else {
                continue;
            };
            let pad = pad(&key) as i32;
            painter.stamp(
                &stamp,
                Pixels::new(
                    bounds.x - pad,
                    bounds.y - pad,
                    bounds.w + 2 * pad,
                    bounds.h + 2 * pad,
                ),
            );
        }
    }

    pub fn forget(&self) {
        *self.shelf.borrow_mut() = Shelf::default();
    }

    pub fn kept(&self) -> usize {
        self.shelf.borrow().stamps.len()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod squircle;
