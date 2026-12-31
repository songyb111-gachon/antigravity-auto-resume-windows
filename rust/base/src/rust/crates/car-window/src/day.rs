//! The Dashboard's day, on the card beneath the caption buttons.
use crate::header::{Card, Shell};
use car_brand::days::{SCENE_FOCUS, SCENE_HEIGHT, SCENE_WIDTH, WIDE};
use car_platform::ui::dpi::Dpi;
use car_platform::ui::{Colour, Pixels, Rect, frame::Bounds};
use car_ui::{
    chrome::CaptionButton,
    days::{self, Frame, GroundSpecks, Scene},
    theme::{Corner, Token},
    tree::{Backdrop, NodeId, Tree},
};
use car_ui::{
    clock::Clock,
    layout::{Flow, Measuring},
    paint::Skin,
    theme::{self, Day, Theme},
    tree::{Change, Label, Paint, Widget},
};
use std::rc::Rc;

/// The band's physical client bounds and the space kept clear on its
/// outer side. The background extends under the caption buttons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub day: Day,
    pub at: Pixels,
    pub unit: f64,
    pub fade: i32,
    pub keep: i32,
    pub scene: bool,
}

impl Band {
    // SettingsApp.PlaceDayScene and SoftDays.Fit use two different ends:
    // the last safe scene pixel and the edge of the entire band.
    fn fit(day: Day, hero: Pixels, end: i32, reach: i32, scale: f32, rtl: bool) -> Option<Self> {
        let px = |v: f32| (v * scale).round_ties_even() as i32;
        let hair = px(theme::hairline(scale));
        let outer = hero.w - hair;
        let gap = px(WIDE.at("gap").f() as f32);
        let left = (end + gap).max(0);
        let wide = px(WIDE.at("fade").f() as f32);
        let height = hero.h - 2 * hair;
        if outer - left < wide / 2 + px(24.) || height <= 0 {
            return None;
        }
        let keep = if reach > hair { reach - hair + gap } else { 0 };
        let unit = f64::from(height) / SCENE_HEIGHT.f();
        let focal = SCENE_WIDTH.f() - SCENE_FOCUS.at(day.name()).f();
        let free = outer - keep - left - px(2.);
        let room = (f64::from(free) - focal * unit) as i32;
        let scene = room >= px(28.);
        let fade = (if scene { room } else { free - px(24.) })
            .min(wide)
            .max(px(2.));
        Some(Self {
            day,
            unit,
            fade,
            keep,
            scene,
            at: Pixels::new(
                hero.x + if rtl { hair } else { left },
                hero.y + hair,
                outer - left,
                height,
            ),
        })
    }

    fn rect(self, scale: f32) -> Rect {
        let Pixels { x, y, w, h } = self.at;
        Rect::new(
            x as f32 / scale,
            y as f32 / scale,
            w as f32 / scale,
            h as f32 / scale,
        )
    }
    fn art(self, p: &Paint<'_, '_>) -> Scene {
        let s = p.painter.scale();
        let band = self.rect(s);
        let rtl = p.flow == Flow::RightToLeft;
        let solid = (2. * s).round_ties_even() / s;
        let distance = |x| if rtl { band.end_x() - x } else { band.x + x };
        Scene {
            band,
            unit: self.unit as f32 / s,
            keep: self.keep as f32 / s,
            shown: self.scene,
            rtl,
            fade: [distance(solid), distance(solid + self.fade as f32 / s)],
            ground: p.skin.colour(Token::Card),
            surface: false,
        }
    }
    fn paint(self, p: &Paint<'_, '_>, frame: &Frame, card: Rect, area: Rect) {
        let (inner, radius) = clip(p, card);
        self.art(p).render(p, frame, inner, radius, area);
    }
}

