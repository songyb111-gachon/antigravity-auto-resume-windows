use super::colour;
use crate::paint::shape::outline;
use crate::{
    clock::{Clock, Motion, Pace},
    layout::Flow,
    light::State,
    theme::Day,
    tree::Paint,
};
use car_brand::{days::DAY_EGG_COLOURS, mark::ICON_ACCENT, motion::ease};
use car_platform::ui::painter::Stroke;
use car_platform::ui::{Colour, Outline, Piece, Point, Rect};
use std::{
    f64::consts::{PI, TAU},
    time::Duration,
};

#[derive(Clone, Copy, Debug)]
pub enum Burst {
    Confetti,
    Day(Day),
}

#[derive(Debug)]
pub(crate) struct Layer {
    kind: Burst,
    began: Duration,
    pill: Rect,
    data: Vec<f64>,
    stopped: bool,
    clip: Option<Rect>,
}

impl Layer {
    fn length(&self) -> f64 {
        match self.kind {
            Burst::Confetti => 1200.,
            Burst::Day(_) => 2700.,
        }
    }
    fn elapsed(&self, clock: &Clock) -> f64 {
        clock.now().saturating_sub(self.began).as_secs_f64() * 1000.
    }
    fn centre(&self, s: f32) -> Point {
        let middle = |x: f32, w: f32| {
            ((x * s).round_ties_even() + ((w * s).round_ties_even() / 2.).floor()) / s
        };
        Point::new(
            middle(self.pill.x, self.pill.w),
            middle(self.pill.y, self.pill.h),
        )
    }
    fn area(&self, s: f32, client: Rect) -> Rect {
        let centre = self.centre(s);
        let px = |v: f32| (v * s).round_ties_even() / s;
        Rect::new(
            centre.x - px(260.),
            centre.y - px(130.),
            2. * px(260.),
            client.h + px(130.),
        )
        .meet(&client)
    }
}

pub fn start(kind: Burst, clock: &Clock, pill: Rect) -> bool {
    if !clock.glides() || pill.is_empty() {
        return false;
    }
    let data = match kind {
        Burst::Day(Day::Birthday) => values(906, 36 * 6),
        Burst::Day(Day::Christmas) => values(1225, 70 * 5),
        Burst::Confetti => values((clock.now().as_nanos() % i32::MAX as u128) as i64, 36 * 6),
        _ => Vec::new(),
    };
    clock.layer.replace(Some(Box::new(Layer {
        kind,
        began: clock.now(),
        pill,
        data,
        stopped: false,
        clip: None,
    })));
    clock.ask(Pace::Frame);
    true
}
pub(crate) fn stop(clock: &Clock) {
    if let Some(v) = clock.layer.borrow_mut().as_mut() {
        v.stopped = true
    }
}
pub fn damage(clock: &Clock, s: f32, client: Rect, lift: impl FnOnce() -> f64) -> Option<Rect> {
    let mut slot = clock.layer.borrow_mut();
    let layer = slot.as_mut()?;
    if layer.clip.is_none() {
        layer.pill.y -= (lift() as f32 * s - 0.001).ceil().max(0.) / s;
    }
    let area = layer.area(s, client);
    layer.clip = Some(area);
    if layer.stopped || layer.elapsed(clock) >= layer.length() || area.is_empty() {
        // One last repaint erases the previous frame.
        *slot = None;
    } else {
        clock.ask(Pace::Frame)
    }
    Some(area)
}
pub fn paint(p: &Paint<'_, '_>) {
    let current = p.clock.layer.borrow();
    let Some(a) = current.as_ref() else { return };
    let ms = a.elapsed(p.clock);
    if a.stopped || ms >= a.length() || p.clock.motion() == Motion::Nothing {
        return;
    }
    let s = p.painter.scale();
    let origin = a.centre(s);
    let Some(rect) = a.clip else { return };
    p.painter.clipped(rect, |painter| {
        let g = Ink {
            paint: Paint { painter, ..*p },
            origin,
            turn: 0.,
        };
        let dir = if p.flow == Flow::RightToLeft { 1. } else { -1. };
        match a.kind {
            Burst::Confetti => {
                let mut colours = [State::Monitoring, State::Attention, State::Failed]
                    .map(|v| v.colour(p.skin.theme()))
                    .to_vec();
                colours.push(colour(ICON_ACCENT.s()));
                pieces(&g, ms, 1., &a.data, &colours);
            }
            Burst::Day(day) => {
                let scene = Art {
                    g,
                    dir,
                    day,
                    ms,
                    shown: clamp((2700. - ms) / 400.),
                };
                match day {
                    Day::NewYear => scene.new_year(),
                    Day::Seollal => scene.seollal(),
                    Day::Birthday => scene.birthday(&a.data),
                    Day::Chuseok => scene.chuseok(),
                    Day::Christmas => scene.christmas(&a.data),
                }
            }
        }
    });
}

