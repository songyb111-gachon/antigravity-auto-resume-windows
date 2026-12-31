//! How far the wheel turns a page, and what is left of a turn that was less than a pixel or a row.
use super::*;

const NOTCH: i64 = 120;

impl Extents {
    /// Of one message, in parts of a notch: 120 of them are a pixel or a row.
    pub(super) fn turned(self, delta: i32, wheel: Wheel, line: i32) -> i64 {
        let amount = match wheel {
            Wheel::Lines(lines) => i64::from(lines).saturating_mul(line.into()),
            Wheel::Page => i64::from(self.page(line)),
        };
        amount.saturating_mul(-i64::from(delta))
    }
}
impl Scroller {
    /// How far one message of the wheel goes with what the ones before it that way left: a fine wheel, or two fingers on a
    /// pad, turns by less than a row at a time.
    pub(crate) fn turned(&mut self, delta: i32, wheel: Wheel, line: i32) -> i32 {
        let by = self.extents.turned(delta, wheel, line);
        if by.signum() != self.rest.signum() {
            self.rest = 0;
        }
        let all = by.saturating_add(self.rest);
        self.rest = all % NOTCH;
        (all / NOTCH).clamp(i32::MIN.into(), i32::MAX.into()) as i32
    }

    /// One message of the wheel; false where the page goes no further that way, so that the page round it may.
    pub fn wheel(&mut self, clock: &Clock, delta: i32, wheel: Wheel) -> bool {
        let line = self.pixels(LINE);
        let before = self.target();
        let by = self.turned(delta, wheel, line);
        self.go(clock, before.saturating_add(by));
        let on = by == 0 && self.rest != 0;
        self.target() != before || on && self.extents.clamp(before - delta.signum()) != before
    }
}
