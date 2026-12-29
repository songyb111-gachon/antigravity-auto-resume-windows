use crate::process::{Program, exclusive};
use antigravity_io::meter::Reading;
use app_antigravity::{cli::gate::READING_SECONDS, quota::QuotaReason::*};
use app_contract::ids::Time;
use std::io::{Read, Seek, Write};
use std::time::Duration;

impl Program {
    /// Blocking worker entry point. All instances share one private product folder.
    /// Reserve the retry interval before launch so a crashed reader also backs off.
    pub fn ask(&self, at: Time, timeout: Duration) -> Reading {
        let failed = || Reading::missing(AgyFailed, at);
        let pending = || Reading::missing(AgyReadingPending, at);
        let Some(mut lock) = exclusive(&self.state.join("usage.guard")) else {
            return pending();
        };
        let mut old = Vec::new();
        if Read::by_ref(&mut lock)
            .take(9)
            .read_to_end(&mut old)
            .is_err()
        {
            return failed();
        }
        if !old.is_empty() {
            let Ok(bytes) = old.try_into() else {
                return failed();
            };
            let then = f64::from_le_bytes(bytes);
            if !then.is_finite() || at.seconds() - then < READING_SECONDS {
                return pending();
            }
        }
        if lock
            .rewind()
            .and_then(|_| lock.write_all(&at.seconds().to_le_bytes()))
            .and_then(|_| lock.sync_all())
            .is_err()
        {
            return failed();
        }
        match self.capture(&["usage", "--json"], timeout.min(Duration::from_secs(30))) {
            Ok(bytes) => {
                let reading = Reading::from_output(&bytes, at);
                let pools = reading.pools();
                if (pools.gemini.available.is_some() || pools.claude_gpt.available.is_some())
                    && lock.set_len(0).and_then(|_| lock.sync_all()).is_err()
                {
                    return failed();
                }
                reading
            }
            Err(why) => Reading::missing(why, at),
        }
    }
}