// The inner card includes only the band's two outside corners.
fn clip(p: &Paint<'_, '_>, card: Rect) -> (Rect, f32) {
    let s = p.painter.scale();
    let edge = theme::hairline(s);
    let r = p.skin.theme().radius(Corner::Card, card.h);
    (
        card.grown(-edge),
        ((r * s).round_ties_even() / s - edge).max(1. / s),
    )
}

struct Dashboard {
    heading: NodeId,
    buttons: [NodeId; 3],
    pill: Option<NodeId>,
    tabs: Vec<NodeId>,
    ground: Option<GroundSpecks>,
    scale: f32,
}
impl Backdrop for Dashboard {
    fn stale(&self, tree: &Tree) -> bool {
        // The detail may change words and opacity together. The latter
        // reports Look, but the end of the line still needs measuring.
        tree.get::<Heading>(self.heading)
            .and_then(|h| h.detail.as_ref())
            .is_some_and(|(id, words)| tree.get::<Label>(*id).is_some_and(|l| l.name() != words))
    }
    fn prepare(&self, tree: &mut Tree, clock: &Clock) {
        if let Some(at) = days::damage(clock, self.scale, tree.rect(tree.root()), || {
            self.pill
                .and_then(|id| tree.get::<car_ui::chrome::Spoken<car_ui::controls::pill::Pill>>(id))
                .map_or(0., |p| p.0.nudge(clock))
        }) {
            tree.mark_area(at)
        }
        let mut changed = None;
        tree.change::<Heading>(self.heading, |h| {
            let band = h.band?;
            let ms = h.pinned.unwrap_or_else(|| days::moment(clock));
            if h.frame.as_ref().is_none_or(|(at, _)| *at != ms) {
                h.frame = Some((ms, Frame::window(band.day, ms, band.scene)));
                changed = Some(band.rect(self.scale));
            }
            None
        });
        if let Some(rect) = changed {
            tree.mark_area(rect)
        }
    }
    fn paint(&self, tree: &mut Tree, p: &Paint<'_, '_>, area: Rect) {
        if let Some(ground) = &self.ground {
            ground.paint(p, area);
            // A tab covers the ground it stands on, so that no speck falls among its letters (SoftTab's own background).
            for at in self.tabs.iter().map(|id| tree.rect(*id).meet(&area)) {
                if !at.is_empty() {
                    p.painter.fill(at, p.skin.colour(Token::Canvas))
                }
            }
        }
        tree.change::<Heading>(self.heading, |h| {
            h.area = Some(area);
            None
        });
        let Some(h) = tree.get::<Heading>(self.heading) else {
            return;
        };
        let (Some(band), Some((_, frame))) = (h.band, &h.frame) else {
            return;
        };
        let art = band.art(p);
        if art.band.meet(&area).is_empty() {
            return;
        }
        let (inner, radius) = clip(p, tree.rect(self.heading));
        let samples = self.buttons.map(|id| {
            let at = tree.rect(id);
            if at.meet(&area).is_empty() || at.meet(&art.band).is_empty() {
                return None;
            }
            match art.sample(p, frame, inner, radius, at) {
                Ok(pic) => Some((id, pic)),
                Err(e) => {
                    p.painter.fail(e);
                    None
                }
            }
        });
        let dpi = Dpi::new((self.scale * 96.).round() as u32);
        for (id, pic) in samples.into_iter().flatten() {
            tree.change::<CaptionButton>(id, |b| {
                b.scene(p.skin.theme(), Some(&pic), dpi);
                None
            });
        }
    }
}

/// No hit target, focus stop or accessible child for decoration.
#[derive(Default)]
pub(crate) struct Heading {
    day: Option<Day>,
    band: Option<Band>,
    frame: Option<(f64, Frame)>,
    area: Option<Rect>,
    pinned: Option<f64>,
    detail: Option<(NodeId, String)>,
}
impl Widget for Heading {
    fn overhang(&self) -> f32 {
        Card.overhang()
    }
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Card.ground(skin)
    }
    fn paint_lift(&self, p: &Paint<'_, '_>, at: Rect) {
        Card.paint_lift(p, at)
    }
    fn paint(&self, p: &Paint<'_, '_>, at: Rect) {
        Card.paint(p, at);
        if let (Some(band), Some((_, frame))) = (self.band, &self.frame) {
            band.paint(p, frame, at, self.area.unwrap_or(at))
        }
    }
}

