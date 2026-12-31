//! A page that is taller than its room, and its bar (SoftLayout.cs `SoftBar`, `SoftScrollBar`).
//!
//! The arithmetic is in whole device pixels, of lengths that were made pixels when they entered the layout. A page
//! scrolls up and down; the bar stands at the page's End side, which [`crate::layout`] turns to the left for a
//! language read from the right.

use std::time::Duration;

use car_brand::motion;
use car_platform::ui::painter::Painter;
use car_platform::ui::{Colour, Pixels, Point, Rect, to_dips};

use crate::clock::{Clock, Glide, TRANSITION};
use crate::paint::{Body, Skin};
use crate::theme::{Appearance, Corner, Recipe, Theme, Token, mix};

mod turned;

/// The groove the pill runs in, how far in it lies, and what is free round it.
pub const TRACK_WIDTH: f32 = 12.0;
pub const PILL_INSET: f32 = 2.0;
pub const TRACK_MARGIN: f32 = 3.0;
/// What a page keeps free for its bar while there is one.
pub const GUTTER: f32 = TRACK_WIDTH + 2.0 * TRACK_MARGIN;
/// The pill is never shorter.
pub const LEAST_PILL: f32 = 32.0;
/// One line of the wheel: three are 99, as far as the panel's page goes for a notch.
pub const LINE: f32 = 33.0;
/// What is kept free round a control scrolled into view.
pub const REVEAL_ROOM: f32 = 16.0;
/// A press held on the groove goes on by a page this often, once it has begun to.
pub const HELD_EVERY: Duration = Duration::from_millis(50);

/// How long a press is held before it repeats, by Windows' keyboard delay (0 to 3), which the caller read.
pub fn held_after(keyboard_delay: u32) -> Duration {
    Duration::from_millis(250) * (keyboard_delay.min(3) + 1)
}

/// What the wheel is set to in Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wheel {
    Lines(u32),
    /// A screen at a time.
    Page,
}

impl Wheel {
    pub fn system() -> Self {
        match car_platform::ui::popup::wheel_lines() {
            u32::MAX => Self::Page,
            n => Self::Lines(n),
        }
    }
}

/// What shows of what there is, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extents {
    pub viewport: i32,
    pub extent: i32,
}

impl Extents {
    /// How far the page goes.
    pub fn range(self) -> i32 {
        (self.extent - self.viewport).max(0)
    }

    pub fn overflows(self) -> bool {
        self.range() > 0
    }

    pub fn clamp(self, offset: i32) -> i32 {
        offset.clamp(0, self.range())
    }

    /// Where the pill starts in a groove `track` long and how long it is, never under `least`.
    pub fn pill(self, track: i32, offset: i32, least: i32) -> (i32, i32) {
        let track = track.max(0);
        if track == 0 || !self.overflows() || self.viewport <= 0 {
            return (0, track);
        }
        let share = f64::from(track) * f64::from(self.viewport) / f64::from(self.extent);
        let length = (share.round_ties_even() as i32)
            .max(least.min(track))
            .min(track);
        let way = f64::from(track - length) * f64::from(self.clamp(offset));
        (
            (way / f64::from(self.range())).round_ties_even() as i32,
            length,
        )
    }

    /// The offset a pill `length` long at `start` in a groove `track` long stands for.
    pub fn offset_at(self, track: i32, length: i32, start: i32) -> i32 {
        let travel = track - length;
        if travel <= 0 || !self.overflows() {
            return 0;
        }
        let way = f64::from(self.range()) * f64::from(start.clamp(0, travel));
        (way / f64::from(travel)).round_ties_even() as i32
    }

    /// A page on: what shows, less a line that stays from the page before.
    pub fn page(self, line: i32) -> i32 {
        (self.viewport - line).max(line).max(1)
    }

