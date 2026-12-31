//! The one animation clock of a process (SoftTheme.cs `Motion` and `Transition`, Marks.cs; WINDOW-DESIGN.md 3.10).
//!
//! The caller says what time it is ([`Clock::tick`]); everything that moves asks this clock where it stands, and by
//! asking says that it wants to be drawn again ([`Clock::take_pace`]). Nothing asks, nothing wakes: a window at rest
//! has no timer. Where a light is in its breath is a function of the clock's time alone, so every light of a process
//! breathes as one, whenever it was first drawn.
//!
//! What may move is one value, not several switches: everything; only what answers the reader once (a glide between two
//! looks), while the PC saves its battery or is locked; or nothing, where the reader or a contrast theme asked for
//! stillness.

use std::cell::Cell;
use std::ops::{Add, Mul, Sub};
use std::time::Duration;

use car_brand::light::{self, Glow};
use car_brand::motion;

use crate::theme::{Design, mix};
use car_platform::ui::Colour;

/// How long one look takes to become another, and a pressed button to go down.
pub const TRANSITION: Duration = Duration::from_millis(160);
pub const PRESS: Duration = Duration::from_millis(80);
/// How often a breathing light is drawn: thirty times a second, which a breath of four seconds does not show.
pub const BREATH: Duration = Duration::from_millis(33);

/// What may move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    All,
    /// What answers the reader once, and nothing that goes on by itself.
    OnceOnly,
    Nothing,
}

/// What the caller knows of the reader's wishes and the PC's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quiet {
    /// The product's own setting for less motion.
    pub reduced: bool,
    /// Windows' animation effects are off.
    pub animations_off: bool,
    pub contrast: bool,
    /// Nobody can see the window: it is hidden, minimised or covered.
    pub unseen: bool,
    pub battery_saver: bool,
    pub locked: bool,
}

impl Motion {
    pub fn of(quiet: Quiet) -> Motion {
        if quiet.reduced || quiet.animations_off || quiet.contrast || quiet.unseen {
            Motion::Nothing
        } else if quiet.battery_saver || quiet.locked {
            Motion::OnceOnly
        } else {
            Motion::All
        }
    }
}

/// When the next frame is wanted. A later one is a sooner one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pace {
    /// Nothing moves: sleep until a message comes.
    #[default]
    Still,
    /// A breath: [`BREATH`] from now is soon enough.
    Breath,
    /// A glide: with the screen's next frame.
    Frame,
}

/// Where its time comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Running,
    /// A picture's: one moment, for ever.
    Moment,
}

/// The time, as the process's windows see it.
#[derive(Debug)]
pub struct Clock {
    now: Cell<Duration>,
    /// Where the lights are in their breath, where that is not now: a picture's are said apart.
    light: Cell<Option<Duration>>,
    motion: Cell<Motion>,
    // Input is shared by the owner's controls and its floating layers.
    pub(crate) hide_focus: std::rc::Rc<Cell<bool>>,
    /// How often everything was stopped: a glide begun before the last time is over.
    stops: Cell<u32>,
    asked: Cell<Pace>,
    ambient: Cell<Duration>,
    pub(crate) layer: std::cell::RefCell<Option<Box<crate::days::Layer>>>,
    source: Source,
}

impl Clock {
    /// A clock at nought.
    pub fn new(motion: Motion) -> Clock {
        Clock {
            now: Cell::new(Duration::ZERO),
            light: Cell::new(None),
            motion: Cell::new(motion),
            hide_focus: Default::default(),
            stops: Cell::new(0),
            asked: Cell::new(Pace::Still),
            ambient: Cell::new(Duration::ZERO),
            layer: Default::default(),
            source: Source::Running,
        }
    }

    /// A nested menu starts its own fade but a press there still hides the
    /// owner's keyboard ring. Only the cue survives after the menu closes.
    pub fn for_menu(&self) -> Self {
        Self {
            hide_focus: self.hide_focus.clone(),
            ..Self::new(self.motion())
        }
    }

