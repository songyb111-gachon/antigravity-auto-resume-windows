use crate::process::{Program, exclusive};
use antigravity_io::meter::Reading;
use app_antigravity::{cli::gate::READING_SECONDS, quota::QuotaReason::*};
use app_contract::ids::Time;
use std::io::{Read, Seek, Write};
use std::sync::atomic::Ordering;
use std::time::Duration;

fn is_successful(reading: &Reading) -> bool {
    let pools = reading.pools();
    pools.gemini.available.is_some() || pools.claude_gpt.available.is_some()
}

impl Program {
    /// Record a successful reading for this profile so later last-look checks see fresher quota facts.
    pub fn observe_reading(&self, at: Time, reading: Reading) -> u64 {
        if !is_successful(&reading) {
            return self.next_reading_seq.load(Ordering::Acquire);
        }
        let seq = self.next_reading_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut slot = self
            .latest_reading
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.as_ref().is_none_or(|(_, prev_at, _)| at >= *prev_at) {
            *slot = Some((seq, at, reading));
        }
        seq
    }

    /// Return a newer successful reading taken at or after `min_at`, if one arrived after `after_seq`.
    pub(crate) fn latest_reading_since(
        &self,
        min_at: Time,
        after_seq: u64,
    ) -> Option<(Time, Reading)> {
        let slot = self
            .latest_reading
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (seq, at, reading) = slot.as_ref()?;
        (*seq > after_seq && *at >= min_at).then(|| (*at, reading.clone()))
    }

    /// Blocking worker entry point. All instances share one private product folder.
    /// Reserve the retry interval before launch so a crashed reader also backs off.
    pub fn ask(&self, at: Time, timeout: Duration) -> Reading {
        self.ask_tracked(at, timeout).1
    }

    pub(crate) fn ask_tracked(&self, at: Time, timeout: Duration) -> (u64, Reading) {
        let seq = || self.next_reading_seq.load(Ordering::Acquire);
        let failed = || (seq(), Reading::missing(AgyFailed, at));
        let pending = || (seq(), Reading::missing(AgyReadingPending, at));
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
                if is_successful(&reading) {
                    if lock.set_len(0).and_then(|_| lock.sync_all()).is_err() {
                        return failed();
                    }
                    let recorded = self.observe_reading(at, reading.clone());
                    return (recorded, reading);
                }
                (seq(), reading)
            }
            Err(why) => (seq(), Reading::missing(why, at)),
        }
    }
}
