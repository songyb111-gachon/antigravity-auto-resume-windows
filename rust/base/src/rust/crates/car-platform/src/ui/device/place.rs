//! The place a frame has on its way to the screen: the chain gives out one at a time, and every frame takes it before it
//! is drawn.
//!
//! Frames handed over without it stand in line behind the screen, 37 of them at 60 a second, and each place given back
//! for one stays over: from then on whatever moves follows the hand a quarter to half a second late (the maintainer's
//! recording of v0.6.29-beta.4, 2026-12-28).

use std::cell::Cell;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, OwnedHandle};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};

use crate::win;

/// The longest a frame waits for its place: a chain nobody looks at may never give one back.
const LONGEST: Duration = Duration::from_millis(100);

pub(super) struct Place {
    /// Counts the places the chain has given back.
    ready: OwnedHandle,
    /// Taken, and nothing is drawn on it yet.
    taken: Cell<bool>,
    /// When the last frame was drawn.
    used: Cell<Option<Instant>>,
    #[cfg(feature = "repeat-probe")]
    pace: super::super::elsewhere::Pace,
}

impl Place {
    pub fn new(ready: OwnedHandle) -> Place {
        Place {
            ready,
            taken: Cell::new(false),
            used: Cell::new(None),
            #[cfg(feature = "repeat-probe")]
            pace: Default::default(),
        }
    }

    /// What is signalled when there is a place; None while it is taken.
    pub fn free(&self) -> Option<BorrowedHandle<'_>> {
        (!self.taken.get()).then(|| self.handle())
    }

    fn handle(&self) -> BorrowedHandle<'_> {
        #[cfg(feature = "repeat-probe")]
        if super::super::elsewhere::here() {
            return self.pace.0.as_handle();
        }
        self.ready.as_handle()
    }

    /// Somebody waited for [`Place::free`], and that used it up.
    pub fn is_taken(&self) {
        self.taken.set(true);
    }

    /// Waits up to `millis` for it; true when it is taken, now or before.
    pub fn take(&self, millis: u32) -> bool {
        if !self.taken.get() && got(self.handle(), millis) {
            self.taken.set(true);
        }
        self.taken.get()
    }

    /// Whether the next frame may be drawn now: there is a place, which is taken, or none has come for too long.
    pub fn is_free(&self) -> bool {
        let late = |used: Instant| used.elapsed() >= LONGEST;
        if !self.take(0) && self.used.get().is_none_or(late) {
            self.taken.set(true);
        }
        self.taken.get()
    }

    /// The frame drawn next has it. What was given back late, for a frame that did not wait it out, goes too: there is
    /// never more than one.
    pub fn use_up(&self) {
        self.take(LONGEST.as_millis() as u32);
        self.taken.set(false);
        self.used.set(Some(Instant::now()));
        while got(self.ready.as_handle(), 0) {}
    }

    /// How many places there are now; they are gone with it.
    #[cfg(test)]
    pub fn places(&self) -> usize {
        std::iter::repeat_with(|| got(self.handle(), 0))
            .take_while(|&got| got)
            .count()
    }

    /// A frame was handed over.
    #[cfg(feature = "repeat-probe")]
    pub fn shown(&self) {
        self.pace.shown();
    }
}

fn got(place: BorrowedHandle<'_>, millis: u32) -> bool {
    win::wait(HANDLE(place.as_raw_handle()), millis) == WAIT_OBJECT_0
}