    /// A clock that stands at `moment`, for a picture: lights are where they are then, every glide is over, and
    /// nothing asks to be drawn again.
    pub fn at_moment(moment: Duration) -> Clock {
        Clock {
            now: Cell::new(moment),
            ambient: Cell::new(moment),
            source: Source::Moment,
            ..Clock::new(Motion::All)
        }
    }

    /// It is `now`, since the clock began. Time does not go back, and a picture's does not go on.
    pub fn tick(&self, now: Duration) {
        if self.source == Source::Running {
            if self.motion() == Motion::All {
                self.ambient
                    .set(self.ambient.get() + now.saturating_sub(self.now()));
            }
            self.now.set(self.now.get().max(now));
        }
    }

    /// For a picture: the lights are where they are at `at`, whatever the time is (a render job's `light`).
    pub fn set_light(&self, at: Duration) {
        self.light.set(Some(at));
    }

    pub(crate) fn light_pinned(&self) -> bool {
        self.light.get().is_some()
    }

    pub fn now(&self) -> Duration {
        self.now.get()
    }

    /// Time on the shared clock with battery and lock holds taken out.
    pub fn ambient(&self) -> Duration {
        self.ambient.get()
    }

    pub fn motion(&self) -> Motion {
        self.motion.get()
    }

    /// What may move from now on. What is on its way when nothing may is there at once, and stays there when things
    /// may move again. A frame it asked for before is still wanted: it is the one that shows it there.
    pub fn set_motion(&self, motion: Motion) {
        if motion == Motion::Nothing && self.motion.get() != Motion::Nothing {
            self.ambient.set(Duration::ZERO);
            crate::days::stop(self);
            self.stops.set(self.stops.get().wrapping_add(1));
        }
        self.motion.set(motion);
    }

    pub(crate) fn ask(&self, pace: Pace) {
        if self.source == Source::Running {
            self.asked.set(self.asked.get().max(pace));
        }
    }

    /// What was asked for since this was last called: when to draw next.
    pub fn take_pace(&self) -> Pace {
        self.asked.take()
    }

    /// Runs `draw`, and says whether anything in it wants to be drawn again.
    pub fn asks<R>(&self, draw: impl FnOnce() -> R) -> (R, bool) {
        let before = self.asked.take();
        let answer = draw();
        let asked = self.asked.get();
        self.asked.set(asked.max(before));
        (answer, asked != Pace::Still)
    }

    /// Whether a glide moves at all.
    pub(crate) fn glides(&self) -> bool {
        self.source == Source::Running && self.motion.get() != Motion::Nothing
    }

    /// Where the light of `state` (car-brand's name of it) is in its breath; None for a light that is out. A light
    /// that may not move rests.
    pub fn glow(&self, state: &str, design: Design) -> Option<Glow> {
        let still = self.motion.get() != Motion::All;
        let glow = light::glow(
            Some(state),
            self.light.get().unwrap_or(self.now()).as_secs_f64() * 1000.0,
            still,
            Some(design.name()),
        )
        .ok()
        .flatten();
        if light::glow_moves(Some(state), still) {
            self.ask(Pace::Breath);
        }
        glow
    }
}

/// Something with places in between.
pub trait Between: Copy + PartialEq {
    fn between(from: Self, to: Self, amount: f64) -> Self;
}

impl Between for f32 {
    fn between(from: f32, to: f32, amount: f64) -> f32 {
        from.add(to.sub(from).mul(amount as f32))
    }
}

impl Between for Colour {
    fn between(from: Colour, to: Colour, amount: f64) -> Colour {
        mix(from, to, amount)
    }
}

impl<T: Between, const N: usize> Between for [T; N] {
    fn between(from: [T; N], to: [T; N], amount: f64) -> [T; N] {
        std::array::from_fn(|at| T::between(from[at], to[at], amount))
    }
}

/// A value on its way to another along the brand's curve: a fill that warms under the pointer, a page that scrolls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glide<T> {
    to: T,
    way: Way<T>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Way<T> {
    There,
    From {
        from: T,
        began: Duration,
        takes: Duration,
        /// [`Clock::stops`] when it began.
        stops: u32,
    },
}

