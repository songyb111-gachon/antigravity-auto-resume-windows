//! The same brand shapes on the dashboard and the layered surfaces.
mod hidden;
use crate::{
    audit::contrast,
    clock::{Clock, Motion, Pace},
    paint::{Skin, shape::outline},
    theme::{Day, Theme, Token},
    tree::Paint,
};
use car_brand::days::{
    DAY_LOOKS, SCENE_FROM_TOP, SCENE_HEIGHT, SCENE_WIDTH, SPECK_BAND, Shape, WIDE, element_at,
    scene_frame, speck_elements, speck_frame,
};
use car_platform::ui::{
    Colour, Drawn, Outline, Piece, Point, Rect,
    painter::{Bitmap, Ground, Painter, Stroke},
    png::Picture,
};
pub use hidden::{Burst, damage, paint, start};
pub(crate) use hidden::{Layer, stop};

pub fn colour(hex: &str) -> Colour {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or_default();
    Colour::rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}
// Soft.WithAlpha and Soft.Mix use Math.Round's ties-to-even rule.
fn with_alpha(ink: Colour, opacity: f64) -> Colour {
    Colour {
        a: (opacity.clamp(0., 1.) * 255.).round_ties_even() as u8,
        ..ink
    }
}

fn piece(
    c: &Skin,
    p: &Painter<'_>,
    shape: &Shape,
    unit: f32,
    sight: Rect,
    surface: bool,
    at: impl Fn(f32, f32) -> Point,
) {
    let n = |i: usize| shape.numbers[i].f() as f32;
    let base = colour(&shape.colour);
    let ink = if surface {
        base.at(shape.opacity.f())
    } else {
        with_alpha(base, shape.opacity.f())
    };
    let centre = at(n(0), n(1));
    let radius = n(2) * unit;
    let (rx, ry) = match shape.kind.as_str() {
        "circle" | "glow" => (radius, radius),
        "ellipse" | "round" => (radius, n(3) * unit),
        "poly" => {
            if shape
                .numbers
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| at(pair[0].f() as f32, pair[1].f() as f32))
                .fold([true; 4], |[a, b, c, d], q| {
                    [
                        a && q.x < sight.x,
                        b && q.x > sight.end_x(),
                        c && q.y < sight.y,
                        d && q.y > sight.end_y(),
                    ]
                })
                .contains(&true)
            {
                return;
            }
            (0., 0.)
        }
        _ => (0., 0.),
    };
    if rx > 0.
        && sight
            .meet(&Rect::new(centre.x - rx, centre.y - ry, 2. * rx, 2. * ry))
            .is_empty()
    {
        return;
    }
    #[cfg(test)]
    if matches!(shape.kind.as_str(), "circle" | "ellipse" | "round" | "poly") {
        tests::FILLED.set(tests::FILLED.get() + 1);
    }
    let fill = |o: Outline| match c.drawing().geometry(&o) {
        Ok(g) => p.fill_shape(&g, ink),
        Err(e) => p.fail(e),
    };
    match shape.kind.as_str() {
        "circle" => p.fill_circle(centre, radius, ink),
        "ring" => p.stroke_circle(centre, radius, ink, n(3) * unit),
        "round" => {
            let left = centre.x.min(at(n(0) + n(2), n(1)).x);
            let r = Rect::new(left, centre.y, radius, n(3) * unit);
            if n(4) > 0. {
                fill(outline(
                    r,
                    n(4) * unit,
                    if surface { 0. } else { c.theme().smoothing() },
                ))
            } else {
                p.fill(r, ink)
            }
        }
        "ellipse" => {
            let point = |i: i32| {
                let a = i as f32 * std::f32::consts::TAU / 48.;
                Point::new(
                    centre.x + radius * a.cos(),
                    centre.y + n(3) * unit * a.sin(),
                )
            };
            fill(Outline {
                start: point(0),
                pieces: (1..48).map(|i| Piece::Line(point(i))).collect(),
                closed: true,
            })
        }
        "glow" => {
            // SoftDays.Light: whole to its share of the radius, then the three falls to nothing.
            let whole = n(3);
            let stop =
                |t: f32, share: f64| (whole + (1. - whole) * t, base.at(shape.opacity.f() * share));
            let falls = [
                stop(0., 1.),
                stop(0.3, 0.55),
                stop(0.65, 0.16),
                stop(1., 0.),
            ];
            let whole = [(0., falls[0].1)];
            p.light(centre, radius, &[&whole[..], &falls[..]].concat());
        }
        "poly" | "stroke" => {
            let closed = shape.kind == "poly";
            let start = usize::from(!closed);
            let path = Outline {
                start: at(n(start), n(start + 1)),
                pieces: (start + 2..shape.numbers.len())
                    .step_by(2)
                    .map(|i| Piece::Line(at(n(i), n(i + 1))))
                    .collect(),
                closed,
            };
            if closed {
                fill(path)
            } else {
                match c.drawing().geometry(&path) {
                    Ok(g) => p.stroke_shape(
                        &g,
                        ink,
                        Stroke {
                            width: n(0) * unit,
                            round: !surface,
                        },
                    ),
                    Err(e) => p.fail(e),
                }
            }
        }
        _ => {}
    }
}