impl Shell {
    fn band(&self, theme: &Theme, m: Measuring<'_>) -> Option<Band> {
        let day = theme.day()?;
        if theme.accent_bar() || self.pill_in_header {
            return None;
        }
        let rtl = self.room.flow == Flow::RightToLeft;
        let start = |p: Pixels| {
            if rtl {
                self.hero.right() - p.right()
            } else {
                p.x - self.hero.x
            }
        };
        let mut end = 0;
        for id in self.labels {
            let p = self.tree.pixels(id);
            let line = self.tree.get::<Label>(id)?;
            end = end.max(start(p) + m.up(line.widths(&m).ideal).min(p.w));
        }
        let reach = self
            .captions
            .map(|id| self.hero.w - start(self.tree.pixels(id)))
            .into_iter()
            .max()
            .unwrap_or(0);
        Band::fit(day, self.hero, end, reach, self.room.scale, rtl)
    }

    pub(crate) fn place_day(&mut self, theme: &Theme, m: Measuring<'_>) {
        let band = self.band(theme, m);
        let day = theme.day().filter(|_| !theme.accent_bar());
        if self.tree.backdrop.is_none()
            || self
                .tree
                .get::<Heading>(self.heading)
                .is_some_and(|h| h.day != day)
        {
            self.tree.backdrop = Some(Rc::new(Dashboard {
                heading: self.heading,
                buttons: self.captions,
                pill: self.pill,
                tabs: self.tabs.clone(),
                scale: self.room.scale,
                ground: day.map(GroundSpecks::new),
            }));
        }
        if self.day_band() != band {
            let dpi = Dpi::new((self.room.scale * 96.).round() as u32);
            for id in self.captions {
                self.tree.change::<CaptionButton>(id, |b| {
                    b.scene(theme, None, dpi);
                    Some(Change::Look)
                });
            }
        }
        let id = self.labels[1];
        let detail = day.and_then(|_| {
            self.tree
                .get::<Label>(id)
                .map(|l| (id, l.name().to_owned()))
        });
        self.tree.change::<Heading>(self.heading, |h| {
            h.detail = detail;
            h.day = day;
            if h.band == band {
                return None;
            }
            h.band = band;
            h.frame = None;
            Some(Change::Look)
        });
    }

    /// Offscreen jobs pin this independently of the transition clock.
    pub fn pin_day(&mut self, theme: &Theme, m: Measuring<'_>, ms: f64) {
        self.place_day(theme, m);
        self.tree.change::<Heading>(self.heading, |h| {
            h.pinned = Some(ms);
            None
        });
    }
    pub fn day_band(&self) -> Option<Band> {
        self.tree.get::<Heading>(self.heading)?.band
    }
}

pub use car_ui::days::{Burst, start};
pub fn paint(p: &Paint<'_, '_>, _header: Pixels, _pill: Option<Rect>) {
    days::paint(p);
}

#[test]
fn caption_room_changes_the_scene_but_never_cuts_the_band() {
    let hero = Pixels::new(21, 18, 1458, 114);
    let fit = |end, rtl| Band::fit(Day::Birthday, hero, end, 189, 1.5, rtl);
    let full = fit(480, false).unwrap();
    assert_eq!(full.keep, 200);
    assert_eq!(full.at, Pixels::new(513, 19, 965, 112));
    assert_eq!(full.fade, 144);
    assert_eq!(full.unit, 112. / 66.);
    assert!(full.scene);
    assert_eq!(fit(480, true).unwrap().at, Pixels::new(22, 19, 965, 112));
    let narrow = fit(1337, false).unwrap();
    assert!(!narrow.scene);
    assert_eq!(narrow.fade, 3);
    assert_eq!(narrow.at.w, 108);
    assert_eq!(fit(1338, false), None);
}