// System.Random(int) in the reference.
fn values(seed: i64, count: usize) -> Vec<f64> {
    let limit = i64::from(i32::MAX);
    let mut a = [0i64; 56];
    let mut last = 161803398 - seed;
    a[55] = last;
    let mut next = 1;
    for i in 1..55 {
        let j = 21 * i % 55;
        a[j] = next;
        next = (last - next).rem_euclid(limit);
        last = a[j];
    }
    for _ in 0..4 {
        for i in 1..56 {
            a[i] = (a[i] - a[1 + (i + 30) % 55]).rem_euclid(limit)
        }
    }
    (0..count)
        .map(|i| {
            let j = i % 55 + 1;
            a[j] = (a[j] - a[(i + 21) % 55 + 1]).rem_euclid(limit);
            a[j] as f64 / limit as f64
        })
        .collect()
}

fn clamp(x: f64) -> f64 {
    x.clamp(0., 1.)
}
fn pieces(g: &Ink, ms: f64, u: f64, data: &[f64], colours: &[Colour]) {
    if !(0. ..1200.).contains(&ms) {
        return;
    }
    let alpha = clamp((1200. - ms) / 360.);
    for (i, &[x, y, spin, turn, w, h]) in data.as_chunks::<6>().0.iter().enumerate() {
        let at = g.at(
            (x * 2. - 1.) * 0.2 * ms * u,
            (-(0.15 + y * 0.3) + 0.00045 * ms) * ms * u,
        );
        let pen = g.local(at, spin * 180. + (turn * 2. - 1.) * 0.6 * ms);
        let (w, h) = ((4. + w * 3.) * u, (2.5 + h * 1.5) * u);
        pen.box_at(
            -w / 2.,
            -h / 2.,
            w,
            h,
            super::with_alpha(colours[i % colours.len()], alpha),
        );
    }
}

struct Art<'a, 'p> {
    g: Ink<'a, 'p>,
    dir: f64,
    day: Day,
    ms: f64,
    shown: f64,
}
impl Art<'_, '_> {
    fn at(&self, x: f64, y: f64) -> Point {
        self.g.at(self.dir * x, y)
    }
    fn c(&self, key: &str, a: f64) -> Colour {
        super::with_alpha(
            colour(DAY_EGG_COLOURS.at(self.day.name()).at(key).s()),
            a * self.shown,
        )
    }
    fn star(&self, at: Point, r: f64, alpha: f64) {
        let p = self.g.local(at, 0.);
        let w = r * 0.24;
        p.polygon(
            [
                (0., -r),
                (w, -w),
                (r, 0.),
                (w, w),
                (0., r),
                (-w, w),
                (-r, 0.),
                (-w, -w),
            ]
            .map(|(x, y)| p.at(x, y)),
            self.c("star", alpha),
        )
    }
    fn new_year(&self) {
        for (k, (x, y)) in [(64., -62.), (138., -82.), (208., -54.)]
            .into_iter()
            .enumerate()
        {
            let since = self.ms - k as f64 * 160.;
            if since < 0. {
                continue;
            }
            if since < 620. {
                for trail in (0..5).rev() {
                    let t = f64::from(trail);
                    if since < t * 30. {
                        continue;
                    }
                    let p = ease((since - t * 30.) / 620.);
                    self.g.dot(
                        self.at(x * p, y * p),
                        2.2 - t * 0.35,
                        self.c("trail", 1. - t * 0.18),
                    )
                }
                continue;
            }
            let b = (since - 620.) / 900.;
            if b >= 1. {
                continue;
            }
            let spread = 40. * (1. - (1. - b).powi(3));
            for i in 0..14 {
                let a = TAU * i as f64 / 14. + k as f64 * 0.4;
                let at = self.at(x + spread * a.cos(), y + spread * a.sin() + 12. * b * b);
                self.g.dot(
                    at,
                    2.3 - 1.4 * b,
                    self.c(&format!("spark{}", (i + k) % 4), 1. - b),
                );
            }
        }
        for i in 0..9 {
            let dt = self.ms - 1150. - f64::from(i) * 70.;
            if dt < 0. {
                continue;
            }
            let level = (1. - (TAU * dt / 620. + f64::from(i)).cos()) / 2.;
            self.star(
                self.at(40. + f64::from(i * 37 % 200), -40. - f64::from(i * 29 % 78)),
                3.2 + 1.6 * level,
                clamp(dt / 200.) * (0.35 + 0.65 * level),
            );
        }
    }

