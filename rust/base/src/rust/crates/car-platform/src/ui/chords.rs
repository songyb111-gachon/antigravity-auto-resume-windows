//! Curves as GDI+ draws them: what makes a corner of the Rust windows the C# window's.
//!
//! GDI+ cuts a curve into a few chords before it fills or strokes it, a quarter of a pixel off at the most, their ends
//! on sixteenths of a pixel; and it looks at the shape in 8 by 4 places of each pixel, from the pixel's own corner on.
//! So its corners are a little flatter than round and lie a hair further down and to the right than Direct2D's would.
//! [`Outline::chorded`] is the outline with GDI+'s own chords, moved by as much as leaves an edge on whole pixels
//! crisp. Found by comparing `GraphicsPath.Flatten` and `Graphics.FillPath` with it; the first is met exactly.

use super::{Outline, Piece, Point};

/// GDI+ halves its step while the curve's second difference is more than this: 6 x 0.25 of a pixel.
const TOLERANCE: f64 = 1.5;
/// Its points are 28.4 fixed numbers.
const FIXED: f64 = 16.0;
/// Direct2D looks at the middle of an eighth of a pixel, GDI+ at its corner. Under half an eighth, so that no point of
/// Direct2D's crosses an edge that is on a whole pixel.
const MOVED: f64 = 0.06;

type At = (f64, f64);

/// Forward differencing with a step that is halved and doubled as the curve bends, one coordinate of it.
#[derive(Clone, Copy)]
struct Basis {
    at: f64,
    first: f64,
    second: f64,
    third: f64,
}

impl Basis {
    fn new([a, b, c, d]: [f64; 4]) -> Basis {
        Basis {
            at: a,
            first: d - a,
            second: 6.0 * (b - c - c + d),
            third: 6.0 * (a - b - b + c),
        }
    }

    fn error(&self) -> f64 {
        self.second.abs().max(self.third.abs())
    }

    /// What the error would be with a step twice as long.
    fn doubled_error(&self) -> f64 {
        4.0 * self
            .third
            .abs()
            .max((self.second + self.second - self.third).abs())
    }

    fn halve(&mut self) {
        self.second = (self.second + self.third) / 8.0;
        self.first = (self.first - self.second) / 2.0;
        self.third /= 4.0;
    }

    fn double(&mut self) {
        self.first = 2.0 * self.first + self.second;
        self.third *= 4.0;
        self.second = self.second * 8.0 - self.third;
    }

    fn step(&mut self) {
        self.at += self.first;
        let second = self.second;
        self.first += second;
        self.second += second - self.third;
        self.third = second;
    }
}

/// The ends of the chords of a curve through `points`, in pixels, its own start left out.
fn chords(points: [At; 4], to: &mut impl FnMut(At)) {
    let mut x = Basis::new(points.map(|(x, _)| x));
    let mut y = Basis::new(points.map(|(_, y)| y));
    let mut steps = 1u32;
    loop {
        while x.error().max(y.error()) > TOLERANCE && steps < 1 << 16 {
            x.halve();
            y.halve();
            steps *= 2;
        }
        while steps & 1 == 0 && x.doubled_error().max(y.doubled_error()) <= TOLERANCE {
            x.double();
            y.double();
            steps /= 2;
        }
        steps -= 1;
        if steps == 0 {
            // Its very end, whatever the sums came to.
            to(points[3]);
            return;
        }
        x.step();
        y.step();
        to((x.at, y.at));
    }
}