#[test]
fn a_mounted_day_moves_only_the_band_and_clears_it_when_words_grow() {
    use crate::{data::Data, header::Layout, hero::Hero, plug::NoPlug};
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::{Motion, Pace},
        light::State,
        theme::{Appearance, Design, TextSize},
        tree::Room,
    };
    use std::time::Duration;
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::All);
    let data = Data::new();
    let normal = Theme::new(Appearance::Light, Design::Soft, None);
    let special = Theme::new(Appearance::Light, Design::Soft, Some(Day::Birthday));
    for (locale, flow, direction) in [
        ("en", Flow::LeftToRight, Reading::LeftToRight),
        ("ar", Flow::RightToLeft, Reading::RightToLeft),
    ] {
        let setter = Typesetter::new(&drawing, locale, direction);
        let room = Room {
            width: 1500,
            height: 927,
            scale: 1.5,
            flow,
        };
        let m = Measuring {
            measure: &setter,
            scale: room.scale,
            text: TextSize::default(),
        };
        let hero = Hero {
            headline: crate::hero::word(locale, "status.watching"),
            detail: crate::hero::word(locale, "status.pending_none"),
            light: State::Idle,
            version: "0.6.29".into(),
            edition: None,
        };
        let mut shell = Layout {
            locale,
            room,
            measure: m,
            theme: &normal,
            clock: &Clock::at_moment(Duration::ZERO),
            commands: Default::default(),
            dirty: false,
            note: false,
        }
        .build(&data, &hero, &NoPlug);
        shell.tree.settle(&clock);
        assert!(shell.day_band().is_none());
        assert_eq!(clock.take_pace(), Pace::Still);
        check_pixels(&mut shell, &drawing, &setter, &normal, &special, m);
        shell.place_day(&special, m);
        let band = shell.day_band().unwrap();
        assert!(band.scene);
        let area = band.rect(room.scale);
        for id in shell.captions {
            assert!(area.contains(shell.tree.rect(id).centre()));
        }
        shell.tree.settle(&clock);
        shell.tree.take_dirty();
        assert_eq!(clock.take_pace(), Pace::Breath);
        clock.tick(clock.now() + Duration::from_millis(33));
        shell.tree.settle(&clock);
        assert_eq!(shell.tree.take_dirty(), vec![area]);
        assert!(!shell.tree.is_stale(room));
        assert_eq!(clock.take_pace(), Pace::Breath);
        clock.set_motion(Motion::OnceOnly);
        clock.tick(clock.now() + Duration::from_secs(1));
        shell.tree.settle(&clock);
        assert!(!shell.tree.dirty());
        assert_eq!(clock.take_pace(), Pace::Still);
        clock.set_motion(Motion::Nothing);
        shell.tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Still);
        clock.set_motion(Motion::All);
        shell.tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Breath);
        shell.tree.change::<Label>(shell.labels[1], |l| {
            let text = l.set_text(&hero.detail.repeat(80));
            l.arrival(Some((0.5, 1.))).or(text)
        });
        assert!(shell.tree.is_stale(room));
        shell.tree.arrange_slots(room, m, &shell.slots);
        shell.place_day(&special, m);
        assert!(shell.day_band().is_none());
        shell.tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Still);
        shell
            .tree
            .change::<Label>(shell.labels[1], |l| l.set_text(&hero.detail));
        shell.tree.arrange_slots(room, m, &shell.slots);
        shell.place_day(&special, m);
        assert_eq!(shell.day_band(), Some(band));
        shell.place_day(&normal, m);
        assert!(shell.day_band().is_none());
        shell.tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Still);
    }
}