    fn seollal(&self) {
        let ms = self.ms;
        let swing = 16. * (TAU * ms / 720.).sin() * (-ms / 1500.).exp();
        let g = self.g.local(self.at(92., 22.), swing);
        let p = |x, y| g.at(x, y);
        let o = Outline {
            start: p(-8., 4.),
            pieces: vec![
                Piece::Bezier([p(-26., 14.), p(-24., 40.), p(0., 40.)]),
                Piece::Bezier([p(24., 40.), p(26., 14.), p(8., 4.)]),
            ],
            closed: true,
        };
        g.path(o, self.c("pouch", 1.), None);
        g.ellipse(-11., -2., 22., 9., self.c("mouth", 1.));
        g.box_at(-10., 3., 20., 3.4, self.c("band", 1.));
        g.dot(g.origin, 3.4, self.c("knot", 1.));
        for i in 0..7 {
            let dt = ms - 380. - f64::from(i) * 120.;
            if !(0. ..=1300.).contains(&dt) {
                continue;
            }
            let side = f64::from(6 + 4 * i) * if i % 2 == 0 { 1. } else { -1. };
            let at = self.at(92. + side * dt / 1300., 30. - 0.05 * dt + 0.00022 * dt * dt);
            let coin = self.g.local(at, 0.);
            let w = 5.2 * (dt / 160. + f64::from(i)).cos().abs();
            let mut path = coin.arc(-w, -5.2, 2. * w, 10.4, false);
            // Wind the hole the other way and follow the same bridge back.
            let x = w * 0.36;
            let y = 5.2 * 0.36;
            path.pieces.extend(
                [
                    (-x, 0.),
                    (-x, y),
                    (x, y),
                    (x, -y),
                    (-x, -y),
                    (-x, 0.),
                    (-w, 0.),
                ]
                .map(|(x, y)| Piece::Line(coin.at(x, y))),
            );
            coin.path(path, self.c("coin", clamp((1300. - dt) / 300.)), None);
        }
        let ripple = clamp((ms - 1100.) / 300.);
        if ripple == 0. {
            return;
        }
        for band in 0..5 {
            let p = |x: f64, y: f64| {
                self.at(
                    x,
                    y + f64::from(band) * 4.2 + 3.5 * (TAU * (x / 64. - (ms - 1100.) / 640.)).sin(),
                )
            };
            let top = (20..=250).step_by(6).map(|x| p(x as f64, 74.));
            let bottom = (20..=250).rev().step_by(6).map(|x| p(x as f64, 78.2));
            self.g
                .polygon(top.chain(bottom), self.c(&format!("stripe{band}"), ripple))
        }
    }
    fn birthday(&self, data: &[f64]) {
        let ms = self.ms;
        let top = self.at(64., 46.);
        let g = self.g.local(top, 0.);
        g.rounded(
            Rect::new(top.x - 28., top.y, 56., 26.),
            5.,
            self.c("cake", 1.),
            (self.c("edge", 1.), 1.2),
        );
        let mut path = Outline {
            start: g.at(-28., 3.),
            pieces: vec![Piece::Line(g.at(-28., 7.))],
            closed: true,
        };
        for i in 0..4 {
            let x = -28. + 14. * f64::from(i);
            path.pieces.push(Piece::Bezier([
                g.at(x + 3.5, 12.),
                g.at(x + 10.5, 12.),
                g.at(x + 14., 7.),
            ]));
        }
        path.pieces.push(Piece::Line(g.at(28., 3.)));
        g.path(path, self.c("frosting", 1.), None);
        let tall = 18. * ease(clamp(ms / 600.));
        let wick = g.local(g.at(0., 3. - tall), 0.);
        wick.box_at(-2., 0., 4., tall, self.c("candle", 1.));
        let lean = clamp((ms - 1300.) / 160.);
        let flame = if ms < 1300. {
            clamp((ms - 300.) / 200.) * (1. + 0.15 * (ms / 45.).sin())
        } else {
            1. - lean
        };
        if flame > 0. {
            wick.ellipse(
                -1.6 * flame - self.dir * 4. * lean,
                -6. * flame - 1.,
                3.2 * flame,
                6. * flame,
                self.c("flame", 1.),
            );
        }
        for i in 0..4 {
            let dt = ms - 1330. - f64::from(i) * 110.;
            if !(0. ..=800.).contains(&dt) {
                continue;
            }
            let rise = dt / 800.;
            let p = wick.at(3. * (dt / 120. + f64::from(i)).sin(), -4. - 26. * rise);
            g.dot(p, 2. + 3. * rise, self.c("smoke", 0.6 * (1. - rise)));
        }
        if (1450. ..2650.).contains(&ms) {
            let palette: [Colour; 5] = std::array::from_fn(|i| {
                colour(
                    DAY_EGG_COLOURS
                        .at(self.day.name())
                        .at(&format!("confetti{i}"))
                        .s(),
                )
            });
            pieces(
                &g.local(self.at(64., 38.), 0.),
                ms - 1450.,
                0.75,
                data,
                &palette,
            )
        }
    }
    fn chuseok(&self) {
        let ms = self.ms;
        let moon = self.at(124., 70. - 128. * ease(clamp(ms / 1000.)));
        let glow = clamp((ms - 700.) / 500.) * (0.75 + 0.25 * (ms / 260.).sin());
        let mut prev = 0.;
        for i in (1..=64).rev() {
            let t = f64::from(i) / 64.;
            let target = glow * 0.8 * self.shown * (1. - t);
            if target > prev {
                self.g.dot(
                    moon,
                    26. * 1.9 * t,
                    self.c("glow", (target - prev) / (1. - prev) / self.shown),
                );
                prev = target;
            }
        }
        self.g.dot(moon, 26., self.c("moon", 1.));
        let rabbit = clamp((ms - 1150.) / 400.) * 0.6;
        if rabbit > 0. {
            let g = self.g.local(moon, 0.);
            for (x, y, w, h) in [
                (-9., -1., 16., 13.),
                (2., -9., 9., 9.),
                (3., -21., 3.2, 13.),
                (7., -20., 3.2, 12.),
            ] {
                g.ellipse(x, y, w, h, self.c("rabbit", rabbit));
            }
        }
        for i in 0..4 {
            let pop = clamp((ms - 1500. - f64::from(i) * 150.) / 220.);
            let size = pop + 0.15 * (PI * pop).sin();
            let at = self.at(124. + (f64::from(i) - 1.5) * 20., -14.);
            self.g.local(at, 0.).half(
                15. * size,
                11. * size,
                self.c(&format!("cake{i}"), 1.),
                None,
            );
        }
    }
    fn christmas(&self, data: &[f64]) {
        let ms = self.ms;
        let g = self.g.local(self.at(126., 108.), 0.);
        g.box_at(-4., -8., 8., 8., self.c("trunk", 1.));
        for i in 0..3 {
            let tier = f64::from(i);
            let top = -82. + tier * 74. * 0.26;
            let bottom = -8. - 74. * (0.52 - tier * 0.26);
            let w = 54. * (0.32 + tier * 0.18);
            g.polygon(
                [g.at(0., top), g.at(w, bottom), g.at(-w, bottom)],
                self.c("tree", 1.),
            );
        }
        self.star(g.at(0., -82.), 5., 1.);
        let lit = clamp((ms - 300.) / 200.);
        for i in 0..9 {
            let row = f64::from(i / 3);
            let at = g.at(
                f64::from(i % 3 - 1) * (0.22 + 0.16 * row) * 54.,
                -76. + (0.25 + 0.22 * row) * 74.,
            );
            let key = if (i + (ms / 300.) as i32) % 2 == 0 {
                "red"
            } else {
                "green"
            };
            g.dot(at, 2.3, self.c(key, 0.35 + 0.65 * lit));
        }
        let pile = ease(clamp((ms - 500.) / 1900.));
        g.half(
            192.,
            20. * pile,
            self.c("pile", 1.),
            Some(self.c("snowEdge", 1.)),
        );
        for &[dx, start, speed, size, phase] in data.as_chunks::<5>().0 {
            let y = -130. - 120. * start + (0.09 + 0.07 * speed) * ms;
            if !(-124. ..=110.).contains(&y) {
                continue;
            }
            let x = -20. + 260. * dx + 6. * (ms / 400. + 628. / 100. * phase).sin();
            let p = self.at(x, y);
            let r = 1.2 + 1.4 * size;
            g.dot(Point::new(p.x + 0.6, p.y + 0.6), r, self.c("snowEdge", 1.));
            g.dot(p, r, self.c("snow", 1.));
        }
    }
}