/// Physical coordinates in DIPs. The outer end follows the reading direction.
#[derive(Clone, Copy, Debug)]
pub struct Scene {
    pub band: Rect,
    pub unit: f32,
    pub keep: f32,
    pub shown: bool,
    pub rtl: bool,
    pub fade: [f32; 2],
    pub ground: Colour,
    pub surface: bool,
}
impl Scene {
    pub fn draw(&self, paint: &Paint<'_, '_>, look: &str, ms: f64, r: Rect, radius: f32) {
        let Self { band, unit, .. } = *self;
        if !(unit > 0. && unit.is_finite()) || band.is_empty() || DAY_LOOKS.find(look).is_none() {
            return;
        }
        self.render(paint, &Frame::new(look, ms, self.shown), r, radius, band);
    }
    pub fn render(&self, paint: &Paint<'_, '_>, frame: &Frame, r: Rect, radius: f32, sight: Rect) {
        let p = paint.painter;
        let s = p.scale();
        let Self {
            band,
            unit,
            rtl: flipped,
            ..
        } = *self;
        let sight = sight.meet(&band);
        if sight.is_empty() || unit <= 0. {
            return;
        }
        let sight = sight.grown(2. / s);
        let clip =
            match paint
                .skin
                .drawing()
                .geometry(&outline(r, radius, paint.skin.theme().smoothing()))
            {
                Ok(v) => v,
                Err(e) => return p.fail(e),
            };
        p.within(&clip, |p| {
            p.clipped(band, |p| {
                p.fill(band, frame.ground);
                let band_width = SPECK_BAND.f() as f32 * unit;

                let mut offset = 0.;
                while offset < band.w && offset + band_width > offset {
                    for v in &frame.specks {
                        piece(paint.skin, p, v, unit, sight, self.surface, |x, y| {
                            Point::new(
                                if flipped {
                                    band.x
                                        + offset
                                        + if self.surface {
                                            x * unit
                                        } else {
                                            band_width - x * unit
                                        }
                                } else {
                                    band.end_x() - offset - band_width + x * unit
                                },
                                band.y + y * unit,
                            )
                        })
                    }
                    offset += band_width
                }
                if self.shown {
                    let top = if frame.top {
                        band.y
                    } else {
                        band.end_y() - SCENE_HEIGHT.f() as f32 * unit
                    };
                    for v in &frame.scene {
                        piece(paint.skin, p, v, unit, sight, self.surface, |x, y| {
                            let dx = self.keep + (SCENE_WIDTH.f() as f32 - x) * unit;
                            Point::new(
                                if flipped {
                                    band.x + dx
                                } else {
                                    band.end_x() - dx
                                },
                                top + y * unit,
                            )
                        })
                    }
                }
                let [solid, clear] = self.fade;
                let inner = if flipped { band.end_x() } else { band.x };
                p.fill(
                    Rect::new(inner.min(solid), band.y, (solid - inner).abs(), band.h),
                    self.ground,
                );
                let steps = ((clear - solid).abs() * s).round() as i32;
                let left = clear.min(solid);
                let first = ((sight.x - left) * s).floor().max(0.) as i32;
                let end = ((sight.end_x() - left) * s).ceil() as i32;
                for i in first..steps.min(end) {
                    let alpha = (f64::from(i) + 0.5) / f64::from(steps);
                    p.fill(
                        Rect::new(clear.min(solid) + i as f32 / s, band.y, 1. / s, band.h),
                        self.ground.at(if flipped { alpha } else { 1. - alpha }),
                    );
                }
            })
        })
    }