    /// How far one message of the wheel goes; `delta` is Windows' (120 a notch, away from the reader positive).
    pub fn wheel(self, delta: i32, wheel: Wheel, line: i32) -> i32 {
        (self.turned(delta, wheel, line) as f64 / 120.0).round_ties_even() as i32
    }

    /// The offset that shows `top` to `bottom` with `room` round it, moving as little as it can; its top when it is
    /// taller than what shows.
    pub fn reveal(self, offset: i32, top: i32, bottom: i32, room: i32) -> i32 {
        let wanted = if bottom - top + 2 * room > self.viewport || top - room < offset {
            top - room
        } else if bottom + room > offset + self.viewport {
            bottom + room - self.viewport
        } else {
            offset
        };
        self.clamp(wanted)
    }
}

/// What the pointer does with the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Rest,
    /// The pointer is over it.
    Over,
    /// The pill is dragged, held `grip` pixels from its start.
    Pill { grip: i32 },
    /// The groove was pressed, before or after the pill, and pages that way while it is held.
    Groove { back: bool },
}

impl Hold {
    fn edge(self, theme: &Theme) -> Colour {
        let line = theme.colour(Token::Line);
        let towards = |amount| mix(line, theme.colour(Token::Muted), amount);
        match self {
            _ if theme.is_contrast() => self.pill(theme),
            Hold::Rest => line,
            Hold::Over | Hold::Groove { .. } => towards(0.35),
            Hold::Pill { .. } => towards(0.6),
        }
    }

    /// Its face: in the light the cards' own colour, or it is the brightest thing in the window, as the version's was (the
    /// maintainer, 2026-12-27); in the dark a step lighter than the cards, so that it is found in its groove.
    fn pill(self, theme: &Theme) -> Colour {
        theme.colour(match self {
            _ if theme.appearance() == Appearance::Dark => Token::Raised,
            _ if !theme.is_contrast() => Token::Card,
            Hold::Rest => Token::Muted,
            _ => Token::Accent,
        })
    }
}

/// A page's place, and its bar's.
#[derive(Clone, Debug)]
pub struct Scroller {
    pub(crate) native_page: bool,
    pub(crate) combo: bool,
    extents: Extents,
    offset: Glide<f32>,
    hold: Hold,
    /// Its edge on the way between two holds; None until it is first drawn, in the theme of the day.
    edge: Option<Glide<Colour>>,
    drawn_down: bool,
    scale: f32,
    /// What the wheel turned that was no whole pixel or row yet.
    rest: i64,
}

impl Default for Scroller {
    fn default() -> Self {
        Scroller {
            native_page: false,
            combo: false,
            extents: Extents::default(),
            offset: Glide::at(0.0),
            hold: Hold::Rest,
            edge: None,
            drawn_down: false,
            scale: 1.0,
            rest: 0,
        }
    }
}

impl Scroller {
    /// One router for a page, a list's two axes and the list under a combo.
    pub fn input(
        &mut self,
        clock: &Clock,
        track: Rect,
        across: bool,
        flow: crate::layout::Flow,
        pointer: Option<Point>,
        input: crate::controls::Input,
    ) -> bool {
        use crate::controls::Input;
        let held = matches!(self.hold, Hold::Pill { .. } | Hold::Groove { .. });
        if track.is_empty() || !self.extents.overflows() {
            self.release(false);
            return false;
        }
        let hit = track.grown(self.pixels(TRACK_MARGIN) as f32 / self.scale);
        let over = pointer.is_some_and(|p| {
            hit.contains(p) && (!self.combo || (p.y >= track.y && p.y < track.end_y()))
        });
        let length = self.pixels(if across { track.w } else { track.h });
        let at = pointer.map_or(0, |p| {
            self.pixels(if !across {
                p.y - track.y
            } else if flow == crate::layout::Flow::RightToLeft {
                track.end_x() - p.x
            } else {
                p.x - track.x
            })
        });
        match input {
            Input::Down(_) if over => self.press(clock, length, at),
            Input::Up(_) => self.release(over),
            Input::Move(_) => self.point(length, at, over),
            Input::Held if held => self.held(clock, length, at),
            Input::Lost | Input::Blur => {
                self.release(false);
                return false;
            }
            Input::Leave if !held => {
                self.release(false);
                return false;
            }
            _ => return false,
        }
        held || over
    }

