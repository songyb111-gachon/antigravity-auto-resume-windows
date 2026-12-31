//! The popup dot is 4.5 DIP. Recompose only its saved rectangle over the
//! premultiplied card, never its letters or the day scene, on a light tick.
use crate::{
    plan::Plan,
    wire::{get, number, text},
};
use car_brand::light::{self, GLOW, STATUS_DOT};
use car_platform::ui::{Colour, edge::layer::Picture};
use car_ui::{
    light::State,
    theme::{Theme, Token},
};
use std::time::Duration;

struct Dot {
    x: f64,
    y: f64,
    radius: f64,
}

fn over(pixel: &mut [u8], colour: Colour, opacity: f64) {
    let a = opacity.clamp(0., 1.);
    for (out, c) in pixel.iter_mut().zip([colour.b, colour.g, colour.r, 255]) {
        *out = (f64::from(c) * a + f64::from(*out) * (1. - a)).round() as u8
    }
}
fn falloff(stops: &[(f64, car_brand::data::Num)], at: f64) -> f64 {
    for pair in stops.windows(2) {
        let [(x, a), (y, b)] = [pair[0], pair[1]];
        if at <= y {
            return a.f() + (b.f() - a.f()) * (at - x) / (y - x);
        }
    }
    0.
}

pub struct Halo {
    dot: Dot,
    scale: f64,
    start: usize,
    stride: usize,
    base: Vec<u8>,
    state: State,
}
impl Halo {
    pub fn keep(plan: &Plan, picture: &mut Picture) -> Self {
        let item = &plan.items[1];
        let pos = |k| number(get(item, k)).unwrap_or_default();
        let scale = plan.scale;
        let dot = Dot {
            x: pos("cx"),
            y: pos("cy"),
            radius: STATUS_DOT.at("popup").f(),
        };
        let extent = pos("radius").max(pos("sweep_reach")) + 2. * scale + 2.;
        let start = (dot.y - extent).floor() as usize;
        let end = ((dot.y + extent).ceil() as usize).min(plan.size[1] as usize);
        let stride = plan.size[0] as usize * 4;
        let base = picture.bytes()[start * stride..end * stride].to_vec();
        Self {
            dot,
            scale,
            start,
            stride,
            base,
            state: State::named(text(item, "state")),
        }
    }
    pub fn draw(&self, picture: &mut Picture, theme: &Theme, since: Duration, held: bool) -> bool {
        let still = held || theme.is_contrast();
        let state = Some(self.state.name());
        let glow = light::glow(
            state,
            since.as_secs_f64() * 1000.,
            still,
            Some(theme.design().name()),
        )
        .ok()
        .flatten();
        self.frame(picture, theme, glow);
        light::glow_moves(state, still)
    }
    pub fn rows(&self) -> [i32; 2] {
        [
            self.start as i32,
            (self.start + self.base.len() / self.stride) as i32,
        ]
    }
    pub fn frame(&self, picture: &mut Picture, theme: &Theme, glow: Option<light::Glow>) {
        let colour = self.state.colour(theme);
        let stops = light::glow_stops(self.dot.radius);
        let (alpha, dim, reach) = if let Some(g) = glow.as_ref().filter(|_| !theme.is_contrast()) {
            (
                g.opacity,
                g.dim,
                light::glow_radius(self.dot.radius, g.spread),
            )
        } else {
            (0., 0., 1.)
        };
        let arc = glow.and_then(|g| g.arc).map(|start| start.f());
        let radius = self.dot.radius + GLOW.at("arc_gap").f();
        let sweep = GLOW.at("arc_sweep").f();
        let half = GLOW.at("arc_width").f() * 0.5;
        let (ink, a) = if theme.is_contrast() {
            (colour, 1.)
        } else {
            (theme.colour(Token::Active), GLOW.at("arc_alpha").f())
        };
        let start = self.start * self.stride;
        let band = &mut picture.bytes()[start..start + self.base.len()];
        band.copy_from_slice(&self.base);
        let margin = reach.max(radius + half) * self.scale + 1.;
        let x1 = (self.dot.x - margin) as usize;
        let x2 = ((self.dot.x + margin).ceil() as usize).min(self.stride / 4);
        for (i, row) in band.chunks_exact_mut(self.stride).enumerate() {
            let dy = ((self.start + i) as f64 + 0.5 - self.dot.y) / self.scale;
            for x in x1..x2 {
                let dx = (x as f64 + 0.5 - self.dot.x) / self.scale;
                let r = dx.hypot(dy);
                let pixel = &mut row[4 * x..4 * x + 4];
                if alpha > 0. && r < reach {
                    over(pixel, colour, alpha * falloff(&stops, r / reach))
                }
                let cover = |d: f64| (0.5 + d * self.scale).clamp(0., 1.);
                over(pixel, colour, cover(self.dot.radius - r) * (1. - dim));
                if let Some(from) = arc
                    && (r - radius).abs() <= half + 1. / self.scale
                {
                    let angle = (dy.atan2(dx).to_degrees() - from).rem_euclid(360.);
                    if angle <= sweep {
                        over(pixel, ink, a * cover(half - (r - radius).abs()))
                    }
                }
            }
        }
    }
}
#[test]
fn premultiplied_bgra_over_and_unlit_edge() {
    let mut p = [0, 0, 0, 0];
    over(&mut p, Colour::rgb(200, 100, 40), 0.5);
    assert_eq!(p, [20, 50, 100, 128]);
    let stops = light::glow_stops(4.5);
    assert!(falloff(&stops, 0.) > falloff(&stops, 0.8));
    assert_eq!(falloff(&stops, 1.), 0.);
}
