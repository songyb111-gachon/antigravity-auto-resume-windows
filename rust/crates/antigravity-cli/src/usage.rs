use crate::process::{Program, exclusive};
use antigravity_io::meter::Reading;
use app_antigravity::{
    cli::gate::READING_SECONDS,
    quota::QuotaReason::{self, *},
};
use app_contract::ids::Time;
use std::io::{Read, Seek, Write};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The longest one `agy usage` may take. Python's 30 seconds were used up on a busy PC.
pub const USAGE_LIMIT: Duration = Duration::from_secs(90);
/// How long nothing is asked after one failure. After a second in a row it is `READING_SECONDS`, as in Python.
const FIRST_SILENCE: f64 = 60.0;

/// Cached or freshly fetched live quota reading and its age (`CliBackend.live_quota`).
#[derive(Clone, Debug)]
pub struct LiveQuota {
    /// Seconds since the reading was taken (`None` when the refresh failed or is pending).
    pub age: Option<f64>,
    pub read_at: Time,
    pub reading: Reading,
}

/// Why a reading that gave nothing did.
pub(crate) fn said(reading: &Reading) -> QuotaReason {
    reading.pools().gemini.reason
}

/// What `usage.guard` holds while nothing is to be asked: when the last try ended, how many failed in a row, and why. A
/// reader that died leaves the one it wrote before it began.
#[derive(Clone, Copy)]
struct Silence {
    at: f64,
    failures: u8,
    why: QuotaReason,
}
const WHY: [QuotaReason; 6] = [
    AgyFailed,
    AgyTimeout,
    AgyOutputUnreadable,
    AgyMissing,
    PoolAbsent,
    NoBindingBucket,
];
impl Silence {
    /// `None` for a torn one, and one from before the clock was set back: either would hold for good.
    fn read(bytes: &[u8], now: f64) -> Option<Self> {
        let (at, rest) = bytes.split_first_chunk::<8>()?;
        let [failures, why] = <[u8; 2]>::try_from(rest).ok()?;
        let at = f64::from_le_bytes(*at);
        (now - at >= 0.0).then_some(Self {
            at,
            failures,
            why: *WHY.get(usize::from(why))?,
        })
    }
    fn bytes(self) -> Vec<u8> {
        let why = WHY.iter().position(|why| *why == self.why).unwrap_or(0);
        let mut bytes = self.at.to_le_bytes().to_vec();
        bytes.extend([self.failures, u8::try_from(why).unwrap_or(0)]);
        bytes
    }
    fn holds(self, now: f64) -> bool {
        let long = if self.failures <= 1 {
            FIRST_SILENCE
        } else {
            READING_SECONDS
        };
        now - self.at < long
    }
}

/// The first of two tries.
pub(crate) struct Asked {
    pub(crate) reading: Reading,
    /// It was asked now and failed, for the first time in a row.
    pub(crate) worth_another: bool,
}

pub(crate) fn is_successful(reading: &Reading) -> bool {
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

    /// The last good reading, where it is at most `longest` seconds old and not from the future.
    pub(crate) fn held(&self, at: Time, longest: f64) -> Option<LiveQuota> {
        let slot = self
            .latest_reading
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        slot.as_ref().and_then(|(_, read_at, reading)| {
            let age = at.seconds() - read_at.seconds();
            (age.is_finite() && (0.0..=longest).contains(&age)).then(|| LiveQuota {
                age: Some(age),
                read_at: *read_at,
                reading: reading.clone(),
            })
        })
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
        let cached = self.held(at, cap);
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
        let (seq, reading, _) = self.asked(at, timeout, false);
        (seq, reading)
    }
    pub(crate) fn ask_first(&self, at: Time, timeout: Duration) -> Asked {
        let (_, reading, failures) = self.asked(at, timeout, false);
        Asked {
            reading,
            worth_another: failures == Some(1),
        }
    }
    /// The second try, which the silence after the first does not hold.
    pub(crate) fn ask_again(&self, at: Time, timeout: Duration) -> Reading {
        self.asked(at, timeout, true).1
    }

    /// The last answer is how many tries failed in a row, where this one was made and failed.
    fn asked(&self, at: Time, timeout: Duration, again: bool) -> (u64, Reading, Option<u8>) {
        let seq = || self.next_reading_seq.load(Ordering::Acquire);
        let none = |why, failures| (seq(), Reading::missing(why, at), failures);
        let Some(mut lock) = exclusive(&self.state.join("usage.guard")) else {
            return none(AgyReadingPending, None);
        };
        let mut old = Vec::new();
        if Read::by_ref(&mut lock)
            .take(16)
            .read_to_end(&mut old)
            .is_err()
        {
            return none(AgyFailed, None);
        }
        let before = Silence::read(&old, at.seconds());
        if let Some(silence) = before
            && !again
            && silence.holds(at.seconds())
        {
            return none(silence.why, None);
        }
        // One from long before is not in a row with this one.
        let failures = before
            .filter(|last| at.seconds() - last.at < crate::STALE_SECONDS)
            .map_or(0, |last| last.failures)
            .saturating_add(1);
        let mut write = |silence: Option<Silence>| {
            let bytes = silence.map(Silence::bytes).unwrap_or_default();
            lock.rewind()
                .and_then(|_| lock.set_len(0))
                .and_then(|_| lock.write_all(&bytes))
                .and_then(|_| lock.sync_all())
                .is_ok()
        };
        let silence = |at, why| Some(Silence { at, failures, why });
        if !write(silence(at.seconds(), AgyFailed)) {
            return none(AgyFailed, None);
        }
        let begun = Instant::now();
        let reading = match self.capture(&["usage", "--json"], timeout.min(USAGE_LIMIT)) {
            Ok(bytes) => Reading::from_output(&bytes, at),
            Err(why) => Reading::missing(why, at),
        };
        if is_successful(&reading) {
            if !write(None) {
                return none(AgyFailed, Some(failures));
            }
            return (self.record_fresh(at, reading.clone()), reading, None);
        }
        // Counted from its end: a try that ran into its limit is older than the silence after it.
        write(silence(
            at.seconds() + begun.elapsed().as_secs_f64(),
            said(&reading),
        ));
        (seq(), reading, Some(failures))
    }
}