    pub fn draw(
        &mut self,
        w: &crate::tree::Paint<'_, '_>,
        track: Pixels,
        ground: Colour,
        across: bool,
    ) {
        self.paint_axis(
            w.painter,
            w.skin,
            w.clock,
            track,
            ground,
            across.then_some(w.flow),
        )
    }
    /// The layout's word: how much there is and how much shows, at `scale`. The page stays where it was as far as
    /// there is still page there.
    pub fn set_extents(&mut self, extents: Extents, scale: f32) {
        let rescaled = f64::from(scale) / f64::from(self.scale);
        (self.extents, self.scale) = (extents, scale);
        let wanted = f64::from(self.offset.target());
        let kept = extents.clamp((wanted * rescaled).round_ties_even() as i32);
        if rescaled != 1.0 || kept as f32 != self.offset.target() {
            self.offset.jump(kept as f32);
        }
    }

    pub(crate) fn rows(&mut self, e: Extents, scale: f32) {
        self.scale = scale;
        self.set_extents(e, scale);
    }
    pub fn extents(&self) -> Extents {
        self.extents
    }

    pub fn hold(&self) -> Hold {
        self.hold
    }

    /// How far the page has gone, in whole pixels, as it is drawn now.
    pub fn offset(&self, clock: &Clock) -> i32 {
        self.extents
            .clamp(self.offset.value(clock).round_ties_even() as i32)
    }

    /// Where it is going: what the next wheel notch starts from.
    pub fn target(&self) -> i32 {
        self.offset.target() as i32
    }

    fn pixels(&self, dips: f32) -> i32 {
        (dips * self.scale).round_ties_even() as i32
    }

    /// Goes to `offset`, or as near as the page goes.
    pub fn go(&mut self, clock: &Clock, offset: i32) {
        self.offset
            .go(clock, self.extents.clamp(offset) as f32, TRANSITION);
    }

    /// Is at `offset` at once.
    pub fn jump(&mut self, offset: i32) {
        self.offset.jump(self.extents.clamp(offset) as f32);
    }

    /// For a picture: as `notches` of the wheel down from the top leave it, three lines each, the last of them `into` its
    /// glide where that is said (a render job's `scroll`).
    pub fn notched(&mut self, notches: u32, into: Option<Duration>) {
        let line = self.pixels(LINE);
        self.jump(0);
        for notch in 1..=notches {
            let from = self.target();
            let to = from + self.extents.wheel(-120, Wheel::Lines(3), line);
            let to = self.extents.clamp(to);
            let at = into.filter(|_| notch == notches).map_or(1.0, |into| {
                motion::ease(into.as_secs_f64() / TRANSITION.as_secs_f64())
            });
            let part = f64::from(to - from) * at;
            self.jump(from + part.round_ties_even() as i32);
        }
    }

    /// A page on or back. A press of its own glides; one repeated while held is there at once, or the pill would lag
    /// behind.
    pub fn page(&mut self, clock: &Clock, back: bool, repeated: bool) {
        let step = if self.native_page {
            self.extents.viewport
        } else {
            self.extents.page(self.pixels(LINE))
        };
        let to = self.target() + if back { -step } else { step };
        if repeated || self.native_page {
            self.jump(to);
        } else {
            self.go(clock, to);
        }
    }

    /// Shows what lies from `top` to `bottom` of the page: what the keyboard went to.
    pub fn reveal(&mut self, clock: &Clock, top: i32, bottom: i32) {
        let room = self.pixels(REVEAL_ROOM);
        let to = self.extents.reveal(self.target(), top, bottom, room);
        self.go(clock, to);
    }

