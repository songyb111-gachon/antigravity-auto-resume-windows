//! The version at the end of the tabs (SoftList.cs `VersionPill`, SoftEggs.cs `PillHint`): the number in a raised pill.
//! It is read, not used; but a press on it is told, and on a special day it hints at that: a ring in the day's colour
//! breathes just inside its edge, and every seven seconds it nudges upward.

use std::time::Duration;

use car_brand::days::DAY_RINGS;
use car_brand::motion;
use car_brand::tokens::EDITION_INK;
use car_platform::ui::painter::Stroke;
use car_platform::ui::text::{Align, Paragraph, Setting, Typesetter};
use car_platform::ui::{Colour, Point, Rect, to_dips};

use super::{
    Ability, Access, Control, Input, Keys, Kind, LIFT, Reply, Touch, Value, Where, exact, off,
    read,
    words::{Margin, Words},
};
use crate::clock::{Clock, Motion, Pace};
use crate::layout::{Flow, Measuring, Widths};
use crate::paint::Body;
use crate::theme::{Appearance, Corner, Day, Recipe, Role, TextSize, Theme, Token};
use crate::tree::{Change, Paint, Widget};

/// What is free beside the number, and above and under it.
const PAD: (f32, f32) = (11.0, 4.0);
/// Its face: the cards' own colour. In a control's, a step lighter, it was the brightest thing in the window and drew the
/// eye to what is only read (the maintainer, 2026-12-27).
const FACE: Token = Token::Card;
/// The hint: how high it nudges, how often, and its ring.
const NUDGE: f64 = 3.0;
const NUDGE_EVERY: Duration = Duration::from_millis(7000);
const RING_EVERY: Duration = Duration::from_millis(4000);
const RING_OPACITY: f64 = 0.55;
const RING_WIDTH: f32 = 2.0;

/// It was pressed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Touched;

/// When a hint that is to hold does: the ring where it was, the pill at rest again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Holds {
    ring: Duration,
    rest: Duration,
}

/// How long the day's hint has run. While the PC saves its battery it stands, and goes on from there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hint {
    day: Day,
    ran: Duration,
    since: Duration,
    holds: Option<Holds>,
}

impl Hint {
    fn at(&self, clock: &Clock) -> Duration {
        let ran = self.ran + clock.now().saturating_sub(self.since);
        self.holds.map_or(ran, |holds| ran.min(holds.rest))
    }

    fn moves(&self, clock: &Clock) -> bool {
        self.holds.is_none_or(|holds| self.at(clock) < holds.rest)
    }

    fn ring(&self, clock: &Clock) -> f64 {
        let at = self
            .holds
            .map_or_else(|| self.at(clock), |holds| holds.ring);
        ring_at(at)
    }
}

/// How high the nudge is `at` into the hint, in DIPs: at rest for the first six of the seven seconds, then up, down, a
/// third as high and down.
pub fn nudge_at(at: Duration) -> f64 {
    let way = at.as_secs_f64() / NUDGE_EVERY.as_secs_f64() % 1.0;
    let part = |from: f64, takes: f64| motion::ease((way - from) / takes);
    match way {
        way if way < 0.86 => 0.0,
        way if way < 0.90 => NUDGE * part(0.86, 0.04),
        way if way < 0.94 => NUDGE * (1.0 - part(0.90, 0.04)),
        way if way < 0.97 => NUDGE / 3.0 * part(0.94, 0.03),
        _ => NUDGE / 3.0 * (1.0 - part(0.97, 0.03)),
    }
}

/// When the pill is next at rest, `at` into the hint: at once where it is.
fn rest_after(at: Duration) -> Duration {
    if nudge_at(at) == 0.0 {
        return at;
    }
    let whole = NUDGE_EVERY.as_secs_f64();
    let rounds = at.as_secs_f64() / whole;
    let end = if rounds % 1.0 < 0.94 { 0.94 } else { 1.0 };
    Duration::from_secs_f64((rounds.floor() + end) * whole)
}