struct Ink<'a, 'p> {
    paint: Paint<'a, 'p>,
    origin: Point,
    turn: f64,
}
impl<'a, 'p> Ink<'a, 'p> {
    fn at(&self, x: f64, y: f64) -> Point {
        let (s, c) = self.turn.sin_cos();
        Point::new(
            self.origin.x + (x * c - y * s) as f32,
            self.origin.y + (x * s + y * c) as f32,
        )
    }
    fn local(&self, origin: Point, degrees: f64) -> Self {
        Self {
            paint: self.paint,
            origin,
            turn: degrees.to_radians(),
        }
    }
    fn path(&self, o: Outline, fill: Colour, edge: Option<(Colour, f32)>) {
        let p = self.paint.painter;
        match self.paint.skin.drawing().geometry(&o) {
            Ok(g) => {
                if fill.a > 0 {
                    p.fill_shape(&g, fill)
                }
                if let Some((ink, w)) = edge {
                    p.stroke_shape(&g, ink, Stroke::plain(w))
                }
            }
            Err(e) => p.fail(e),
        }
    }
    fn polygon(&self, points: impl IntoIterator<Item = Point>, fill: Colour) {
        let mut points = points.into_iter();
        if let Some(start) = points.next() {
            self.path(
                Outline {
                    start,
                    pieces: points.map(Piece::Line).collect(),
                    closed: true,
                },
                fill,
                None,
            )
        }
    }
    fn dot(&self, at: Point, r: f64, fill: Colour) {
        if fill.a != 0 && r > 0. {
            self.paint.painter.fill_circle(at, r as f32, fill)
        }
    }
    fn box_at(&self, x: f64, y: f64, w: f64, h: f64, c: Colour) {
        self.polygon(
            [
                self.at(x, y),
                self.at(x + w, y),
                self.at(x + w, y + h),
                self.at(x, y + h),
            ],
            c,
        )
    }
    fn rounded(&self, r: Rect, radius: f32, c: Colour, edge: (Colour, f32)) {
        let s = self.paint.painter.scale();
        let [x, y, w, h] = [r.x, r.y, r.w, r.h].map(|x| (x * s).round_ties_even() / s);
        self.path(
            outline(
                Rect::new(x, y, w, h),
                radius,
                self.paint.skin.theme().smoothing(),
            ),
            c,
            Some(edge),
        );
    }
    fn ellipse(&self, x: f64, y: f64, w: f64, h: f64, c: Colour) {
        self.path(self.arc(x, y, w, h, false), c, None)
    }
    fn arc(&self, x: f64, y: f64, w: f64, h: f64, half: bool) -> Outline {
        let point = |i| {
            let a = std::f64::consts::PI * (1. + f64::from(i) / 32.);
            self.at(x + w * (1. + a.cos()) / 2., y + h * (1. + a.sin()) / 2.)
        };
        Outline {
            start: point(0),
            pieces: (1..=if half { 32 } else { 64 })
                .map(|i| Piece::Line(point(i)))
                .collect(),
            closed: !half,
        }
    }
    fn half(&self, width: f64, height: f64, fill: Colour, edge: Option<Colour>) {
        if width.min(height) * f64::from(self.paint.painter.scale()) < 1. {
            return;
        }
        let o = self.arc(-width / 2., -height / 2., width, height, true);
        self.path(
            Outline {
                closed: true,
                ..o.clone()
            },
            fill,
            None,
        );
        if let Some(edge) = edge {
            self.path(o, Colour::default(), Some((edge, 1.)))
        }
    }
}