    /// Where the pill is in a groove `track` pixels long: its start and its length.
    fn pill(&self, clock: &Clock, track: i32) -> (i32, i32) {
        let inset = self.pixels(PILL_INSET);
        let room = track - 2 * inset;
        let (start, length) = self
            .extents
            .pill(room, self.offset(clock), self.pixels(LEAST_PILL));
        (inset + start, length)
    }

    /// The pointer went down `at` pixels along a groove `track` long.
    pub fn press(&mut self, clock: &Clock, track: i32, at: i32) {
        let (start, length) = self.pill(clock, track);
        self.hold = if at < start {
            Hold::Groove { back: true }
        } else if at >= start + length {
            Hold::Groove { back: false }
        } else {
            self.jump(self.offset(clock));
            Hold::Pill { grip: at - start }
        };
        if let Hold::Groove { back } = self.hold {
            self.page(clock, back, false);
        }
    }

    /// The groove is still held and [`held_after`], then [`HELD_EVERY`], has passed: another page, until the pill is
    /// under the pointer.
    pub fn held(&mut self, clock: &Clock, track: i32, at: i32) {
        if let Hold::Groove { back } = self.hold {
            let (start, length) = self.pill(clock, track);
            if if back {
                at < start
            } else {
                at >= start + length
            } {
                self.page(clock, back, true);
            }
        }
    }

    /// The pointer moved to `at` along the groove; `over`: it is on the bar.
    pub fn point(&mut self, track: i32, at: i32, over: bool) {
        match self.hold {
            Hold::Pill { grip } => {
                let inset = self.pixels(PILL_INSET);
                let room = track - 2 * inset;
                let (_, length) = self.extents.pill(room, 0, self.pixels(LEAST_PILL));
                self.jump(self.extents.offset_at(room, length, at - grip - inset));
            }
            Hold::Groove { .. } => {}
            Hold::Rest | Hold::Over => self.hold = if over { Hold::Over } else { Hold::Rest },
        }
    }

    /// The button came up, the pointer `over` the bar or not.
    pub fn release(&mut self, over: bool) {
        self.hold = if over { Hold::Over } else { Hold::Rest };
    }

    /// Draws the bar in `track`, a groove cut into `ground`.
    pub fn paint(
        &mut self,
        painter: &Painter<'_>,
        skin: &Skin,
        clock: &Clock,
        track: Pixels,
        ground: Colour,
    ) {
        self.paint_axis(painter, skin, clock, track, ground, None)
    }

    fn paint_axis(
        &mut self,
        painter: &Painter<'_>,
        skin: &Skin,
        clock: &Clock,
        track: Pixels,
        ground: Colour,
        across: Option<crate::layout::Flow>,
    ) {
        if !self.extents.overflows() || track.w <= 0 || track.h <= 0 {
            return;
        }
        let theme = skin.theme();
        let boxed = |pixels: Pixels| {
            let dips = |length| to_dips(length, painter.scale());
            Rect::new(
                dips(pixels.x),
                dips(pixels.y),
                dips(pixels.w),
                dips(pixels.h),
            )
        };
        let groove = boxed(track);
        skin.body(
            painter,
            groove,
            Body {
                corner: Corner::Round,
                fill: theme.deeper(ground),
                edge: theme.colour(Token::Line),
                depth: Some(Recipe::Inset),
            },
        );
        let inset = self.pixels(PILL_INSET);
        let (start, length) = self.pill(clock, if across.is_some() { track.w } else { track.h });
        let pill = if let Some(flow) = across {
            let x = if flow == crate::layout::Flow::RightToLeft {
                track.w - start - length
            } else {
                start
            };
            boxed(Pixels::new(
                track.x + x,
                track.y + inset,
                length,
                track.h - 2 * inset,
            ))
        } else {
            boxed(Pixels::new(
                track.x + inset,
                track.y + start,
                track.w - 2 * inset,
                length,
            ))
        };
        let wanted = self.hold.edge(theme);
        let edge = self.edge.get_or_insert(Glide::at(wanted));
        let down = matches!(self.hold, Hold::Pill { .. });
        if self.combo || theme.is_contrast() {
            edge.jump(wanted)
        } else {
            edge.go(
                clock,
                wanted,
                if down != self.drawn_down {
                    crate::clock::PRESS
                } else {
                    TRANSITION
                },
            );
        }
        self.drawn_down = down;
        skin.pill(
            painter,
            groove,
            pill,
            Body {
                corner: Corner::Round,
                fill: self.hold.pill(theme),
                edge: edge.value(clock),
                depth: None,
            },
        );
    }

