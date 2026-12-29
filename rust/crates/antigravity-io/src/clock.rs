//! The two clocks a send is timed with. What is written into the files is the wall clock's, which a person, the time service
//! or a wake from sleep can move. How long this side has waited is counted on a clock nobody can move.
use crate::win;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Time as the steps take it. An argument, so that a test can move the wall clock while a send waits.
pub trait Clock: Sync {
    /// Seconds since 1970. Before 1970 it is 0, which every rule of the protocol refuses.
    fn wall(&self) -> f64;
    /// Time since a fixed moment of this start of Windows, with the time the PC slept.
    fn steady(&self) -> Duration;
    fn sleep(&self, time: Duration);
}

/// Windows' own clocks.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;
impl Clock for SystemClock {
    fn wall(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64())
    }
    fn steady(&self) -> Duration {
        win::since_boot()
    }
    fn sleep(&self, time: Duration) {
        std::thread::sleep(time);
    }
}
