//! How far something has come (InstallerWindow.cs `InstallerBar`) and how much is left of something (AdvancedMeter.cs
//! `AccountMeter`): a groove with the accent in it from its start.

use std::time::Duration;

use car_platform::ui::{Pixels, Rect, to_dips};

use super::{Access, Kind, Value, exact, off};
use crate::clock::{Clock, Glide, Motion, TRANSITION};
use crate::layout::{Measuring, Widths};
use crate::paint::Body;
use crate::theme::{Corner, Recipe, Token, hairline};
use crate::tree::{Change, Paint, Widget};

/// How fast the bar closes on where the work is: most of a gap in this many seconds, and never slower than this much of
/// the bar in one.
const CLOSING: f64 = 0.08;
const SLOWEST: f64 = 0.4;
/// The way to the whole bar takes no longer than this.
pub const FINISH: Duration = Duration::from_millis(400);
/// Where nothing may move the bar is drawn again this often, however often it is told.
pub const STILL: Duration = Duration::from_millis(1000);

/// How long the bar takes across `gap`: a curve that flattens until it would be slower than [`SLOWEST`], and a line.
fn way(gap: f64) -> f64 {
    let bend = SLOWEST * CLOSING;
    if gap <= bend {
        gap / SLOWEST
    } else {
        CLOSING * (gap / bend).ln() + bend / SLOWEST
    }
}

/// What is left of `gap` after `seconds`.
fn left(gap: f64, seconds: f64) -> f64 {
    let bend = SLOWEST * CLOSING;
    if gap <= bend {
        return (gap - SLOWEST * seconds).max(0.0);
    }
    let curve = CLOSING * (gap / bend).ln();
    if seconds < curve {
        gap * (-seconds / CLOSING).exp()
    } else {
        (bend - SLOWEST * (seconds - curve)).max(0.0)
    }
}

/// A run's progress. It never goes back.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    name: String,
    value: f64,
    from: f64,
    began: Duration,
    /// Runs as long as the bar does, to say that it wants the next frame.
    run: Glide<f32>,
    /// Where nothing moves: what is drawn, and when it was drawn so.
    held: Option<(f64, Duration)>,
}

impl Progress {
    pub fn new(name: impl Into<String>) -> Progress {
        Progress {
            name: name.into(),
            value: 0.0,
            from: 0.0,
            began: Duration::ZERO,
            run: Glide::at(1.0),
            held: None,
        }
    }

    pub fn value(&self) -> f64 {
        self.value
    }

    /// What the bar shows now.
    pub fn shown(&self, clock: &Clock) -> f64 {
        if let Some((held, _)) = self.held {
            return held;
        }
        if !self.run.moves(clock) {
            return self.value;
        }
        self.run.value(clock);
        let gone = clock.now().saturating_sub(self.began).as_secs_f64();
        self.value - left(self.value - self.from, gone)
    }

    /// An unseen window needs neither a glide nor a deferred redraw.
    pub fn snap(&mut self, value: f64) {
        self.value = self.value.max(value.min(1.0));
        self.held = None;
        self.run.jump(1.0);
    }

    /// The work is at `value` (0 to 1).
    pub fn set(&mut self, clock: &Clock, value: f64) -> Option<Change> {
        let value = value.clamp(0.0, 1.0);
        if value.is_nan() || value <= self.value + 0.0001 {
            return None;
        }
        let from = self.shown(clock);
        self.value = value;
        self.follow(clock, from, Duration::MAX)
    }

    /// The run ended well: the bar goes to its end. It is there once [`Progress::is_moving`] says no, [`FINISH`] from
    /// now at the latest, and the next page waits for that.
    pub fn finish(&mut self, clock: &Clock) -> Option<Change> {
        let from = self.shown(clock);
        self.value = 1.0;
        self.held = None;
        if from >= 1.0 {
            return None;
        }
        self.follow(clock, from, FINISH);
        self.held = None;
        Some(Change::Look)
    }

    pub fn is_moving(&self, clock: &Clock) -> bool {
        self.run.moves(clock)
    }

    fn follow(&mut self, clock: &Clock, from: f64, most: Duration) -> Option<Change> {
        if clock.motion() == Motion::Nothing {
            let now = clock.now();
            let due = self
                .held
                .is_none_or(|(_, then)| now.saturating_sub(then) >= STILL);
            if due {
                self.held = Some((self.value, now));
            }
            return due.then_some(Change::Look);
        }
        self.held = None;
        self.from = from;
        self.began = clock.now();
        self.run = Glide::at(0.0);
        let takes = Duration::from_secs_f64(way(self.value - from)).min(most);
        self.run.go(clock, 1.0, takes);
        Some(Change::Look)
    }

    /// Where nothing may move and the bar was told more than it shows: when to call [`Progress::catch_up`].
    pub fn wakes(&self) -> Option<Duration> {
        let (held, then) = self.held?;
        (held < self.value).then_some(then + STILL)
    }