/// How strong the ring is `at` into the hint.
pub fn ring_at(at: Duration) -> f64 {
    let turn = at.as_secs_f64() / RING_EVERY.as_secs_f64();
    (1.0 - (std::f64::consts::TAU * turn).cos()) / 2.0
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pill {
    version: Words,
    /// The version and the edition, as they are read out.
    name: String,
    advanced: bool,
    hint: Option<Hint>,
    rises: bool,
    touch: Touch,
}

impl Pill {
    /// `edition` is the word for the edition, where there is one to say: it is read out, and told by the number's
    /// colour.
    pub fn new(version: &str, edition: Option<&str>) -> Pill {
        Pill {
            version: Words::new(version, Role::Body, Align::Start, Margin::Kept),
            name: edition.map_or_else(|| version.to_owned(), |word| format!("{version} {word}")),
            advanced: edition.is_some(),
            hint: None,
            rises: true,
            touch: Touch::new(Keys::None),
        }
    }

    pub fn ink(&self, theme: &Theme) -> Colour {
        if !self.advanced || theme.is_contrast() {
            return theme.colour(Token::Secondary);
        }
        let shade = if theme.appearance() == Appearance::Dark {
            "dark"
        } else {
            "light"
        };
        read(EDITION_INK.at(shade).s())
    }

    /// The day it hints for, if any. Told again when what may move changes.
    pub fn follow(&mut self, clock: &Clock, theme: &Theme, day: Option<Day>) -> Option<Change> {
        let day = day.filter(|_| !theme.is_contrast() && clock.motion() != Motion::Nothing);
        let before = self.hint;
        self.hint = day.map(|day| {
            let ran = before.map_or(Duration::ZERO, |hint| hint.at(clock));
            let new = Hint {
                day,
                ran,
                since: clock.now(),
                holds: None,
            };
            match before {
                Some(hint) if clock.motion() == Motion::OnceOnly && hint.holds.is_some() => {
                    Hint { day, ..hint }
                }
                _ if clock.motion() == Motion::OnceOnly => Hint {
                    holds: Some(Holds {
                        ring: ran,
                        rest: rest_after(ran),
                    }),
                    ..new
                },
                Some(hint) if hint.holds.is_none() => Hint { day, ..hint },
                _ => new,
            }
        });
        (before != self.hint).then_some(Change::Look)
    }

    /// Whether its hint nudges it: beside the tabs. In the header card only the ring breathes.
    pub fn set_rises(&mut self, rises: bool) -> Option<Change> {
        let other = self.rises != rises;
        self.rises = rises;
        other.then_some(Change::Look)
    }

    /// How far up it stands now, in DIPs.
    pub fn nudge(&self, clock: &Clock) -> f64 {
        let hint = self.hint.filter(|_| self.rises);
        hint.map_or(0.0, |hint| nudge_at(hint.at(clock)))
    }
}

impl Widget for Pill {
    fn name(&self) -> &str {
        &self.name
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let width = self.version.line(with, Role::Body).width + 2.0 * exact(PAD.0, with.scale);
        Widths {
            least: width,
            ideal: width,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        self.version.line(with, Role::Body).height + 2.0 * exact(PAD.1, with.scale)
    }

    fn overhang(&self) -> f32 {
        LIFT + NUDGE as f32
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let painter = with.painter;
        let scale = painter.scale();
        let hint = self.hint.filter(|_| with.clock.motion() != Motion::Nothing);
        if hint.is_some_and(|hint| hint.moves(with.clock)) {
            with.clock.ask(Pace::Breath);
        }
        // Its shadow moves by whole pixels; the pill by the part of one that is left.
        let up = hint.map_or(0.0, |_| self.nudge(with.clock) as f32) * scale;
        let rise = (up - 1e-3).ceil().max(0.0);
        let rest = Point::new(0.0, (rise - up).max(0.0) / scale);
        let clear = with.skin.colour(FACE).at(0.0);
        let body = |fill, edge, depth| Body {
            corner: Corner::Round,
            fill,
            edge,
            depth,
        };
        painter.moved(Point::new(0.0, -to_dips(rise as i32, scale)), |painter| {
            with.skin
                .body(painter, rect, body(clear, clear, Some(Recipe::Control)));
            painter.shifted(rest, |painter| {
                let colour = |token| with.skin.colour(token);
                let (face, line) = (colour(FACE), colour(Token::Line));
                with.skin.body(painter, rect, body(face, line, None));
                if let Some(hint) = hint {
                    self.paint_ring(with, rect, hint);
                }
                self.paint_number(with, rect);
            });
        });
    }
}

impl Pill {
    fn paint_ring(&self, with: &Paint<'_, '_>, rect: Rect, hint: Hint) {
        let strong = hint.ring(with.clock);
        if strong <= 0.01 {
            return;
        }
        let colour = read(DAY_RINGS.at(hint.day.name()).s()).at(RING_OPACITY * strong);
        let line = rect.grown(-RING_WIDTH / 2.0);
        if let Some(line) = off(with, line, line.h / 2.0) {
            with.painter
                .stroke_shape(&line, colour, Stroke::plain(RING_WIDTH));
        }
    }

    fn number(
        &self,
        setter: &Typesetter,
        text: TextSize,
        flow: Flow,
    ) -> car_platform::ui::Drawn<std::rc::Rc<Paragraph>> {
        let mut setting = Setting::line(Role::Body.style(text));
        // Leading alignment in an unbounded RTL paragraph puts the digits
        // at its far edge. Fit the label to its own advances as VersionPill does.
        if flow == Flow::RightToLeft {
            setting.room = setter
                .paragraph(self.version.text(), &setting)?
                .extent()
                .width;
        }
        setter.paragraph(self.version.text(), &setting)
    }

    /// The number, the tops of its digits as far from the edge as its baseline is.
    fn paint_number(&self, with: &Paint<'_, '_>, rect: Rect) {
        let scale = with.painter.scale();
        let Ok(line) = self.number(with.setter, with.text, with.flow) else {
            return;
        };
        let Ok(ink) = line.ink() else { return };
        let (before, _) = self.version.margins(line.extent().height, scale);
        let pad = exact(PAD.0, scale);
        let rows = |at: f32| at * scale;
        let (top, bottom) = (rows(ink.y).floor(), rows(ink.end_y()).ceil());
        let down = ((rect.h * scale - (top + bottom)) / 2.0).round() / scale;
        let at = Point::new(rect.x + pad + before, rect.y + down.max(0.0));
        with.painter.text(&line, at, self.ink(with.skin.theme()));
    }
}

impl Control for Pill {
    type Event = Touched;

    /// It answers as the pointer goes down on it, and shows nothing of it.
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Touched> {
        let on = matches!(input, Input::Down(point) if at.rect.contains(point));
        Reply {
            taken: on,
            event: on.then_some(Touched),
            change: None,
        }
    }

    fn access(&self) -> Access<'_> {
        Access::shown(Kind::Text, &self.name, Value::None)
    }

    fn touch(&self) -> &Touch {
        &self.touch
    }

    fn hand(&self) -> bool {
        self.hint.is_some()
    }

    /// It is never switched off.
    fn set_ability(&mut self, _clock: &Clock, _ability: Ability) -> Option<Change> {
        None
    }
}

#[test]
fn rtl_version_ink_stays_inside_the_measured_number() {
    use car_platform::ui::{Drawing, text::Reading};
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "ar", Reading::RightToLeft);
    let pill = Pill::new("0.6.29", None);
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        setter.set_scale(scale);
        let line = pill
            .number(&setter, TextSize::default(), Flow::RightToLeft)
            .unwrap();
        let ink = line.ink().unwrap();
        assert!(ink.w > 0. && ink.x >= -1. && ink.x + ink.w <= line.extent().width + 1.);
    }
}
/// test_gui_v0626_window_fixes: on its way up the pill stands where it is, between two pixels too. Drawn on whole ones it
/// went up in steps.
#[test]
fn it_goes_up_by_parts_of_a_pixel() {
    use crate::{paint::Skin, theme::Design};
    use car_platform::ui::{
        Drawing,
        painter::{Bitmap, Ground},
        text::Reading,
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Plain, None));
    let day = Day::on(2026, 12, 25);
    assert!(day.is_some());
    // The middle of the pill's own ink, in rows, as it stands `at` into its hint.
    let stands = |at: Duration| {
        let clock = Clock::new(Motion::All);
        let mut pill = Pill::new("0.6.29", None);
        pill.follow(&clock, skin.theme(), day);
        clock.tick(at);
        let up = pill.nudge(&clock);
        let mut to = Bitmap::new(&drawing, 100, 60, 1., Ground::Opaque).unwrap();
        to.draw(|painter| {
            painter.fill(Rect::new(0., 0., 100., 60.), Colour::rgb(0, 0, 0));
            let with = Paint {
                skin: &skin,
                painter,
                clock: &clock,
                flow: Flow::LeftToRight,
                setter: &setter,
                text: TextSize::default(),
                ground: Colour::rgb(0, 0, 0),
            };
            pill.paint(&with, Rect::new(20., 20., 60., 24.))
        })
        .unwrap();
        // On black, in the design without a shadow, which goes up by whole ones: the body is what is light.
        let pixels = to.pixels().unwrap();
        let column = |y: usize| f64::from(pixels[(y * 100 + 26) * 4 + 1]);
        let whole: f64 = (0..60).map(column).sum();
        let middle = (0..60).map(|y| (y as f64 + 0.5) * column(y)).sum::<f64>() / whole;
        (up, middle)
    };
    let (none, rest) = stands(Duration::from_millis(100));
    assert_eq!(none, 0.);
    let mut parts = 0;
    for ms in (6020..6300).step_by(10) {
        let (up, middle) = stands(Duration::from_millis(ms));
        assert!(
            (rest - middle - up).abs() < 0.2,
            "{ms}: {up} up, drawn {}",
            rest - middle
        );
        parts += usize::from((0.25..0.75).contains(&up.fract()));
    }
    assert!(parts > 1, "some of them stand between two pixels");
}

#[cfg(test)]
#[path = "pill_pixels.rs"]
mod pill_pixels;
