//! The outline every rounded thing is drawn with, and the same outline as a mask for its shadows (SoftShape.cs,
//! SurfaceShape.cs): Figma's corner smoothing, worked out by [`car_brand::shape`].

use car_brand::shape::{self, ORDER, Profile, Segment};
use car_platform::ui::{Outline, Piece, Point, Rect};

/// `rect` with corners of `radius`, smoothed by `smoothing` (0 to 1).
pub fn outline(rect: Rect, radius: f32, smoothing: f64) -> Outline {
    let [left, top] = [rect.x, rect.y].map(f64::from);
    let (right, bottom) = (left + f64::from(rect.w), top + f64::from(rect.h));
    let segments = shape::outline(
        [left, top, right, bottom],
        f64::from(radius),
        smoothing,
        &ORDER,
    );
    let point = |(x, y): (f64, f64)| Point::new(x as f32, y as f32);
    if segments.is_empty() {
        return Outline {
            start: point((left, top)),
            pieces: [(right, top), (right, bottom), (left, bottom)]
                .map(|at| Piece::Line(point(at)))
                .to_vec(),
            closed: true,
        };
    }
    let on_circle = |(x, y): (f64, f64), radius: f64, degrees: f64| {
        let angle = degrees.to_radians();
        (x + radius * angle.cos(), y + radius * angle.sin())
    };
    let mut pieces = Vec::with_capacity(segments.len() * 2);
    let mut start = None;
    let mut at = (f64::NAN, f64::NAN);
    for segment in &segments {
        let from = match *segment {
            Segment::Point(point) => point,
            Segment::Bezier([from, ..]) => from,
            Segment::Arc(centre, radius, from, _) => on_circle(centre, radius, from),
        };
        if start.is_none() {
            start = Some(from);
        } else if (from.0 - at.0).hypot(from.1 - at.1) > 1e-6 {
            pieces.push(Piece::Line(point(from)));
        }
        at = match *segment {
            Segment::Point(point) => point,
            Segment::Bezier([_, one, two, to]) => {
                pieces.push(Piece::Bezier([point(one), point(two), point(to)]));
                to
            }
            Segment::Arc(centre, radius, from, sweep) => {
                let to = on_circle(centre, radius, from + sweep);
                // Nothing is left of the arc in a corner smoothed whole.
                if sweep > 1e-6 {
                    pieces.push(Piece::Arc {
                        to: point(to),
                        radius: radius as f32,
                        large: sweep > 180.0,
                    });
                }
                to
            }
        };
    }
    Outline {
        start: point(start.unwrap_or((left, top))),
        pieces,
        closed: true,
    }
}

/// How far from the edge a pixel can still be cut by it.
const NEAR_SMOOTHED: f64 = 1.0;
const NEAR_CIRCULAR: f64 = 0.75;
/// A cut pixel is counted in this many rows and columns.
const SAMPLES: usize = 4;

/// A rounded box of whole device pixels, asked how much of a pixel it covers.
pub(crate) struct Mask {
    corner: Profile,
    half: (f64, f64),
    near: f64,
}

impl Mask {
    /// `width` by `height` pixels, with corners of `radius` pixels.
    pub fn new(width: usize, height: usize, radius: f64, smoothing: f64) -> Mask {
        let half = (width as f64 / 2.0, height as f64 / 2.0);
        let corner = shape::profile(radius, smoothing, half.0.min(half.1));
        let near = if shape::smoothed(&corner.corner) {
            NEAR_SMOOTHED
        } else {
            NEAR_CIRCULAR
        };
        Mask { corner, half, near }
    }

    /// The length of a corner along its sides, in pixels.
    pub fn corner_length(&self) -> f64 {
        self.corner.p
    }

