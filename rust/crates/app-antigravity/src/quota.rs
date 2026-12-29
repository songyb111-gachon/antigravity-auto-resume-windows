//! Independent live quota readings and historical stop evidence (`quota.py`, `usage.py`).
use crate::errors::Pool;
pub(crate) use crate::quota_parse::epoch;
pub use crate::quota_parse::parse_usage;

/// Reasons describing a pool's observed readiness (`quota.py`, `usage.py`, `domain.pools`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaReason {
    AgyOutputUnreadable,
    /// A reported fraction is outside the measured range; elapsed reset alone cannot resolve it.
    InvalidFraction,
    PoolAbsent,
    NoBindingBucket,
    LiveReading,
    QuotaStopReset,
    QuotaStopUnknown,
    AgyMissing,
    AgyFailed,
    AgyTimeout,
    AgyReadingPending,
    UnknownBlockedPool,
    UnknownUsage,
    AiCreditsNotSafe,
    MissingPoolState,
    MissingBlockedPool,
    Ready,
    PoolUnavailable,
}
impl QuotaReason {
    /// Exact Python reason word.
    pub fn as_str(self) -> &'static str {
        use QuotaReason::*;
        match self {
            AgyOutputUnreadable | InvalidFraction => "agy_output_unreadable",
            PoolAbsent => "pool_absent",
            NoBindingBucket => "no_binding_bucket",
            LiveReading => "live_reading",
            QuotaStopReset => "quota_stop_reset",
            QuotaStopUnknown => "quota_stop_unknown",
            AgyMissing => "agy_missing",
            AgyFailed => "agy_failed",
            AgyTimeout => "agy_timeout",
            AgyReadingPending => "agy_reading_pending",
            UnknownBlockedPool => "unknown_blocked_pool",
            UnknownUsage => "unknown_usage",
            AiCreditsNotSafe => "ai_credits_not_safe",
            MissingPoolState => "missing_pool_state",
            MissingBlockedPool => "missing_blocked_pool",
            Ready => "ready",
            PoolUnavailable => "pool_unavailable",
        }
    }
}

/// Why the watcher waits after an unread usage answer (engine/impossible.py).
/// A missing command, a read in flight or a nonzero exit may pass on its own.
pub fn usage_reason(reason: Option<&str>) -> &'static str {
    match reason {
        Some("agy_output_unreadable" | "pool_absent" | "no_binding_bucket") => {
            "usage_probe_broken_answer"
        }
        Some("agy_timeout") => "usage_probe_broken_start",
        _ => "usage_unknown",
    }
}

/// Measured quota windows (`quota._bucket`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Window {
    FiveHours,
    Weekly,
}
impl Window {
    pub fn length(self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.minutes()) * 60)
    }

    fn minutes(self) -> u32 {
        match self {
            Self::FiveHours => 300,
            Self::Weekly => 10080,
        }
    }

    /// Native quota window name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FiveHours => "5h",
            Self::Weekly => "weekly",
        }
    }
}
/// One live bucket, including disabled buckets for diagnostic display (`quota._bucket`).
#[derive(Clone, Debug, PartialEq)]
pub struct Bucket {
    pub id: String,
    pub window: Option<Window>,
    pub disabled: bool,
    pub remaining: Option<f64>,
    pub fraction: bool,
    pub reset_at: Option<f64>,
}
/// Availability of the exact pool, with absence retained (`quota._pool_reading`, `usage._combined`).
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pool: Pool,
    pub available: Option<bool>,
    pub reset_at: Option<f64>,
    pub reason: QuotaReason,
    pub buckets: Vec<Bucket>,
    pub unread: Option<QuotaReason>,
}
impl Reading {
    pub(crate) fn new(
        pool: Pool,
        available: Option<bool>,
        reset_at: Option<f64>,
        reason: QuotaReason,
    ) -> Self {
        Self {
            pool,
            available,
            reset_at,
            reason,
            buckets: Vec::new(),
            unread: None,
        }
    }
    /// Exact pool from which the observation was derived (`parse_usage`, `_combined`).
    pub fn pool(&self) -> Pool {
        self.pool
    }
}
/// Both pools remain independent (`quota.parse_usage`).
#[derive(Clone, Debug, PartialEq)]
pub struct Pools {
    pub gemini: Reading,
    pub claude_gpt: Reading,
}
impl Pools {
    /// Read the exact model pool, including explicit unknown for an unmeasured pool.
    pub fn get(&self, pool: Pool) -> Option<&Reading> {
        let reading = match pool {
            Pool::Gemini => Some(&self.gemini),
            Pool::ClaudeGpt => Some(&self.claude_gpt),
            Pool::Unknown => None,
        }?;
        (reading.pool == pool).then_some(reading)
    }
}