#[cfg(test)]
fn check_pixels(
    shell: &mut Shell,
    drawing: &car_platform::ui::Drawing,
    setter: &car_platform::ui::text::Typesetter,
    normal: &Theme,
    special: &Theme,
    m: Measuring<'_>,
) {
    use car_brand::days::DAY_LOOKS;
    use car_platform::ui::painter::{Bitmap, Ground};
    let room = shell.room;
    let draw = |shell: &mut Shell, theme: &Theme| {
        let clock = Clock::at_moment(std::time::Duration::ZERO);
        shell.place_day(theme, m);
        shell.tree.settle(&clock);
        let whole = shell.tree.rect(shell.tree.root());
        let skin = Skin::new(drawing, theme.clone());
        let mut pixels = Bitmap::new(
            drawing,
            room.width as u32,
            room.height as u32,
            room.scale,
            Ground::Opaque,
        )
        .unwrap();
        pixels
            .draw(|painter| {
                let ground = skin.colour(Token::Canvas);
                painter.clear(ground);
                shell.tree.paint(
                    &Paint {
                        painter,
                        skin: &skin,
                        setter,
                        clock: &clock,
                        flow: room.flow,
                        text: m.text,
                        ground,
                    },
                    whole,
                );
            })
            .unwrap();
        pixels.pixels().unwrap()
    };
    let ordinary = draw(shell, normal);
    let today = draw(shell, special);
    let band = shell.day_band().unwrap();
    let rgb = |c: Colour| [c.b, c.g, c.r];
    let back = rgb(normal.colour(Token::Canvas));
    let tint = rgb(special.colour(Token::Canvas));
    let paint = rgb(days::colour(DAY_LOOKS.at(band.day.name()).list()[2].s()));
    let mut canvas = 0;
    let mut tinted = 0;
    let mut specks = 0;
    let mut motif = 0;
    let mut buttons = 0;
    let mut ground = 0;
    let hero = shell.hero;
    let rtl = room.flow == Flow::RightToLeft;
    assert!(band.at.w > hero.w / 2);
    assert_eq!(
        if rtl {
            band.at.x - hero.x
        } else {
            hero.right() - band.at.right()
        },
        1
    );
    let captions = shell.captions.map(|id| shell.tree.pixels(id));
    for (i, (a, b)) in ordinary
        .as_chunks::<4>()
        .0
        .iter()
        .zip(today.as_chunks::<4>().0)
        .enumerate()
    {
        let x = i as i32 % room.width;
        let y = i as i32 / room.width;
        let inside = |r: Pixels| x >= r.x && x < r.right() && y >= r.y && y < r.y + r.h;
        let changed = a[..3]
            .iter()
            .zip(b)
            .any(|(&old, &new)| old.abs_diff(new) > 8);
        if inside(band.at) {
            ground += i32::from(b[..3] == paint);
            if changed {
                if captions.iter().any(|&r| inside(r)) {
                    buttons += 1;
                } else if (if rtl {
                    x - band.at.x
                } else {
                    band.at.right() - x
                }) >= band.keep
                {
                    motif += 1;
                }
            }
        } else if inside(hero)
            && x > hero.x + 32
            && x < hero.right() - 32
            && y > hero.y + 2
            && y < hero.y + hero.h - 2
        {
            assert!(!changed, "under words at {x},{y}");
        } else if a[..3] == back {
            canvas += 1;
            tinted += i32::from(b[..3] == tint);
            specks += i32::from(b[..3] != tint && b[..3] != back);
        }
    }
    assert!(
        canvas > 1000 && 10 * tinted > 9 * canvas && specks > 0,
        "{canvas} {tinted} {specks}"
    );
    assert!(ground * 10 > band.at.w * band.at.h * 3, "{ground} {band:?}");
    assert!(buttons > 0 && motif > hero.h * band.keep / 2);
    assert!(draw(shell, normal) == ordinary);
}
