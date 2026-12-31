//! The boundary between a run and the UI thread. No worker, process or timer
//! is needed to play the very same deliveries in a test.
use crate::{
    SCRIPT_MS,
    window::{Effect, Window},
};
use car_ui::clock::Clock;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

pub const HEAR_INTERVAL: Duration = Duration::from_millis(30);
pub const HEAR_BUDGET: Duration = Duration::from_millis(20);

#[derive(Debug, Clone)]
pub enum Delivery {
    Line(String),
    Unpacked(f64),
    Ended { code: i32, shortcut: bool },
}

#[derive(Default)]
pub struct Run {
    queue: VecDeque<Delivery>,
    ended: bool,
}
impl Run {
    pub fn tell(&mut self, next: Delivery) {
        if self.ended {
            return;
        }
        if matches!(next, Delivery::Unpacked(_))
            && matches!(self.queue.back(), Some(Delivery::Unpacked(_)))
        {
            self.queue.pop_back();
        }
        self.ended = matches!(next, Delivery::Ended { .. });
        self.queue.push_back(next)
    }
    pub fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }
    /// Called from Native::deliver once the window has a handle. The view
    /// sees a single append even for a turn containing many lines.
    pub fn hear(&mut self, w: &mut Window, c: &Clock) -> Effect {
        let start = Instant::now();
        self.turn(w, c, || start.elapsed())
    }
    fn turn(&mut self, w: &mut Window, c: &Clock, elapsed: impl Fn() -> Duration) -> Effect {
        if w.closed || !w.running() || w.code.is_some() {
            return Effect::None;
        }
        while elapsed() < HEAR_BUDGET {
            match self.queue.pop_front() {
                Some(Delivery::Line(line)) => w.hear(c, &line),
                Some(Delivery::Unpacked(f)) => w.unpack(c, f),
                Some(Delivery::Ended { code, shortcut }) => return w.ended(c, code, shortcut),
                None => break,
            }
        }
        Effect::None
    }
}

/// InstallerClock uses elapsed time from the start of the script. It has no
/// bearing on the progress bar. Reading the Notes page is the user's time.
#[derive(Default)]
pub struct ScriptClock {
    paused: Duration,
    since: Option<Duration>,
}
impl ScriptClock {
    pub fn pause(&mut self, now: Duration) {
        self.since.get_or_insert(now);
    }
    pub fn resume(&mut self, now: Duration) {
        if let Some(start) = self.since.take() {
            self.paused += now.saturating_sub(start)
        }
    }
    pub fn over(&self, now: Duration) -> bool {
        self.since.is_none() && now.saturating_sub(self.paused) >= Duration::from_millis(SCRIPT_MS)
    }
}

#[test]
fn one_turn_keeps_the_end_behind_the_lines() {
    use crate::{Facts, Flow, Words};
    use std::cell::Cell;
    let clock = Clock::at_moment(Duration::ZERO);
    let mut w = Window::new(Flow::update(Facts::default(), true), Words::new("en"));
    let mut run = Run::default();
    for n in 0..=1000 {
        run.tell(Delivery::Unpacked(f64::from(n) / 1000.))
    }
    run.tell(Delivery::Line("one".into()));
    run.tell(Delivery::Ended {
        code: 42,
        shortcut: false,
    });
    run.tell(Delivery::Line("late".into()));
    assert_eq!(run.queue.len(), 3);
    run.hear(&mut w, &clock);
    assert_eq!(run.queue.len(), 3);
    w.shown(&clock);
    let turn = Cell::new(Duration::ZERO);
    run.turn(&mut w, &clock, || {
        turn.replace(turn.get() + HEAR_BUDGET / 2)
    });
    assert_eq!(w.log, "one\r\n");
    assert_eq!(w.code, None);
    assert!(run.waiting());
    run.turn(&mut w, &clock, || Duration::ZERO);
    assert_eq!(w.code, Some(42));
    assert!(!run.waiting());
}