/// Every pool is unreadable for the stated reason (`quota.unread`).
pub fn unread(reason: QuotaReason) -> Pools {
    Pools {
        gemini: Reading::new(Pool::Gemini, None, None, reason),
        claude_gpt: Reading::new(Pool::ClaudeGpt, None, None, reason),
    }
}

/// Newest quota stop time, unknown if any stop lacks its time (`usage._newest_stop`).
pub fn newest_stop(times: &[Option<f64>]) -> Option<f64> {
    if times.iter().all(|v| v.is_some_and(f64::is_finite)) {
        times.iter().filter_map(|v| *v).reduce(f64::max)
    } else {
        None
    }
}
/// Newest stop's reset evidence (`usage._newest_reset`), including conflict and known absence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ResetEvidence {
    NoStop,
    Agreed(f64),
    Conflicting { latest_reset: f64 },
    Unknown,
}

/// Resolve the newest reset only when all competing newest stops agree (`usage._newest_reset`).
pub fn newest_reset(stops: &[(Option<f64>, f64)]) -> ResetEvidence {
    if stops.is_empty() {
        return ResetEvidence::NoStop;
    }
    if stops
        .iter()
        .any(|(t, r)| !r.is_finite() || t.is_some_and(|v| !v.is_finite()))
    {
        return ResetEvidence::Unknown;
    }
    let latest = if stops.iter().all(|(t, _)| t.is_some()) {
        stops.iter().filter_map(|(t, _)| *t).reduce(f64::max)
    } else {
        None
    };
    let resets = stops
        .iter()
        .filter(|(t, _)| latest.is_none() || *t == latest)
        .map(|(_, r)| *r);
    let Some(min) = resets.clone().reduce(f64::min) else {
        return ResetEvidence::Unknown;
    };
    let Some(max) = resets.reduce(f64::max) else {
        return ResetEvidence::Unknown;
    };
    if min == max {
        ResetEvidence::Agreed(min)
    } else {
        ResetEvidence::Conflicting { latest_reset: max }
    }
}

/// Combine one pool's stop with that same pool's live observations (`usage._combined`).
/// The maintainer's 2026-12-13 rule preserves availability after an agreed elapsed reset even without
/// a live reading, with `QuotaStopReset` and `unread` distinguishing historical evidence. Of conflicting
/// resets the latest counts: once it has elapsed, so has the newest stop's own, whichever stop that is. A live
/// reading that could not be read, an impossible fraction among them, is no reading, whatever made it so.
pub fn combined(
    pool: Pool,
    reset: ResetEvidence,
    live: Option<&Reading>,
    now: f64,
    unread: bool,
) -> Reading {
    let unknown = || Reading::new(pool, None, None, QuotaReason::QuotaStopUnknown);
    if !now.is_finite() || pool == Pool::Unknown || live.is_some_and(|r| r.pool != pool) {
        return unknown();
    }
    let reset = match reset {
        ResetEvidence::NoStop => None,
        ResetEvidence::Agreed(r) if r.is_finite() => Some(r),
        ResetEvidence::Conflicting { latest_reset } if latest_reset.is_finite() => {
            if now < latest_reset {
                return Reading::new(pool, Some(false), None, QuotaReason::QuotaStopUnknown);
            }
            Some(latest_reset)
        }
        _ => return unknown(),
    };
    if reset.is_some_and(|r| now < r) {
        return Reading::new(pool, Some(false), reset, QuotaReason::QuotaStopReset);
    }
    // Combined historical evidence must not be fed back as a positive live observation.
    if live.is_some_and(|r| r.available.is_some() && r.reason != QuotaReason::LiveReading) {
        return unknown();
    }
    if let Some(live) = live
        && live.available.is_some()
    {
        return Reading::new(
            pool,
            live.available,
            live.reset_at,
            QuotaReason::LiveReading,
        );
    }
    let reason = live.map_or(QuotaReason::QuotaStopUnknown, |r| r.reason);
    if reset.is_some() && !unread {
        let mut r = Reading::new(pool, Some(true), reset, QuotaReason::QuotaStopReset);
        r.unread = Some(reason);
        return r;
    }
    Reading::new(pool, None, None, reason)
}