    /// SoftChrome.UnderGlyph. Render only the part under this button,
    /// with the same frame and outer corners as the band itself.
    pub fn sample(
        &self,
        paint: &Paint<'_, '_>,
        frame: &Frame,
        card: Rect,
        radius: f32,
        rect: Rect,
    ) -> Drawn<Picture> {
        let scale = paint.painter.scale();
        let at = paint.painter.pixels(rect);
        let width = at.w.max(1) as u32;
        let height = at.h.max(1) as u32;
        let mut bitmap = Bitmap::new(paint.skin.drawing(), width, height, scale, Ground::Opaque)?;
        bitmap.draw(|p| {
            p.clear(self.ground);
            p.moved(Point::new(-rect.x, -rect.y), |painter| {
                self.render(&Paint { painter, ..*paint }, frame, card, radius, rect);
            });
        })?;
        Ok(Picture {
            width,
            height,
            bytes: bitmap.pixels()?,
        })
    }
}
/// Geometry is evaluated just once per instant, even across several tiles and captions.
pub struct Frame {
    ground: Colour,
    top: bool,
    specks: Vec<Shape>,
    scene: Vec<Shape>,
}
impl Frame {
    fn new(look: &str, ms: f64, shown: bool) -> Self {
        Self {
            ground: colour(DAY_LOOKS.at(look).list()[2].s()),
            top: SCENE_FROM_TOP.list().iter().any(|d| d.s() == look),
            specks: speck_frame(look, ms, None).unwrap_or_default(),
            scene: if shown {
                scene_frame(look, ms).unwrap_or_default()
            } else {
                Vec::new()
            },
        }
    }
    pub fn window(day: Day, ms: f64, shown: bool) -> Self {
        Self::new(day.name(), ms, shown)
    }
}

/// An active scene asks for the next breath. The shell polls held
/// motion on its existing one-second tick.
pub fn moment(clock: &Clock) -> f64 {
    if clock.motion() == Motion::All {
        clock.ask(Pace::Breath)
    }
    clock.ambient().as_secs_f64() * 1000.
}

pub(crate) fn tinted(theme: &Theme) -> Colour {
    let canvas = theme.colour(Token::Canvas);
    let Some(day) = theme.day().filter(|_| !theme.accent_bar()) else {
        return canvas;
    };
    let ground = colour(DAY_LOOKS.at(day.name()).list()[2].s());
    let limits = [Token::Ink, Token::Muted, Token::Accent].map(|t| {
        let ink = theme.colour(t);
        (ink, contrast(ink, canvas).unwrap_or_default().min(4.5))
    });
    let mut share = WIDE.at("ground_tint").f();
    while share > 0. {
        let channel = |x: u8, y: u8| {
            (f64::from(x) + (f64::from(y) - f64::from(x)) * share).round_ties_even() as u8
        };
        let next = Colour::rgb(
            channel(canvas.r, ground.r),
            channel(canvas.g, ground.g),
            channel(canvas.b, ground.b),
        );
        if limits
            .iter()
            .all(|&(ink, min)| contrast(ink, next).is_some_and(|v| v >= min))
        {
            return next;
        }
        share -= 0.005;
    }
    canvas
}

/// DayGround.Faint, anchored to the window even on a partial repaint.
/// The static stripes belong to the header. Twinkles set their own
/// opacity in element_at, just as they do in DayArt.At.
pub struct GroundSpecks(Vec<Shape>);
impl GroundSpecks {
    pub fn new(day: Day) -> Self {
        Self(
            speck_elements(day.name())
                .unwrap_or_default()
                .iter()
                .filter(|v| !v.motion.is_empty())
                .filter_map(|v| {
                    let mut e = v.clone();
                    e.opacity = car_brand::data::Num::F(e.opacity.f() * 0.45);
                    element_at(&e, 0.).ok()
                })
                .collect(),
        )
    }
    pub fn paint(&self, p: &Paint<'_, '_>, area: Rect) {
        if area.is_empty() {
            return;
        }
        let u = 1.2;
        let (wide, tall) = (SPECK_BAND.f() as f32 * u, SCENE_HEIGHT.f() as f32 * u);
        let sight = area.grown(2. / p.painter.scale());
        let reach = area.grown(8. * u);
        p.painter.clipped(area, |painter| {
            for row in
                (reach.y / tall).floor().max(0.) as i32..=(reach.end_y() / tall).floor() as i32
            {
                let half = (row % 2) as f32 / 2.;
                for col in (reach.x / wide).floor().max(0.) as i32
                    ..=(reach.end_x() / wide).floor() as i32 + row % 2
                {
                    let x0 = (col as f32 - half) * wide;
                    let y0 = row as f32 * tall;
                    for v in &self.0 {
                        piece(p.skin, painter, v, u, sight, false, |x, y| {
                            Point::new(x0 + x * u, y0 + y * u)
                        })
                    }
                }
            }
        })
    }
}

/// Reuse the taskbar rasterizer, including the minimum size for the mark.
/// A failed replacement leaves the old date current so it can be retried.
#[derive(Default)]
pub(crate) struct Icons(Option<Day>);
impl Icons {
    pub(crate) fn follow(
        &mut self,
        name: Option<&str>,
        dress: impl FnOnce(Option<&'static str>) -> Option<()>,
    ) -> Option<()> {
        let day = Day::ALL.into_iter().find(|day| Some(day.name()) == name);
        if day != self.0 {
            dress(day.map(|d| d.name()))?;
            self.0 = day;
        }
        Some(())
    }
}

#[cfg(test)]
mod tests;