    pub fn catch_up(&mut self, clock: &Clock) -> Option<Change> {
        let from = self.shown(clock);
        self.wakes()
            .filter(|due| clock.now() >= *due)
            .and_then(|_| self.follow(clock, from, Duration::MAX))
    }

    /// The whole per cent it shows, which is said when it changes.
    pub fn percent(&self, clock: &Clock) -> u8 {
        (self.shown(clock) * 100.0).round() as u8
    }

    pub fn access(&self) -> Access<'_> {
        let percent = (self.value * 100.0).round() as u8;
        Access::shown(Kind::Progress, &self.name, Value::Percent(percent))
    }
}

/// `pixels` as a rectangle of the painter's.
fn dips(pixels: Pixels, scale: f32) -> Rect {
    let to = |length| to_dips(length, scale);
    Rect::new(to(pixels.x), to(pixels.y), to(pixels.w), to(pixels.h))
}

/// The first `width` pixels of `groove` from the side it is read from.
fn filled(with: &Paint<'_, '_>, groove: Pixels, width: i32) -> Rect {
    let scale = with.painter.scale();
    let room = dips(groove, scale);
    let part = Rect::new(0.0, 0.0, to_dips(width, scale), room.h);
    with.flow.place(part, room.w).moved(room.x, room.y)
}

impl Widget for Progress {
    fn name(&self) -> &str {
        &self.name
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.skin.well(with.painter, rect, Corner::Round, false);
        let groove = with.painter.pixels(rect);
        let width = (f64::from(groove.w) * self.shown(with.clock)).round_ties_even() as i32;
        if width > 0 {
            let bar = filled(with, groove, width.max(groove.h));
            let accent = with.skin.colour(Token::Accent);
            if let Some(bar) = off(with, bar, bar.h / 2.0) {
                with.painter
                    .clipped(rect, |painter| painter.fill_shape(&bar, accent));
            }
        }
    }
}

/// From this much used on, the bar warns.
pub const WARN_AT: f64 = 90.0;
const WIDTH: f32 = 120.0;
const HEIGHT: f32 = 8.0;

/// How much of an allowance is left. The bar is what is left; without a reading the groove is empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Meter {
    name: String,
    used: Option<f64>,
    share: Glide<f32>,
}

/// What is left of `used`, both of a hundred.
fn left_of(used: Option<f64>) -> f32 {
    used.map_or(0.0, |used| (100.0 - used.clamp(0.0, 100.0)) as f32)
}

impl Meter {
    pub fn new(name: impl Into<String>, used: Option<f64>) -> Meter {
        let used = used.filter(|used| used.is_finite() && *used >= 0.0);
        Meter {
            name: name.into(),
            used,
            share: Glide::at(left_of(used)),
        }
    }

    /// Another reading; the bar goes there from what it showed. One that has none now is simply empty.
    pub fn set(&mut self, clock: &Clock, used: Option<f64>) -> Option<Change> {
        let used = used.filter(|used| used.is_finite() && *used >= 0.0);
        if used == self.used {
            return None;
        }
        self.used = used;
        if used.is_some() {
            self.share.go(clock, left_of(used), TRANSITION);
        } else {
            self.share.jump(0.0);
        }
        Some(Change::Look)
    }

    /// The whole per cent left, as the words beside it say it: nothing only where nothing is left.
    pub fn left(&self) -> Option<u8> {
        self.used.map(|used| {
            100 - if used >= 100.0 {
                100
            } else {
                used.floor() as u8
            }
        })
    }

    pub fn warns(&self) -> bool {
        self.used.is_some_and(|used| used >= WARN_AT)
    }

    pub fn access(&self) -> Access<'_> {
        let value = self.left().map_or(Value::None, Value::Percent);
        Access::shown(Kind::Meter, &self.name, value)
    }
}

/// How many pixels of a groove `inner` wide and `tall` tall hold `share` of a hundred: any at all is as wide as it is
/// tall.
pub fn bar(share: f64, inner: i32, tall: i32) -> i32 {
    if share <= 0.0 || inner <= 0 {
        return 0;
    }
    let width = (f64::from(inner) * share.min(100.0) / 100.0).round_ties_even() as i32;
    width.max(tall).min(inner)
}

