//! Motion.Ambient: whether what moves by itself stands still for now, decided here for the Dashboard, the setup window and
//! the notification area. A window keeps one of these; Windows is asked at most once a second.
use crate::clock::{Clock, Motion, Quiet};
use std::time::Duration;

const ASK: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Ambient {
    still: bool,
    asked: Option<Duration>,
}
impl Ambient {
    /// Whether it does at `now`. `read` asks Windows: battery saver, or a session that is locked or away
    /// (`car_platform::presence::still`).
    pub fn still(&mut self, now: Duration, read: impl FnOnce() -> bool) -> bool {
        if self.asked.is_none_or(|at| now >= at + ASK || now < at) {
            self.asked = Some(now);
            self.still = read();
        }
        self.still
    }
    /// The next question goes to Windows, for something that opens now.
    pub fn again(&mut self) {
        self.asked = None
    }
    /// The same for a window whose clock runs as `quiet` lets it.
    pub fn follow(
        &mut self,
        clock: &Clock,
        mut quiet: Quiet,
        read: impl FnOnce() -> bool,
    ) -> Quiet {
        if Motion::of(quiet) == Motion::All {
            quiet.locked |= self.still(clock.now(), read);
        }
        clock.set_motion(Motion::of(quiet));
        quiet
    }
    /// And for one that knows only how far it may move.
    pub fn keep(&mut self, clock: &Clock, motion: Motion, read: impl FnOnce() -> bool) {
        let still = motion == Motion::All && self.still(clock.now(), read);
        clock.set_motion(if still { Motion::OnceOnly } else { motion })
    }
}

#[test]
fn windows_is_asked_once_a_second_and_the_clock_is_held_and_let_go() {
    let clock = Clock::new(Motion::All);
    let mut watch = Ambient::default();
    let quiet = Quiet::default();
    let asked = std::cell::Cell::new(0);
    let read = |still| {
        asked.set(asked.get() + 1);
        still
    };
    // A light breathes thirty times a second, and still asks but once.
    for ms in (0..2000).step_by(33) {
        clock.tick(Duration::from_millis(ms));
        assert_eq!(watch.follow(&clock, quiet, || read(false)), quiet);
    }
    assert_eq!(asked.get(), 2);
    clock.tick(Duration::from_millis(2100));
    assert!(watch.follow(&clock, quiet, || read(true)).locked);
    assert_eq!(clock.motion(), Motion::OnceOnly);
    clock.tick(Duration::from_millis(2900));
    watch.keep(&clock, Motion::All, || panic!("too early"));
    assert_eq!(clock.motion(), Motion::OnceOnly);
    watch.again();
    watch.keep(&clock, Motion::All, || read(false));
    assert_eq!(clock.motion(), Motion::All);
    // Where nothing moves at all there is nothing to ask.
    let mut fresh = Ambient::default();
    fresh.keep(&clock, Motion::Nothing, || panic!("asked"));
    assert_eq!(clock.motion(), Motion::Nothing);
}