/// Exact pool readiness requires explicit credit safety (`domain.pools.pool_ready`).
pub fn pool_ready(
    pools: Option<&Pools>,
    pool: Pool,
    credits_safe: Option<bool>,
) -> (Option<bool>, QuotaReason) {
    if pool == Pool::Unknown {
        return (None, QuotaReason::UnknownBlockedPool);
    }
    let Some(pools) = pools else {
        return (None, QuotaReason::UnknownUsage);
    };
    if credits_safe != Some(true) {
        return (None, QuotaReason::AiCreditsNotSafe);
    }
    let Some(reading) = pools.get(pool) else {
        return (None, QuotaReason::MissingBlockedPool);
    };
    if reading.available == Some(true) {
        (Some(true), QuotaReason::Ready)
    } else {
        (reading.available, reading.reason)
    }
}

/// Project exact pool availability, requiring a live reading for transient failures (`domain.pools.pool_usage`).
pub fn pool_usage(
    pools: Option<&Pools>,
    pool: Pool,
    credits_safe: Option<bool>,
    live_only: bool,
) -> Reading {
    let (available, reason) = pool_ready(pools, pool, credits_safe);
    let entry = pools.and_then(|p| p.get(pool));
    if let Some(entry) = entry
        && available == Some(true)
        && live_only
        && entry.reason == QuotaReason::QuotaStopReset
    {
        return Reading::new(
            pool,
            None,
            None,
            entry.unread.unwrap_or(QuotaReason::QuotaStopReset),
        );
    }
    Reading::new(pool, available, entry.and_then(|r| r.reset_at), reason)
}

/// Positive reading of both binding windows for the sending pool (`domain.pools.complete_pool`).
pub fn complete_pool(pools: &Pools, pool: Pool) -> bool {
    let Some(r) = pools.get(pool) else {
        return false;
    };
    r.available == Some(true)
        && [Window::FiveHours, Window::Weekly].iter().all(|w| {
            r.buckets
                .iter()
                .any(|b| !b.disabled && b.window == Some(*w))
        })
        && r.buckets
            .iter()
            .filter(|b| !b.disabled)
            .all(|b| b.remaining.is_some_and(|n| n > 0.0))
}

/// Allowlisted display window (`usage.live_windows`).
#[derive(Debug, PartialEq)]
pub struct LiveWindow {
    pub pool: Pool,
    pub window: Window,
    pub used_percent: f64,
    pub window_minutes: u32,
    pub reset_at: Option<u64>,
}

/// Extract only live fraction windows, ordered by pool then slot (`usage.live_windows`).
pub fn live_windows(pools: &Pools) -> Option<Vec<LiveWindow>> {
    let mut found = Vec::new();
    for pool in [Pool::Gemini, Pool::ClaudeGpt] {
        let reading = pools.get(pool)?;
        let mut windows = Vec::new();
        for b in &reading.buckets {
            let (Some(window), Some(remaining)) = (b.window, b.remaining) else {
                continue;
            };
            if b.disabled || !b.fraction || !(0.0..=1.0).contains(&remaining) {
                continue;
            }
            // Round the percentage itself. Scaling first can turn a nearby value
            // into an exact half and round it the other way (usage.live_windows).
            let percent = (1.0 - remaining) * 100.0;
            let mut used = format!("{percent:.6}").parse::<f64>().ok()?;
            if remaining > 0.0 && used >= 100.0 {
                used = 99.999999;
            }
            let reset_at = b
                .reset_at
                .filter(|r| (1.0..=4_102_444_800.0).contains(&r.trunc()))
                .map(|r| r as u64);
            windows.push(LiveWindow {
                pool,
                window,
                used_percent: used,
                window_minutes: window.minutes(),
                reset_at,
            });
        }
        windows.sort_by_key(|w| w.window);
        found.extend(windows);
    }
    (!found.is_empty() && found.len() <= 4).then_some(found)
}