impl Widget for Meter {
    fn name(&self) -> &str {
        &self.name
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let width = exact(WIDTH, with.scale);
        Widths {
            least: width,
            ideal: width,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        exact(HEIGHT, with.scale)
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let (skin, painter) = (with.skin, with.painter);
        let scale = painter.scale();
        let theme = skin.theme();
        // The last pixel each way stays free, as in the C# window.
        let whole = painter.pixels(rect);
        let track = Pixels::new(whole.x, whole.y, whole.w - 1, whole.h - 1);
        let tone = theme.colour(if self.warns() {
            Token::Warning
        } else {
            Token::Accent
        });
        skin.body(
            painter,
            dips(track, scale),
            Body {
                corner: Corner::Round,
                fill: theme.deeper(theme.colour(Token::Card)),
                edge: if self.warns() {
                    tone
                } else {
                    theme.colour(Token::Line)
                },
                depth: Some(Recipe::Inset),
            },
        );
        let line = (hairline(scale) * scale).round() as i32;
        let groove = Pixels::new(
            track.x + line,
            track.y + line,
            track.w - 2 * line,
            track.h - 2 * line,
        );
        let share = f64::from(self.share.value(with.clock));
        let width = bar(share, groove.w, groove.h);
        if width > 0 {
            let bar = filled(with, groove, width);
            skin.fill(painter, bar, Corner::Round, tone);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::Pace;

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn the_bar_closes_as_the_c_sharp_one_does() {
        // InstallerProgress.Glide, a step each sixteen thousandths of a second.
        for to in [0.02, 0.1, 0.5, 1.0] {
            let (mut shown, mut seconds) = (0.0f64, 0.0);
            while shown < to {
                let gap: f64 = to - shown;
                let step = (gap * (1.0 - (-0.016f64 / CLOSING).exp())).max(SLOWEST * 0.016);
                shown = if step >= gap - 0.0005 {
                    to
                } else {
                    shown + step
                };
                seconds += 0.016;
                let ours = to - left(to, seconds);
                assert!(
                    (ours - shown).abs() < 0.012,
                    "{to} at {seconds}: {ours} {shown}"
                );
            }
            assert!(
                (way(to) - seconds).abs() < 0.03,
                "{to}: {} {seconds}",
                way(to)
            );
        }
    }

    #[test]
    fn it_never_goes_back_and_ends_where_the_work_is() {
        let clock = Clock::new(Motion::All);
        let mut bar = Progress::new("");
        assert_eq!(bar.set(&clock, 0.5), Some(Change::Look));
        assert_eq!(bar.set(&clock, 0.4), None);
        assert_eq!(bar.set(&clock, f64::NAN), None);
        let mut last = 0.0;
        for at in (0..600).step_by(16) {
            clock.tick(ms(at));
            if at == 48 {
                bar.set(&clock, 0.7);
            }
            let shown = bar.shown(&clock);
            assert!(shown >= last && shown <= 0.7, "{at}: {shown}");
            last = shown;
        }
        assert_eq!(last, 0.7);
        clock.take_pace();
        bar.shown(&clock);
        assert_eq!(clock.take_pace(), Pace::Still);
        bar.finish(&clock);
        assert!(bar.is_moving(&clock));
        clock.tick(clock.now() + FINISH);
        assert_eq!((bar.shown(&clock), bar.is_moving(&clock)), (1.0, false));
    }

    #[test]
    fn where_nothing_moves_it_jumps_once_a_second() {
        let clock = Clock::new(Motion::Nothing);
        let mut bar = Progress::new("");
        bar.set(&clock, 0.1);
        assert_eq!(bar.shown(&clock), 0.1);
        clock.tick(ms(500));
        assert_eq!(bar.set(&clock, 0.3), None);
        assert_eq!((bar.shown(&clock), bar.wakes()), (0.1, Some(ms(1000))));
        assert_eq!(bar.catch_up(&clock), None);
        clock.tick(ms(1000));
        assert_eq!(bar.catch_up(&clock), Some(Change::Look));
        assert_eq!((bar.shown(&clock), bar.wakes()), (0.3, None));
        bar.finish(&clock);
        assert_eq!(bar.shown(&clock), 1.0, "its end is not kept back");
        assert_eq!(clock.take_pace(), Pace::Still);
    }

    #[test]
    fn a_meter_shows_what_is_left() {
        // The share, the groove, and the pixels of it.
        for (share, inner, tall, wide) in [
            (0.0, 118, 5, 0),
            (0.4, 118, 5, 5),
            (50.0, 118, 5, 59),
            (100.0, 118, 5, 118),
            (140.0, 118, 5, 118),
            (50.0, 0, 5, 0),
        ] {
            assert_eq!(bar(share, inner, tall), wide, "{share}");
        }
        for (used, left, warns) in [
            (None, None, false),
            (Some(-1.0), None, false),
            (Some(0.0), Some(100), false),
            (Some(89.9), Some(11), false),
            (Some(90.0), Some(10), true),
            (Some(99.6), Some(1), true),
            (Some(120.0), Some(0), true),
        ] {
            let meter = Meter::new("", used);
            assert_eq!((meter.left(), meter.warns()), (left, warns), "{used:?}");
        }
        let clock = Clock::new(Motion::All);
        let mut meter = Meter::new("", Some(20.0));
        meter.set(&clock, Some(60.0));
        clock.tick(ms(60));
        let going = meter.share.value(&clock);
        assert!(going > 40.0 && going < 80.0, "{going}");
        meter.set(&clock, None);
        assert_eq!(meter.share.value(&clock), 0.0);
    }
}