/// The curves of the arc from `from` to `to` clockwise, a quarter turn each at the most, as `AddArc` keeps one.
fn arc(from: At, to: At, radius: f64, large: bool, mut curve: impl FnMut([At; 4])) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let apart = dx.hypot(dy);
    if apart == 0.0 || radius <= 0.0 {
        return;
    }
    let radius = radius.max(apart / 2.0);
    let away = (radius * radius - apart * apart / 4.0).max(0.0).sqrt() / apart;
    // Clockwise on a screen, the middle of a short arc is on the right of the way.
    let side = if large { away } else { -away };
    let middle = (
        (from.0 + to.0) / 2.0 + dy * side,
        (from.1 + to.1) / 2.0 - dx * side,
    );
    let start = (from.1 - middle.1).atan2(from.0 - middle.0);
    let end = (to.1 - middle.1).atan2(to.0 - middle.0);
    let sweep = (end - start).rem_euclid(std::f64::consts::TAU);
    let parts = (sweep / std::f64::consts::FRAC_PI_2 - 1e-6).ceil().max(1.0);
    let each = sweep / parts;
    let pull = 4.0 / 3.0 * (each / 4.0).tan() * radius;
    let at = |angle: f64| {
        let (sin, cos) = angle.sin_cos();
        let point = (middle.0 + radius * cos, middle.1 + radius * sin);
        (point, (-sin * pull, cos * pull))
    };
    for part in 0..parts as u32 {
        let (one, way) = at(start + each * f64::from(part));
        let (other, back) = at(start + each * f64::from(part + 1));
        curve([
            one,
            (one.0 + way.0, one.1 + way.1),
            (other.0 - back.0, other.1 - back.1),
            other,
        ]);
    }
}

impl Outline {
    /// This outline as GDI+ draws it on a screen of `scale`. Where it stands must be whole pixels, as every box is.
    pub fn chorded(&self, scale: f32) -> Outline {
        let scale = f64::from(scale);
        let pixels = |at: Point| (f64::from(at.x) * scale, f64::from(at.y) * scale);
        let dips = |(x, y): At| {
            let one = |at: f64| (((at * FIXED).round() / FIXED + MOVED) / scale) as f32;
            Point::new(one(x), one(y))
        };
        let mut here = pixels(self.start);
        let mut pieces = Vec::new();
        for piece in &self.pieces {
            let mut cut = |curve| chords(curve, &mut |at| pieces.push(Piece::Line(dips(at))));
            here = match *piece {
                Piece::Line(to) => {
                    pieces.push(Piece::Line(dips(pixels(to))));
                    pixels(to)
                }
                Piece::Bezier([one, two, to]) => {
                    cut([here, pixels(one), pixels(two), pixels(to)]);
                    pixels(to)
                }
                Piece::Arc { to, radius, large } => {
                    arc(here, pixels(to), f64::from(radius) * scale, large, &mut cut);
                    pixels(to)
                }
            };
        }
        Outline {
            start: dips(pixels(self.start)),
            pieces,
            closed: self.closed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quarter of a circle of `radius`, up from the left and over to the right.
    fn quarter(radius: f32, scale: f32) -> Vec<(f64, f64)> {
        let made = Outline {
            start: Point::new(0.0, radius),
            pieces: vec![Piece::Arc {
                to: Point::new(radius, 0.0),
                radius,
                large: false,
            }],
            closed: false,
        }
        .chorded(scale);
        let there = |at: f32| f64::from((f64::from(at) * f64::from(scale) - MOVED) as f32);
        made.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Line(to) => (there(to.x), there(to.y)),
                other => panic!("{other:?}"),
            })
            .map(|(x, y)| ((x * 1e4).round() / 1e4, (y * 1e4).round() / 1e4))
            .collect()
    }

    /// Read from `GraphicsPath.Flatten` of an `AddArc`, its corner taken off.
    #[test]
    fn the_chords_are_the_ones_gdi_plus_cuts() {
        let four = [
            (0.3125, 2.4375),
            (1.1875, 1.1875),
            (2.4375, 0.3125),
            (4.0, 0.0),
        ];
        assert_eq!(quarter(4.0, 1.0), four);
        assert_eq!(quarter(2.0, 2.0), four);
        assert_eq!(
            quarter(9.0, 1.0),
            [
                (0.1875, 7.1875),
                (0.6875, 5.5),
                (2.625, 2.625),
                (5.5, 0.6875),
                (7.1875, 0.1875),
                (9.0, 0.0)
            ]
        );
    }

    #[test]
    fn a_long_arc_goes_the_long_way_round() {
        let round = Outline {
            start: Point::new(0.0, 10.0),
            pieces: vec![Piece::Arc {
                to: Point::new(10.0, 20.0),
                radius: 10.0,
                large: true,
            }],
            closed: false,
        }
        .chorded(1.0);
        let top = round.pieces.iter().map(|piece| match piece {
            Piece::Line(to) => to.y,
            other => panic!("{other:?}"),
        });
        assert!(top.fold(20.0f32, f32::min) < 0.5);
    }
}
