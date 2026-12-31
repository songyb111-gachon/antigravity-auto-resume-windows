//! Per-pool occasion memory and durable edits. There is no timer or launch here.
use super::{Occurrence, Stamps, after_reset_on, reset_due, slot_due};
use serde_json::Value;

pub const WINDOW_SECONDS: f64 = 18000.0;
pub const DAY: f64 = 86400.0;
pub const STEADY_GAP: f64 = 300.0;
pub const SLOT_GRACE: f64 = 1800.0;
pub const AFTER_RESET: f64 = 60.0;
pub const LEARN_EVERY: f64 = 1800.0;
pub const LOOK_EVERY: f64 = 15.0;
pub const RETRY_EVERY: f64 = 300.0;
pub const OFFSET_TOLERANCE: f64 = 600.0;
pub const PER_DAY: i64 = 5;
pub const TIMEOUT: u64 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Slot,
    Reset,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Occasion {
    pub kind: Kind,
    pub at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Running,
    Weekly,
    Paused,
    SignedOut,
    Unreadable,
    Home,
    Once,
    Folder,
    State,
    Ceiling,
    NearLimit,
}
impl Skip {
    pub fn passing(self) -> bool {
        matches!(
            self,
            Self::Unreadable
                | Self::SignedOut
                | Self::Paused
                | Self::Home
                | Self::Folder
                | Self::State
        )
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "skip_running",
            Self::Weekly => "skip_weekly",
            Self::Paused => "skip_paused",
            Self::SignedOut => "skip_signed_out",
            Self::Unreadable => "skip_unreadable",
            Self::Home => "skip_home",
            Self::Once => "skip_once",
            Self::Folder => "skip_folder",
            Self::State => "skip_state",
            Self::Ceiling => "skip_ceiling",
            Self::NearLimit => "skip_near_limit",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct First {
    pub at: f64,
    pub occasion: Occasion,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub occasion: Occasion,
    pub reason: Skip,
    pub next_at: f64,
    pub until: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Memory {
    pub first: Option<First>,
    pub held: Option<Held>,
    pub learned: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stored {
    pub occasion: Stamps,
    pub started_at: Option<i64>,
    pub fixed_at: Option<i64>,
    pub retry_until: Option<i64>,
    pub stopped_at: Option<i64>,
    pub day: Option<i64>,
    pub count: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    Started,
    Fixed,
    SeenReset,
    SlotDone,
    ResetDone,
    RetryUntil,
    Stopped,
    NextLook,
    Day,
    Count,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Skip(Skip),
    Started,
    Fixed,
    Unfixed,
    Failed,
    TimedOut,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Writes {
    pub stamps: Vec<(Stamp, Option<i64>)>,
    pub counts: Vec<Count>,
}
impl Writes {
    pub(super) fn stamp(&mut self, key: Stamp, at: i64) {
        self.stamps.push((key, Some(at)));
    }
    pub(super) fn clear(&mut self, key: Stamp) {
        self.stamps.push((key, None));
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Idle,
    Wait,
    Try {
        occasion: Occasion,
        first: Option<First>,
    },
    Finish(Held),
    Learn,
    Unknown,
}

/// Select the next errand in Python's order: a second reading, held occasion, time, reset, then learning.
pub fn step_pool(
    memory: Memory,
    stored: Stored,
    options: &Value,
    now: f64,
    running: bool,
    zone: &Occurrence<'_>,
) -> Step {
    if !now.is_finite() {
        return Step::Unknown;
    }
    if running {
        return Step::Wait;
    }
    if let Some(first) = memory.first {
        return if now < first.at + STEADY_GAP {
            Step::Wait
        } else {
            Step::Try {
                occasion: first.occasion,
                first: Some(first),
            }
        };
    }
    if let Some(held) = memory.held {
        return if now < held.next_at {
            Step::Wait
        } else if now >= held.until {
            Step::Finish(held)
        } else {
            Step::Try {
                occasion: held.occasion,
                first: None,
            }
        };
    }
    if let Some(at) = slot_due(options, now, stored.occasion.slot_done, zone) {
        return Step::Try {
            occasion: Occasion {
                kind: Kind::Slot,
                at,
            },
            first: None,
        };
    }
    if let Some(at) = reset_due(
        options,
        now,
        stored.occasion.seen_reset,
        stored.occasion.reset_done,
    ) {
        return Step::Try {
            occasion: Occasion {
                kind: Kind::Reset,
                at,
            },
            first: None,
        };
    }
    if after_reset_on(options)
        && stored.occasion.seen_reset.is_none_or(|at| at as f64 <= now)
        && memory.learned.is_none_or(|at| now - at >= LEARN_EVERY)
    {
        Step::Learn
    } else {
        Step::Idle
    }
}

pub fn tick_due(last: Option<f64>, now: f64) -> bool {
    now.is_finite() && last.is_none_or(|at| !(0.0..LOOK_EVERY).contains(&(now - at)))
}

/// Learn from a reading that arrived, even if it shows no running reset.
pub fn learn_reset(memory: &mut Memory, now: f64, readable: bool, reset: Option<i64>) -> Writes {
    let mut writes = Writes::default();
    if readable && now.is_finite() {
        memory.learned = Some(now);
        if let Some(at) = reset.filter(|at| *at as f64 > now) {
            writes.stamp(Stamp::SeenReset, at);
        }
    }
    writes
}

fn clear_occasion(memory: &mut Memory, writes: &mut Writes, occasion: Occasion) {
    memory.first = None;
    memory.held = None;
    writes.clear(Stamp::RetryUntil);
    writes.clear(Stamp::NextLook);
    writes.stamp(
        match occasion.kind {
            Kind::Slot => Stamp::SlotDone,
            Kind::Reset => Stamp::ResetDone,
        },
        occasion.at,
    );
}

/// End one occasion and its retry stamps. A passing failure keeps its own stopped time for Pending.
pub fn finish_occasion(memory: &mut Memory, occasion: Occasion, reason: Skip, now: f64) -> Writes {
    let mut writes = Writes::default();
    clear_occasion(memory, &mut writes, occasion);
    if reason.passing() {
        writes.stamp(Stamp::Stopped, now as i64);
    }
    writes.counts.push(Count::Skip(reason));
    writes
}

/// Keep a transient failure open only as long as the occasion permits it.
pub fn hold_or_finish(
    memory: &mut Memory,
    occasion: Occasion,
    reason: Skip,
    now: f64,
    next_at: Option<f64>,
    until: Option<f64>,
) -> Writes {
    memory.first = None;
    if !reason.passing()
        && !(occasion.kind == Kind::Reset
            && matches!(reason, Skip::Weekly | Skip::Ceiling | Skip::NearLimit))
    {
        return finish_occasion(memory, occasion, reason, now);
    }
    let limit = until.unwrap_or(
        occasion.at as f64
            + if occasion.kind == Kind::Slot {
                SLOT_GRACE
            } else {
                WINDOW_SECONDS
            },
    );
    let next = next_at.unwrap_or(now + RETRY_EVERY);
    if !limit.is_finite() || !next.is_finite() || !now.is_finite() || now >= limit || next > limit {
        return finish_occasion(memory, occasion, reason, now);
    }
    memory.held = Some(Held {
        occasion,
        reason,
        next_at: next,
        until: limit,
    });
    let mut writes = Writes::default();
    writes.stamp(Stamp::RetryUntil, limit as i64);
    writes.stamp(Stamp::NextLook, next as i64);
    writes
}

/// A new UTC day has no starts; a corrupt count for this day cannot establish remaining allowance.
pub fn daily_count(stored: Stored, now: f64) -> Option<i64> {
    if !now.is_finite() {
        return None;
    }
    let day = (now / DAY).floor() as i64;
    if stored.day == Some(day) {
        stored.count.filter(|n| *n >= 0)
    } else {
        Some(0)
    }
}

/// The caller commits these edits atomically, inside its guard, before starting a child.
pub(super) fn reserve(
    memory: &mut Memory,
    stored: Stored,
    occasion: Occasion,
    now: f64,
) -> Option<Writes> {
    let count = daily_count(stored, now)?.checked_add(1)?;
    if count > PER_DAY {
        return None;
    }
    memory.first = None;
    memory.held = None;
    let mut writes = Writes::default();
    writes.clear(Stamp::RetryUntil);
    writes.clear(Stamp::NextLook);
    writes.stamp(Stamp::Started, now as i64);
    writes.stamp(Stamp::Day, (now / DAY).floor() as i64);
    writes.stamp(Stamp::Count, count);
    writes.stamp(
        match occasion.kind {
            Kind::Slot => Stamp::SlotDone,
            Kind::Reset => Stamp::ResetDone,
        },
        occasion.at,
    );
    writes.counts.push(Count::Started);
    Some(writes)
}

/// Compatibility summary stamps are projections of two independent pools.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub fixed: Option<i64>,
    pub retry: Option<i64>,
    pub stopped: Option<i64>,
    pub next_look: Option<f64>,
}
pub fn summary(pools: &[Stored], now: f64) -> Summary {
    Summary {
        fixed: pools
            .iter()
            .filter_map(|s| s.fixed_at)
            .filter(|at| *at as f64 > now)
            .min(),
        retry: pools
            .iter()
            .filter_map(|s| s.retry_until)
            .filter(|at| *at as f64 > now)
            .min(),
        stopped: pools.iter().filter_map(|s| s.stopped_at).max(),
        next_look: pools
            .iter()
            .filter_map(|s| s.occasion.next_look)
            .filter(|at| *at > now && at.is_finite())
            .reduce(f64::min),
    }
}