    /// Signed distance from the edge of a point measured from the centre; inside is negative.
    /// [`car_brand::shape::distance`], with the corner's tables looked up once and not for every pixel.
    fn distance(&self, x: f64, y: f64) -> f64 {
        let p = self.corner.p;
        let (qx, qy) = (x.abs() - (self.half.0 - p), y.abs() - (self.half.1 - p));
        if qx > 0.0 && qy > 0.0 {
            let far = qx.hypot(qy);
            if !shape::smoothed(&self.corner.corner) {
                return far - p;
            }
            let steps = (self.corner.rho.len() - 1) as f64;
            let at = (qy / (qx + qy) * steps + 0.5) as usize;
            return (far - self.corner.rho[at]) * self.corner.lean[at];
        }
        qx.max(qy) - p
    }

    /// How much of the pixel in column `x` and row `y` of the box it covers, 0 to 1; 0 outside the box.
    pub fn coverage(&self, x: isize, y: isize) -> f64 {
        let (x, y) = (x as f64 - self.half.0, y as f64 - self.half.1);
        let distance = self.distance(x + 0.5, y + 0.5);
        if distance <= -self.near {
            return 1.0;
        }
        if distance >= self.near {
            return 0.0;
        }
        let mut inside = 0;
        for row in 0..SAMPLES {
            for column in 0..SAMPLES {
                let at = |step: usize| (step as f64 + 0.5) / SAMPLES as f64;
                let (px, py) = (x + at(column), y + at(row));
                if shape::inside_corner(
                    &self.corner,
                    self.half.0 - px.abs(),
                    self.half.1 - py.abs(),
                ) {
                    inside += 1;
                }
            }
        }
        f64::from(inside) / (SAMPLES * SAMPLES) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_masks_distance_is_the_brands() {
        for (radius, smoothing) in [
            (16.0, 0.6),
            (11.0, 0.6),
            (7.0, 0.0),
            (0.0, 0.0),
            (40.0, 0.6),
        ] {
            let mask = Mask::new(61, 43, radius, smoothing);
            for y in -30..30 {
                for x in -40..40 {
                    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.25);
                    let brand = shape::distance(x, y, 30.5, 21.5, radius, smoothing).unwrap();
                    assert!(
                        (mask.distance(x, y) - brand).abs() < 1e-9,
                        "{radius} {x} {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_mask_covers_what_its_outline_encloses() {
        for smoothing in [0.0, 0.6] {
            let mask = Mask::new(60, 40, 14.0, smoothing);
            let covered: f64 = (0..40)
                .flat_map(|y| (0..60).map(move |x| (x, y)))
                .map(|(x, y)| mask.coverage(x, y))
                .sum();
            let segments = shape::outline([0.0, 0.0, 60.0, 40.0], 14.0, smoothing, &ORDER);
            let points = shape::flatten(&segments, 64);
            let area = points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
                .sum::<f64>()
                / 2.0;
            assert!((covered - area.abs()).abs() < 1.0, "{covered} {area}");
        }
    }

    #[test]
    fn an_outline_is_closed_and_stays_in_its_box() {
        let rect = Rect::new(10.0, 20.0, 100.0, 34.0);
        for (radius, smoothing) in [
            (11.0, 0.6),
            (17.0, 0.6),
            (17.0, 0.0),
            (999.0, 1.0),
            (0.0, 0.6),
        ] {
            let made = outline(rect, radius, smoothing);
            assert!(made.closed);
            let ends = made.pieces.iter().map(|piece| match *piece {
                Piece::Line(to) | Piece::Bezier([_, _, to]) | Piece::Arc { to, .. } => to,
            });
            for at in ends.chain([made.start]) {
                assert!(
                    at.x >= 9.999 && at.x <= 110.001 && at.y >= 19.999 && at.y <= 54.001,
                    "{radius}: {at:?}"
                );
            }
        }
        assert_eq!(outline(rect, 0.0, 0.6).pieces.len(), 3, "a plain box");
        assert!(
            outline(rect, 11.0, 0.0)
                .pieces
                .iter()
                .all(|piece| !matches!(piece, Piece::Bezier(_))),
            "a corner that is not smoothed is its arc alone"
        );
    }
}
