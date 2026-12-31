//! Preflight, second reading and verification of a pool anchor. All observations are supplied by the caller.
use super::{
    AFTER_RESET, Count, First, Kind, Memory, OFFSET_TOLERANCE, Occasion, PER_DAY, SLOT_GRACE,
    STEADY_GAP, Skip, Stamp, State, Stored, WINDOW_SECONDS, Writes, daily_count, finish_occasion,
    hold_or_finish, judge_one, reserve, reset,
};
use crate::{
    errors::Pool,
    models,
    quota::{Bucket, Pools, Window},
    switching::Listed,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObservedTime {
    None,
    At(f64),
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub enum Read<'a> {
    Unsupported,
    Pending,
    Sample { at: f64, pools: &'a Pools },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateFact {
    NotAsked,
    Yes,
    No,
    Unknown,
}

pub struct AttemptFacts<'a> {
    pub pool: Pool,
    pub model: &'a str,
    pub now: f64,
    pub occasion: Occasion,
    pub stored: Stored,
    pub stored_known: bool,
    pub enabled: Option<bool>,
    pub observe_only: Option<bool>,
    pub recent_switch: ObservedTime,
    pub paused_reset: ObservedTime,
    pub running: Option<bool>,
    pub version_safe: Option<bool>,
    pub read: Read<'a>,
    // None means that the caller has not yet taken this next step.
    pub listed: Option<Listed>,
    pub folder_safe: GateFact,
    pub guard: GateFact,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Unknown,
    WaitReading,
    WaitSecond,
    ListModel,
    PrepareFolder,
    EnterGuard,
    Reserve,
    Held,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub action: Action,
    pub writes: Writes,
}

fn action(action: Action) -> Decision {
    Decision {
        action,
        writes: Writes::default(),
    }
}

fn skip(
    memory: &mut Memory,
    f: &AttemptFacts<'_>,
    reason: Skip,
    next: Option<f64>,
    until: Option<f64>,
) -> Decision {
    let writes = hold_or_finish(memory, f.occasion, reason, f.now, next, until);
    Decision {
        action: if memory.held.is_some() {
            Action::Held
        } else {
            Action::Finished
        },
        writes,
    }
}

fn finish(memory: &mut Memory, f: &AttemptFacts<'_>, reason: Skip) -> Decision {
    Decision {
        action: Action::Finished,
        writes: finish_occasion(memory, f.occasion, reason, f.now),
    }
}

fn recent(now: f64, at: f64) -> bool {
    (0.0..WINDOW_SECONDS).contains(&(now - at))
}

fn fresh(now: f64, at: f64) -> bool {
    (0.0..=STEADY_GAP).contains(&(now - at))
}

// An amount is not a full fraction. The judge of a window goes by its last bucket, as the reference does; a launch
// spends, so every bucket that names the window has to say the same, and the pool itself that it can be used.
fn idle_fractions(pool: Pool, pools: &Pools) -> bool {
    pools.get(pool).is_some_and(|r| {
        let idle = |b: &Bucket| {
            b.fraction
                && !b.disabled
                && b.remaining.is_some_and(|left| {
                    if b.window == Some(Window::FiveHours) {
                        b.reset_at.is_none() && left == 1.0
                    } else {
                        left > 0.0 && left <= 1.0
                    }
                })
        };
        r.available == Some(true)
            && [Window::FiveHours, Window::Weekly]
                .into_iter()
                .all(|window| {
                    let mut named = r.buckets.iter().filter(|b| b.window == Some(window));
                    named.clone().next().is_some() && named.all(idle)
                })
    })
}

/// No `Reserve` is permission to launch until its stamps and daily count have been durably committed under the guard.
pub fn try_occasion(memory: &mut Memory, f: &AttemptFacts<'_>) -> Decision {
    if !f.now.is_finite() {
        return action(Action::Unknown);
    }
    if !f.stored_known || f.pool == Pool::Unknown || models::prefix(f.model) != f.pool {
        return skip(memory, f, Skip::State, None, None);
    }
    if f.enabled != Some(true) || f.observe_only != Some(false) {
        return skip(memory, f, Skip::Paused, None, None);
    }
    if let Some(at) = f.stored.started_at {
        if at as f64 > f.now {
            return skip(memory, f, Skip::State, None, None);
        }
        if recent(f.now, at as f64) {
            return finish(memory, f, Skip::Once);
        }
    }
    match f.recent_switch {
        ObservedTime::At(at) if recent(f.now, at) => {
            let mut out = finish(memory, f, Skip::Once);
            out.writes
                .stamps
                .insert(0, (Stamp::Started, Some(at as i64)));
            return out;
        }
        ObservedTime::Unknown => return skip(memory, f, Skip::Unreadable, None, None),
        ObservedTime::At(at) if !at.is_finite() || at > f.now => {
            return skip(memory, f, Skip::Unreadable, None, None);
        }
        _ => {}
    }
    match daily_count(f.stored, f.now) {
        Some(n) if n >= PER_DAY => return skip(memory, f, Skip::Ceiling, None, None),
        None => return skip(memory, f, Skip::State, None, None),
        _ => {}
    }
    match f.paused_reset {
        ObservedTime::At(at) if at.is_finite() => {
            return skip(
                memory,
                f,
                Skip::NearLimit,
                Some(at + AFTER_RESET),
                Some(at + WINDOW_SECONDS),
            );
        }
        ObservedTime::None => {}
        _ => return skip(memory, f, Skip::Unreadable, None, None),
    }
    match f.running {
        Some(true) => return finish(memory, f, Skip::Running),
        None => return skip(memory, f, Skip::Unreadable, None, None),
        Some(false) => {}
    }
    if f.version_safe != Some(true) {
        return skip(memory, f, Skip::Home, None, None);
    }
    // Asleep between its two looks, the PC can wake days later. A first look that old proves no five steady minutes,
    // and a time of day that has passed is not made up for.
    if memory
        .first
        .is_some_and(|first| f.now - first.at >= SLOT_GRACE)
    {
        if f.occasion.kind == Kind::Slot && f.now >= f.occasion.at as f64 + SLOT_GRACE {
            return finish(memory, f, Skip::Unreadable);
        }
        memory.first = None;
    }
    let (at, pools) = match f.read {
        Read::Unsupported => return skip(memory, f, Skip::Unreadable, None, None),
        Read::Pending => return action(Action::WaitReading),
        Read::Sample { at, pools } => (at, pools),
    };
    if !fresh(f.now, at) {
        return action(Action::WaitReading);
    }
    if let Some(first) = memory.first {
        if first.occasion != f.occasion || !first.at.is_finite() || first.at > f.now {
            return skip(memory, f, Skip::State, None, None);
        }
        if at - first.at < STEADY_GAP {
            return action(Action::WaitReading);
        }
    }
    match judge_one(f.pool, pools) {
        State::Running => {
            let mut out = finish(memory, f, Skip::Running);
            if let Some(at) = reset(f.pool, pools, Window::FiveHours, f.now) {
                out.writes.stamps.insert(0, (Stamp::SeenReset, Some(at)));
            }
            return out;
        }
        State::WeeklyFull => {
            if f.occasion.kind == Kind::Reset
                && let Some(at) = reset(f.pool, pools, Window::Weekly, f.now)
            {
                return skip(
                    memory,
                    f,
                    Skip::Weekly,
                    Some(at as f64 + AFTER_RESET),
                    Some(at as f64 + WINDOW_SECONDS),
                );
            }
            return finish(memory, f, Skip::Weekly);
        }
        State::Idle if idle_fractions(f.pool, pools) => {}
        _ => return skip(memory, f, Skip::Unreadable, None, None),
    }
    if memory.first.is_none() {
        memory.first = Some(First {
            at,
            occasion: f.occasion,
        });
        let mut writes = Writes::default();
        writes.stamp(Stamp::NextLook, (at + STEADY_GAP) as i64);
        return Decision {
            action: Action::WaitSecond,
            writes,
        };
    }
    match f.listed {
        None => return action(Action::ListModel),
        Some(Listed::Present) => {}
        _ => return skip(memory, f, Skip::Unreadable, None, None),
    }
    match f.folder_safe {
        GateFact::NotAsked => return action(Action::PrepareFolder),
        GateFact::No | GateFact::Unknown => return skip(memory, f, Skip::Folder, None, None),
        GateFact::Yes => {}
    }
    match f.guard {
        GateFact::NotAsked => return action(Action::EnterGuard),
        GateFact::No | GateFact::Unknown => return skip(memory, f, Skip::Paused, None, None),
        GateFact::Yes => {}
    }
    match reserve(memory, f.stored, f.occasion, f.now) {
        Some(writes) => Decision {
            action: Action::Reserve,
            writes,
        },
        None => skip(memory, f, Skip::State, None, None),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TurnOnPool {
    pub running: Option<bool>,
    pub pool: Pool,
}

/// One uncertain row cannot prove that the pool is idle. A known running turn wins over uncertainty.
pub fn running_on_pool(pool: Pool, turns: Option<&[TurnOnPool]>) -> Option<bool> {
    if pool == Pool::Unknown {
        return None;
    }
    let mut unknown = false;
    for row in turns? {
        if row.pool == pool && row.running == Some(true) {
            return Some(true);
        }
        if row.running != Some(false) && (row.pool == pool || row.pool == Pool::Unknown) {
            unknown = true;
        }
    }
    if unknown { None } else { Some(false) }
}

#[derive(Clone, Copy, Debug)]
pub struct ChildEnd {
    pub started_at: f64,
    pub finished_at: Option<f64>,
    pub returncode: Option<i32>,
    pub timed_out: Option<bool>,
}

/// Verify using one live reading after the child ended; never retry a launched occasion on failed verification.
pub fn settle(pool: Pool, child: ChildEnd, read: Read<'_>, now: f64) -> Option<Writes> {
    let mut writes = Writes::default();
    let code = if child.timed_out == Some(true) {
        Count::TimedOut
    } else if child.returncode != Some(0) || child.timed_out.is_none() {
        Count::Failed
    } else {
        match read {
            Read::Unsupported => Count::Unfixed,
            Read::Pending => return None,
            Read::Sample { at, pools } => {
                if !fresh(now, at)
                    || !child
                        .finished_at
                        .is_some_and(|end| end.is_finite() && end >= child.started_at && at >= end)
                {
                    return None;
                }
                let reset_at = super::last(pools, pool, Window::FiveHours)
                    .filter(|bucket| !bucket.disabled)
                    .and_then(|bucket| bucket.reset_at)
                    .filter(|at| at.is_finite() && *at > now);
                match reset_at {
                    Some(at) if at <= child.started_at + WINDOW_SECONDS + OFFSET_TOLERANCE => {
                        writes.stamp(Stamp::Fixed, at as i64);
                        writes.stamp(Stamp::SeenReset, at as i64);
                        writes.clear(Stamp::Stopped);
                        Count::Fixed
                    }
                    _ => Count::Unfixed,
                }
            }
        }
    };
    writes.counts.push(code);
    Some(writes)
}
