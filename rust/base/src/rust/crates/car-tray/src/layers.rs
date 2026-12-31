//! Compose the shadow and body into one click-through-at-the-edges HWND.
//! Keep the last shadow depth, not an HWND (or a provider) for each depth.
use crate::{paint::Canvas, plan::*, scene};
use car_platform::ui::{Drawn, Pixels, edge::layer::Picture};
use car_surface::notice_card as card;
use car_ui::{
    clock::Clock,
    paint::depth::Floating,
    theme::{Appearance, Corner},
};

pub fn shadows(canvas: &Canvas) -> Vec<card::FloatShadow> {
    let theme = canvas.skin.theme();
    if theme.is_contrast() {
        return vec![];
    }
    let name = if matches!(theme.appearance(), Appearance::Dark) {
        "dark"
    } else {
        "light"
    };
    card::float_shadows(Some(name), Some(theme.design().name())).unwrap_or_default()
}

pub fn shade(
    canvas: &Canvas,
    p: &car_ui::tree::Paint<'_, '_>,
    bounds: Pixels,
    shadows: &[card::FloatShadow],
) {
    let scale = p.painter.scale();
    let radius = p.skin.theme().radius(Corner::Card, bounds.h as f32 / scale) * scale;
    for s in shadows.iter().rev() {
        canvas.skin.floating(
            p.painter,
            bounds,
            radius.into(),
            Floating {
                shift: (s.dx.f(), s.dy.f()),
                blur: s.blur.f(),
                alpha: s.alpha.f(),
                colour: scene::colour(&s.colour),
            },
        )
    }
}
pub struct Layers {
    pub body: Picture,
    pub joined: Picture,
    pub pad: i32,
    shadows: Vec<card::FloatShadow>,
    base: Vec<u8>,
    level: i64,
}
impl Layers {
    pub fn new(canvas: &Canvas, plan: &Plan, body: Picture) -> Drawn<Self> {
        let shadows = shadows(canvas);
        let pad = if shadows.is_empty() {
            0
        } else {
            card::shadow_margin(&shadows, plan.scale) as i32
        };
        let [w, h] = plan.size;
        let joined = Picture::new((w + 2 * pad, h + 2 * pad))?;
        Ok(Self {
            body,
            joined,
            pad,
            shadows,
            base: vec![],
            level: -1,
        })
    }
    pub fn split(&mut self, scale: f64) -> Drawn<(Picture, Picture)> {
        let (w, h) = self.body.size();
        let (width, height) = self.joined.size();
        let mut shadow = Picture::new((width, height))?;
        let mut body = Picture::new((w, h))?;
        if self.base.is_empty() {
            return Ok((body, shadow));
        }
        // Asked for once: every asking waits for what GDI still has to draw.
        let under = shadow.bytes();
        under.copy_from_slice(&self.base);
        let scale = (scale * 10000.).round_ties_even() / 10000.;
        let src = self.body.bytes();
        let pad = self.pad as usize;
        for (y, line) in body.bytes().chunks_exact_mut(w as usize * 4).enumerate() {
            line.fill(0);
            let row = &src[y * line.len()..(y + 1) * line.len()];
            if scale >= 0.9999 {
                line.copy_from_slice(row)
            } else {
                scaled(line, src, scale, y, w as usize, h as usize)
            }
            let start = ((y + pad) * width as usize + pad) * 4;
            for (i, pix) in row.as_chunks::<4>().0.iter().enumerate() {
                if pix[3] == 255 {
                    under[start + 4 * i..start + 4 * i + 4].fill(0)
                }
            }
        }
        Ok((body, shadow))
    }
    pub fn compose(
        &mut self,
        canvas: &Canvas,
        clock: &Clock,
        plan: &Plan,
        frame: card::Frame,
    ) -> Drawn<()> {
        let level = card::depth_level(frame.depth);
        let (w, h) = self.body.size();
        let (width, height) = self.joined.size();
        if level != self.level {
            let depth = level as f64 / (card::DEPTH_LEVELS - 1) as f64;
            let shadows = card::shadow_at(&self.shadows, depth);
            let bounds = Pixels::new(self.pad, self.pad, w, h);
            let outer = Plan {
                size: [width, height],
                card: edges(bounds),
                scale: plan.scale,
                rtl: false,
                targets: vec![],
                items: vec![],
            };
            let mut shadow = canvas.paint(&outer, clock, |p| shade(canvas, p, bounds, &shadows))?;
            self.base = shadow.bytes().to_vec();
            self.level = level;
        }
        let pixels = self.joined.bytes();
        pixels.copy_from_slice(&self.base);
        let body = self.body.bytes();
        let scale = (frame.scale * 10000.).round_ties_even() / 10000.;
        let w = w as usize;
        let h = h as usize;
        let pad = self.pad as usize;
        let stride = width as usize;
        for y in 0..h {
            let i = ((y + pad) * stride + pad) * 4;
            let out = &mut pixels[i..i + w * 4];
            let src = &body[y * w * 4..(y + 1) * w * 4];
            if scale >= 0.9999 {
                // The centre of a card is opaque. Only the rounded corners need blending.
                let edge = ((32. * plan.scale).ceil() as usize).min(w / 2);
                if (edge..h.saturating_sub(edge)).contains(&y) {
                    out.copy_from_slice(src);
                    continue;
                }
                out[4 * edge..4 * (w - edge)].copy_from_slice(&src[4 * edge..4 * (w - edge)]);
                for x in (0..edge).chain(w - edge..w) {
                    over(&mut out[4 * x..], &src[4 * x..])
                }
            } else {
                scaled(out, body, scale, y, w, h);
            }
        }
        Ok(())
    }
}
fn over(out: &mut [u8], src: &[u8]) {
    let rest = 255 - u16::from(src[3]);
    for i in 0..4 {
        out[i] = src[i].saturating_add(((u16::from(out[i]) * rest + 127) / 255) as u8)
    }
}
fn scaled(out: &mut [u8], body: &[u8], scale: f64, y: usize, w: usize, h: usize) {
    let at = |i: usize, n: usize| {
        let mid = (n as f64 - 1.) / 2.;
        (i as f64 - mid) / scale + mid
    };
    let fy = at(y, h);
    if fy < 0. || fy > h as f64 - 1. {
        return;
    }
    let y0 = fy as usize;
    let y1 = (y0 + 1).min(h - 1);
    let v = fy.fract();
    for x in 0..w {
        let fx = at(x, w);
        if fx < 0. || fx > w as f64 - 1. {
            continue;
        }
        let x0 = fx as usize;
        let x1 = (x0 + 1).min(w - 1);
        let u = fx.fract();
        let pix: [u8; 4] = std::array::from_fn(|k| {
            let line = |y| {
                let index: usize = (y * w + x0) * 4 + k;
                let end: usize = (y * w + x1) * 4 + k;
                body[index] as f64 * (1. - u) + body[end] as f64 * u
            };
            (line(y0) * (1. - v) + line(y1) * v).round_ties_even() as u8
        });
        over(&mut out[x * 4..], &pix)
    }
}