impl<T: Between> Glide<T> {
    pub fn at(value: T) -> Glide<T> {
        Glide {
            to: value,
            way: Way::There,
        }
    }

    /// Where it is going.
    pub fn target(&self) -> T {
        self.to
    }

    /// Goes to `to` in `takes`, from what shows now: a pointer that leaves half way turns it round half way.
    pub fn go(&mut self, clock: &Clock, to: T, takes: Duration) {
        if to == self.to {
            return;
        }
        let from = self.value(clock);
        self.to = to;
        self.way = if clock.glides() && !takes.is_zero() && from != to {
            clock.ask(Pace::Frame);
            Way::From {
                from,
                began: clock.now(),
                takes,
                stops: clock.stops.get(),
            }
        } else {
            Way::There
        };
    }

    /// Is at `to` at once.
    pub fn jump(&mut self, to: T) {
        *self = Glide::at(to);
    }

    /// Whether it is still on its way.
    pub fn moves(&self, clock: &Clock) -> bool {
        match self.way {
            Way::There => false,
            Way::From {
                began,
                takes,
                stops,
                ..
            } => {
                clock.glides()
                    && stops == clock.stops.get()
                    && clock.now().saturating_sub(began) < takes
            }
        }
    }

    /// Where it is now; while it is on its way, that it wants the next frame.
    pub fn value(&self, clock: &Clock) -> T {
        match self.way {
            Way::From {
                from, began, takes, ..
            } if self.moves(clock) => {
                clock.ask(Pace::Frame);
                let gone = clock.now().saturating_sub(began).as_secs_f64() / takes.as_secs_f64();
                T::between(from, self.to, motion::ease(gone))
            }
            _ => self.to,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(at: u64) -> Duration {
        Duration::from_millis(at)
    }

    #[test]
    fn the_brands_times_are_ours() {
        assert_eq!(motion::MOTION.at("transition_ms").i(), 160);
        assert_eq!(motion::MOTION.at("press_ms").i(), 80);
        assert_eq!((TRANSITION, PRESS), (ms(160), ms(80)));
    }

    #[test]
    fn a_glide_follows_the_curve_and_asks_for_frames_only_on_its_way() {
        let clock = Clock::new(Motion::All);
        let mut glide = Glide::at(0.0f32);
        assert_eq!(glide.value(&clock), 0.0);
        assert_eq!(
            clock.take_pace(),
            Pace::Still,
            "nothing moves, nothing is asked"
        );
        glide.go(&clock, 100.0, TRANSITION);
        for step in 0..160 {
            clock.tick(ms(step));
            let wanted = motion::ease(step as f64 / 160.0) * 100.0;
            assert!((f64::from(glide.value(&clock)) - wanted).abs() < 1e-3);
            assert_eq!(clock.take_pace(), Pace::Frame);
        }
        clock.tick(ms(160));
        assert_eq!(glide.value(&clock), 100.0);
        assert_eq!(clock.take_pace(), Pace::Still);
    }

    #[test]
    fn a_glide_turned_round_goes_back_from_where_it_was() {
        let clock = Clock::new(Motion::All);
        let mut glide = Glide::at([0.0f32, 10.0]);
        glide.go(&clock, [100.0, 20.0], TRANSITION);
        clock.tick(ms(40));
        let shown = glide.value(&clock);
        assert!(shown[0] > 0.0 && shown[0] < 100.0);
        glide.go(&clock, [0.0, 10.0], TRANSITION);
        assert_eq!(glide.value(&clock), shown, "it jumped");
        glide.go(&clock, [0.0, 10.0], TRANSITION);
        clock.tick(ms(199));
        assert!(glide.moves(&clock), "said twice, it began anew");
        clock.tick(ms(200));
        assert_eq!(glide.value(&clock), [0.0, 10.0]);
    }

    #[test]
    fn stillness_ends_what_is_on_its_way_and_saving_stops_only_what_goes_on() {
        let clock = Clock::new(Motion::All);
        let mut glide = Glide::at(0.0f32);
        glide.go(&clock, 1.0, TRANSITION);
        clock.tick(ms(1000));
        glide.go(&clock, 5.0, TRANSITION);
        clock.tick(ms(1010));
        clock.take_pace();

        clock.set_motion(Motion::OnceOnly);
        assert!(glide.value(&clock) < 5.0);
        assert_eq!(clock.take_pace(), Pace::Frame);
        let resting = clock.glow("monitoring", Design::Soft);
        assert_eq!(
            clock.take_pace(),
            Pace::Still,
            "a light breathed on battery saver"
        );

        clock.set_motion(Motion::Nothing);
        assert_eq!(glide.value(&clock), 5.0);
        assert_eq!(clock.glow("monitoring", Design::Soft), resting);
        glide.go(&clock, 9.0, TRANSITION);
        assert_eq!(glide.value(&clock), 9.0);
        assert_eq!(clock.take_pace(), Pace::Still);
    }

    #[test]
    fn a_glide_that_was_stopped_does_not_go_on() {
        let clock = Clock::new(Motion::All);
        let mut glide = Glide::at(0.0f32);
        glide.go(&clock, 1.0, TRANSITION);
        clock.tick(ms(40));
        clock.set_motion(Motion::Nothing);
        assert_eq!(glide.value(&clock), 1.0);
        clock.tick(ms(50));
        clock.set_motion(Motion::All);
        assert_eq!(glide.value(&clock), 1.0, "it went back");
        clock.take_pace();
        assert!(!glide.moves(&clock));
        assert_eq!(clock.take_pace(), Pace::Still);
        glide.go(&clock, 3.0, TRANSITION);
        assert!(glide.moves(&clock), "one begun since goes");
    }

    #[test]
    fn what_the_reader_and_the_pc_say_makes_one_answer() {
        let off = Quiet::default();
        assert_eq!(Motion::of(off), Motion::All);
        for still in [
            Quiet {
                reduced: true,
                ..off
            },
            Quiet {
                animations_off: true,
                ..off
            },
            Quiet {
                contrast: true,
                battery_saver: true,
                ..off
            },
            Quiet {
                unseen: true,
                ..off
            },
        ] {
            assert_eq!(Motion::of(still), Motion::Nothing);
        }
        assert_eq!(
            Motion::of(Quiet {
                locked: true,
                ..off
            }),
            Motion::OnceOnly
        );
        assert_eq!(
            Motion::of(Quiet {
                battery_saver: true,
                ..off
            }),
            Motion::OnceOnly
        );
    }

    #[test]
    fn lights_breathe_as_one_and_thirty_times_a_second() {
        let (one, other) = (Clock::new(Motion::All), Clock::new(Motion::All));
        one.tick(ms(700));
        one.glow("monitoring", Design::Soft);
        one.tick(ms(1500));
        other.tick(ms(1500));
        let shown = one.glow("monitoring", Design::Soft);
        assert_eq!(shown, other.glow("monitoring", Design::Soft));
        assert_eq!(shown, one.glow("waiting", Design::Soft));
        assert_eq!(one.take_pace(), Pace::Breath);
        assert_eq!(one.glow("idle", Design::Soft), None);
        assert_eq!(one.take_pace(), Pace::Still);
        let mut glide = Glide::at(0.0f32);
        glide.go(&one, 1.0, PRESS);
        one.glow("monitoring", Design::Soft);
        assert_eq!(one.take_pace(), Pace::Frame, "the sooner of the two");
    }

    #[test]
    fn a_picture_stands_at_its_moment() {
        let picture = Clock::at_moment(ms(2200));
        let running = Clock::new(Motion::All);
        running.tick(ms(2200));
        picture.tick(ms(9000));
        let shown = picture.glow("attention", Design::Soft);
        assert_eq!(shown, running.glow("attention", Design::Soft));
        let mut glide = Glide::at(0.0f32);
        glide.go(&picture, 1.0, TRANSITION);
        assert_eq!(glide.value(&picture), 1.0);
        assert_eq!(picture.take_pace(), Pace::Still);
    }

    #[test]
    fn time_does_not_go_back() {
        let clock = Clock::new(Motion::All);
        clock.tick(ms(50));
        clock.tick(ms(20));
        assert_eq!(clock.now(), ms(50));
    }
}
