use crate::process::{Program, exclusive};
use antigravity_io::meter::Reading;
use app_antigravity::{cli::gate::READING_SECONDS, quota::QuotaReason::*};
use app_contract::ids::Time;
use std::io::{Read, Seek, Write};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Cached or freshly fetched live quota reading and its age (`CliBackend.live_quota`).
#[derive(Clone, Debug)]
pub struct LiveQuota {
    /// Seconds since the reading was taken (`None` when the refresh failed or is pending).
    pub age: Option<f64>,
    pub read_at: Time,
    pub reading: Reading,
}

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

    fn record_fresh(&self, at: Time, reading: Reading) -> u64 {
        let seq = self.next_reading_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let mut slot = self
            .latest_reading
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some((seq, at, reading));
        seq
    }

    /// Return the cached live reading kept for up to 300 seconds (`READING_SECONDS`), or refresh it.
    ///
    /// When `refresh` is `false`, `agy` is never started. A reading older than `longest` (clamped
    /// to 300 s) or ahead of `at` (clock moved backwards) is treated as old.
    pub fn live_quota(
        &self,
        at: Time,
        longest: Option<f64>,
        refresh: bool,
        timeout: Duration,
    ) -> Option<LiveQuota> {
        let cap = match longest {
            Some(limit) if limit.is_finite() && limit >= 0.0 => limit.min(READING_SECONDS),
            Some(_) => return None,
            None => READING_SECONDS,
        };
        let cached = {
            let slot = self
                .latest_reading
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            slot.as_ref().and_then(|(_, read_at, reading)| {
                let age = at.seconds() - read_at.seconds();
                (age.is_finite() && (0.0..=cap).contains(&age)).then(|| LiveQuota {
                    age: Some(age),
                    read_at: *read_at,
                    reading: reading.clone(),
                })
            })
        };
        if cached.is_some() || !refresh {
            return cached;
        }
        let (_, reading) = self.ask_tracked(at, timeout);
        let age = is_successful(&reading).then_some(0.0);
        Some(LiveQuota {
            age,
            read_at: at,
            reading,
        })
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
        // A torn stamp, or one from before the clock was set back, holds nothing: it would hold for good.
        if let Ok(bytes) = <[u8; 8]>::try_from(old)
            && (0.0..READING_SECONDS).contains(&(at.seconds() - f64::from_le_bytes(bytes)))
        {
            return pending();
        }
        if lock
            .rewind()
            .and_then(|_| lock.set_len(0))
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
                    let recorded = self.record_fresh(at, reading.clone());
                    return (recorded, reading);
                }
                (seq(), reading)
            }
            Err(why) => (seq(), Reading::missing(why, at)),
        }
    }
}