pub fn still(
    canvas: &Canvas,
    plan: &Plan,
    source: &mut Picture,
    pad: Option<i32>,
) -> Drawn<Picture> {
    let r = pixels(plan.card);
    let pad = pad.unwrap_or_else(|| {
        ["light", "dark"]
            .into_iter()
            .map(|theme| {
                card::shadow_margin(
                    &card::float_shadows(Some(theme), Some("soft")).unwrap_or_default(),
                    plan.scale,
                ) as i32
            })
            .max()
            .unwrap_or_default()
    });
    if !(0..=4096).contains(&pad) {
        return Err(car_platform::ui::DrawError {
            step: "pad",
            code: 0,
        });
    }
    let bounds = Pixels::new(pad, pad, r.w, r.h);
    let outer = Plan {
        size: [r.w + 2 * pad, r.h + 2 * pad],
        card: edges(bounds),
        items: vec![],
        targets: vec![],
        scale: plan.scale,
        rtl: plan.rtl,
    };
    let mut result = canvas.paint(&outer, &Clock::at_moment(std::time::Duration::ZERO), |p| {
        shade(canvas, p, bounds, &shadows(canvas))
    })?;
    let stride = source.size().0;
    let width = outer.size[0];
    let bytes = source.bytes();
    let out = result.bytes();
    for y in 0..r.h {
        let dst = (((y + pad) * width + pad) * 4) as usize;
        let src = (((y + r.y) * stride + r.x) * 4) as usize;
        for x in 0..r.w as usize {
            over(&mut out[dst + 4 * x..], &bytes[src + 4 * x..])
        }
    }
    Ok(result)
}

#[cfg(test)]
impl Layers {
    pub(crate) fn uncut_for_test(&self) -> Vec<u8> {
        self.base.clone()
    }
}