    /// Where along a groove that starts at `track` a point falls, in pixels.
    pub fn along(&self, track: Rect, at: Point) -> i32 {
        self.pixels(at.y - track.y)
    }
}

#[cfg(test)]
#[path = "scroll_tests.rs"]
mod looks;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Motion, Pace};

    const HALF: Extents = Extents {
        viewport: 200,
        extent: 1000,
    };

    #[test]
    fn the_pill_is_the_share_that_shows_and_reaches_both_ends() {
        assert_eq!(HALF.pill(200, 0, 32), (0, 40));
        assert_eq!(HALF.pill(200, 800, 32), (160, 40));
        assert_eq!(HALF.pill(200, 9999, 32), (160, 40));
        assert_eq!(
            HALF.pill(100, 800, 32),
            (68, 32),
            "never too short to take hold of"
        );
        assert_eq!(HALF.pill(20, 400, 32), (0, 20));
        let all = Extents {
            viewport: 200,
            extent: 200,
        };
        assert_eq!(all.pill(200, 5, 32), (0, 200));
        for start in 0..=160 {
            let offset = HALF.offset_at(200, 40, start);
            assert_eq!(HALF.pill(200, offset, 32).0, start);
        }
    }

    #[test]
    fn the_wheel_goes_as_far_as_windows_is_set_to() {
        assert_eq!(HALF.wheel(-120, Wheel::Lines(3), 33), 99);
        assert_eq!(HALF.wheel(120, Wheel::Lines(1), 33), -33);
        assert_eq!(HALF.wheel(-40, Wheel::Lines(3), 33), 33, "a fine wheel");
        assert_eq!(HALF.wheel(-120, Wheel::Page, 33), 167);
        assert_eq!(HALF.wheel(-120, Wheel::Lines(0), 33), 0);
    }

    #[test]
    fn what_the_keyboard_goes_to_is_shown_with_as_little_as_it_takes() {
        assert_eq!(HALF.reveal(100, 150, 180, 16), 100);
        assert_eq!(HALF.reveal(100, 105, 135, 16), 89);
        assert_eq!(HALF.reveal(100, 280, 310, 16), 126);
        assert_eq!(
            HALF.reveal(100, 400, 700, 16),
            384,
            "its top, when it is too tall"
        );
        assert_eq!(HALF.reveal(0, 0, 20, 16), 0);
        assert_eq!(HALF.reveal(0, 980, 1000, 16), 800);
    }

    fn scroller() -> (Scroller, Clock) {
        let mut made = Scroller::default();
        made.set_extents(HALF, 1.0);
        (made, Clock::new(Motion::All))
    }

    #[test]
    fn the_whole_gutter_answers_and_both_directions_reach_the_end() {
        use crate::{controls::Input, layout::Flow};
        // SoftLayout.cs:554-567,755-761,801-835. 204 less two insets gives 200.
        for flow in [Flow::LeftToRight, Flow::RightToLeft] {
            let (mut bar, clock) = scroller();
            let track = Rect::new(3., 3., 204., 12.);
            let p = |x| {
                Point::new(
                    if flow == Flow::LeftToRight {
                        x
                    } else {
                        210. - x
                    },
                    1.,
                )
            };
            let mut tell = |x, input: fn(Point) -> Input| {
                assert!(bar.input(&clock, track, true, flow, Some(p(x)), input(p(x))));
                (bar.hold(), bar.target())
            };
            assert_eq!(tell(15., Input::Move).0, Hold::Over);
            assert_eq!(tell(15., Input::Down).0, Hold::Pill { grip: 10 });
            assert_eq!(tell(175., Input::Move).1, 800);
            assert_eq!(tell(175., Input::Up).0, Hold::Over);
            assert!(!bar.wheel(&clock, -120, Wheel::Page));
        }
    }
    #[test]
    fn thumb_edge_uses_the_two_soft_bar_tints() {
        use crate::theme::{Appearance, Design};
        // SoftLayout.cs:645-657.
        for design in Design::ALL {
            for a in [Appearance::Light, Appearance::Dark] {
                let t = Theme::new(a, design, None);
                for (hold, amount) in [(Hold::Over, 0.35), (Hold::Pill { grip: 0 }, 0.6)] {
                    assert_eq!(
                        hold.edge(&t),
                        mix(t.colour(Token::Line), t.colour(Token::Muted), amount)
                    );
                }
            }
        }
    }

    #[test]
    fn notches_add_up_while_the_page_is_still_on_its_way() {
        let (mut page, clock) = scroller();
        assert!(page.wheel(&clock, -120, Wheel::Lines(3)));
        clock.tick(Duration::from_millis(50));
        assert!(page.offset(&clock) > 0 && page.offset(&clock) < 99);
        assert!(page.wheel(&clock, -120, Wheel::Lines(3)));
        assert_eq!(page.target(), 198);
        clock.tick(Duration::from_secs(1));
        assert_eq!(page.offset(&clock), 198);
        page.jump(800);
        assert!(
            !page.wheel(&clock, -120, Wheel::Lines(3)),
            "the end is the end"
        );
    }

    #[test]
    fn a_dragged_pill_stays_under_the_pointer() {
        let (mut page, clock) = scroller();
        // A groove of 204 leaves the pill 200 to run in.
        page.press(&clock, 204, 12);
        assert_eq!(page.hold(), Hold::Pill { grip: 10 });
        page.point(204, 92, false);
        assert_eq!(page.offset(&clock), 400);
        assert_eq!(clock.take_pace(), Pace::Still, "a drag does not glide");
        page.point(204, 9000, false);
        assert_eq!(page.offset(&clock), 800);
        page.release(false);
        assert_eq!(page.hold(), Hold::Rest);
    }

    #[test]
    fn a_press_beside_the_pill_pages_until_the_pill_is_there() {
        let (mut page, clock) = scroller();
        page.press(&clock, 204, 100);
        assert_eq!(page.hold(), Hold::Groove { back: false });
        clock.tick(Duration::from_secs(1));
        assert_eq!(page.offset(&clock), 167);
        for _ in 0..20 {
            page.held(&clock, 204, 100);
        }
        let (start, length) = page.pill(&clock, 204);
        assert!(
            (start..start + length).contains(&100),
            "it ran past the pointer"
        );
        assert_eq!(held_after(1), Duration::from_millis(500));
    }

    #[test]
    fn a_page_that_grows_shorter_or_larger_keeps_its_place() {
        let (mut page, clock) = scroller();
        page.jump(700);
        page.set_extents(HALF, 1.0);
        assert_eq!(page.offset(&clock), 700);
        let shorter = Extents {
            viewport: 200,
            extent: 500,
        };
        page.set_extents(shorter, 1.0);
        assert_eq!(page.offset(&clock), 300);
        let twice = Extents {
            viewport: 400,
            extent: 1000,
        };
        page.set_extents(twice, 2.0);
        assert_eq!(page.offset(&clock), 600);
    }
}
