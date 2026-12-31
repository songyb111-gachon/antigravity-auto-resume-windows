use car_platform::spawn::Child;
use std::time::{Duration, Instant};

pub(crate) fn until(
    child: &mut Child,
    end: Instant,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    until_with(end, |limit| child.wait_timeout(limit))
}

pub(crate) fn until_with(
    end: Instant,
    mut wait: impl FnMut(Duration) -> std::io::Result<Option<std::process::ExitStatus>>,
) -> std::io::Result<Option<std::process::ExitStatus>> {
    loop {
        // Child truncates to milliseconds. Never give a positive remainder
        // a zero wait or mistake an early timer tick for the deadline.
        let left = end.saturating_duration_since(Instant::now());
        let millis = left
            .as_nanos()
            .div_ceil(1_000_000)
            .min(u128::from(u32::MAX - 1));
        let answer = wait(Duration::from_millis(millis as u64))?;
        if answer.is_some() || Instant::now() >= end {
            return Ok(answer);
        }
    }
}
