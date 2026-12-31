//! SoftSkeleton. A wait belongs to a request, the moving band to the window.
use crate::{
    clock::{Clock, Glide, Motion, Pace, TRANSITION},
    controls::{curve, exact, touch::BUSY_HOLD},
    layout::Flow,
    paint::shape,
    theme::{Corner, Token, mix},
    tree::Paint,
};
use car_platform::ui::{Colour, Rect};
use std::time::Duration;

#[derive(Clone)]
pub struct Wait {
    began: Option<Duration>,
    waiting: bool,
    visible: bool,
    shown: std::cell::Cell<bool>,
    fade: Glide<f32>,
    /// In the same coordinates as all its bars. Use one room for the entire page.
    pub window: Option<Rect>,
}
impl Default for Wait {
    fn default() -> Self {
        Self {
            began: None,
            waiting: false,
            visible: false,
            shown: Default::default(),
            fade: Glide::at(0.),
            window: None,
        }
    }
}
impl Wait {
    pub fn begin(&mut self, clock: &Clock) {
        if !self.waiting {
            self.waiting = true;
            self.shown.set(false);
            self.began = self.visible.then_some(clock.now());
            self.fade.jump(0.)
        }
    }
    /// Supply visibility before begin and on changes to any owning page.
    pub fn owner(&mut self, clock: &Clock, visible: bool) {
        self.visible = visible;
        if visible && self.waiting && self.began.is_none() {
            self.began = Some(clock.now())
        }
        if !visible {
            self.fade.jump(0.)
        }
    }
    pub fn end(&mut self, clock: &Clock) {
        self.waiting = false;
        self.began = None;
        if self.shown.replace(false) && self.visible {
            self.fade.jump(1.);
            self.fade.go(clock, 0., TRANSITION);
        }
    }
    pub fn waiting(&self) -> bool {
        self.waiting
    }
    pub fn strength(&self, clock: &Clock) -> f32 {
        if !self.visible {
            return 0.;
        }
        match self.began {
            Some(start) if clock.now().saturating_sub(start) < BUSY_HOLD => {
                clock.ask(Pace::Breath);
                0.
            }
            Some(_) => {
                self.shown.set(true);
                1.
            }
            None => self.fade.value(clock),
        }
    }
}
pub fn share(i: usize, j: usize) -> f32 {
    [0.78, 0.52, 0.66, 0.44, 0.6, 0.7, 0.48][(i * 3 + j * 2) % 7]
}
pub fn height(line: f32, s: f32) -> f32 {
    exact(line * 0.6, s).max(exact(6., s))
}
fn band(clock: &Clock, window: Rect, flow: Flow) -> (f32, f32) {
    let half = 80f32.max(window.w * 0.15);
    let t = (clock.now().as_secs_f64() * 1000. % 1400.) / 1400.;
    let along = (t * t * (3. - 2. * t)) as f32 * (window.w + 4. * half) - 2. * half;
    (
        if flow == Flow::LeftToRight {
            window.x + along
        } else {
            window.end_x() - along
        },
        half,
    )
}
pub fn bar(w: &Paint<'_, '_>, r: Rect, window: Rect, ground: Colour, strength: f32) {
    if r.is_empty() || strength <= 0. {
        return;
    }
    let t = w.skin.theme();
    let well = t.colour(Token::Inset);
    let tone = if t.is_contrast() {
        t.colour(Token::Muted)
    } else if well == ground {
        mix(ground, t.colour(Token::Line), 0.5)
    } else {
        well
    };
    let lit = mix(tone, ground, 0.55);
    let base = mix(ground, tone, strength.into());
    let p = w.painter;
    w.skin.fill(p, r, Corner::Small, base);
    if t.is_contrast() || w.clock.motion() != Motion::All {
        return;
    }
    w.clock.ask(Pace::Breath);
    let (mid, half) = band(w.clock, window, w.flow);
    let over = r.meet(&Rect::new(mid - half, r.y, 2. * half, r.h));
    if over.is_empty() {
        return;
    }
    let path = shape::outline(r, t.radius(Corner::Small, r.w.min(r.h)), t.smoothing());
    let Some(path) = curve(w, &path) else { return };
    // Painter::fade runs vertically. Sample the horizontal brush at device
    // pixel centres, keeping the one-pixel extension of SoftSkeleton.cs:409.
    let s = p.scale();
    let tint = mix(ground, lit, strength.into());
    p.within(&path, |p| {
        let mut start = (over.x * s).round() as i32;
        let end = (over.end_x() * s).round() as i32;
        let sample = |i: i32| {
            mix(
                tint,
                base,
                (((i as f32 + 0.5) / s - mid).abs() / (half + 1. / s)).into(),
            )
        };
        while start < end {
            let colour = sample(start);
            let mut next = start + 1;
            while next < end && sample(next) == colour {
                next += 1
            }
            p.fill(
                Rect::new(start as f32 / s, r.y, (next - start) as f32 / s, r.h),
                colour,
            );
            start = next;
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_wait_is_invisible_and_one_band_crosses_every_bar() {
        // SoftSkeleton.cs:15,90,248-252,364-369,440-456.
        let c = Clock::new(Motion::All);
        let mut w = Wait::default();
        w.owner(&c, true);
        let ms = Duration::from_millis;
        w.begin(&c);
        c.tick(ms(149));
        w.end(&c);
        assert_eq!(w.strength(&c), 0.);
        w.begin(&c);
        c.tick(ms(299));
        assert_eq!(w.strength(&c), 1.);
        c.tick(ms(700));
        for f in [Flow::LeftToRight, Flow::RightToLeft] {
            assert_eq!(band(&c, Rect::new(10., 0., 400., 200.), f), (210., 80.))
        }
        w.end(&c);
        c.tick(ms(780));
        assert!((0.0..1.).contains(&w.strength(&c)));
        c.tick(ms(860));
        assert_eq!(w.strength(&c), 0.);
        assert_eq!(height(16., 1.), 10.);
        assert_eq!(share(1, 1), 0.7);
    }

    // tests/test_gui_skeleton.py, SkeletonProbeTests.
    #[test]
    fn the_band_is_eased_and_goes_the_other_way_in_a_mirrored_window() {
        let c = Clock::new(Motion::All);
        let window = Rect::new(10., 0., 400., 200.);
        let at = |flow| band(&c, window, flow).0;
        let middle = window.centre().x;
        let mut last = None;
        for (ms, eased) in [(0, 0.), (350, 0.15625), (700, 0.5), (1050, 0.84375)] {
            c.tick(Duration::from_millis(ms));
            let (left, right) = (at(Flow::LeftToRight), at(Flow::RightToLeft));
            assert!((left - middle + (right - middle)).abs() < 0.01, "mirrored");
            // It comes from a whole band before the window to a whole band past it.
            let along = (left - (window.x - 160.)) / (window.w + 320.);
            assert!((along - eased).abs() < 1e-4, "{ms}: {along}");
            assert!(last.is_none_or(|last| left > last));
            last = Some(left);
        }
    }
    #[test]
    fn with_motion_reduced_the_bars_stand_still_and_go_at_once() {
        let c = Clock::new(Motion::Nothing);
        let mut w = Wait::default();
        w.owner(&c, true);
        w.begin(&c);
        c.tick(Duration::from_secs(1));
        assert_eq!(w.strength(&c), 1.);
        assert_eq!(c.take_pace(), Pace::Still);
        w.end(&c);
        assert_eq!((w.strength(&c), c.take_pace()), (0., Pace::Still));
    }
    #[test]
    fn a_bar_shows_on_a_card_and_in_a_well() {
        use crate::theme::{Appearance, Design, TextSize, Theme};
        use car_platform::ui::{
            Drawing,
            painter::{Bitmap, Ground},
            text::{Reading, Typesetter},
        };
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let clock = Clock::new(Motion::Nothing);
        for appearance in [Appearance::Light, Appearance::Dark] {
            let theme = Theme::new(appearance, Design::Soft, None);
            let skin = crate::paint::Skin::new(&drawing, theme.clone());
            let [card, well] = [Token::Card, Token::Inset].map(|t| theme.colour(t));
            let tone = |ground| {
                let mut bitmap = Bitmap::new(&drawing, 40, 20, 1., Ground::Opaque).unwrap();
                let r = Rect::new(0., 0., 40., 20.);
                bitmap
                    .draw(|painter| {
                        let with = Paint {
                            painter,
                            skin: &skin,
                            setter: &setter,
                            clock: &clock,
                            flow: Flow::LeftToRight,
                            text: TextSize::default(),
                            ground,
                        };
                        bar(&with, r, r, ground, 1.)
                    })
                    .unwrap();
                let at = (10 * 40 + 20) * 4;
                let pixels = bitmap.pixels().unwrap();
                Colour::rgb(pixels[at + 2], pixels[at + 1], pixels[at])
            };
            assert_eq!(tone(card), well);
            let deeper = tone(well);
            assert!(deeper != well && deeper != card);
            assert_eq!(deeper, mix(well, theme.colour(Token::Line), 0.5));
        }
    }
}
