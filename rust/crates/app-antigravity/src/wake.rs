//! Wake timer decisions. The caller owns the timer, permission query and watch, and supplies their facts.
use crate::{
    errors::Pool,
    models,
    quota::Pools,
    resets::{self, Counted, Rule},
    switching::{self, Picks},
};

pub const WATCH_EVERY: u64 = 15;
pub const STALE: u64 = 180;
pub const ASK_EVERY: f64 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due {
    None,
    At(f64),
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Earliest {
    pub at: Option<f64>,
    pub unknown: bool,
}

/// An unread source is remembered without hiding a different, known occasion.
pub fn earliest(now: f64, times: impl IntoIterator<Item = Due>) -> Earliest {
    let mut found = Earliest::default();
    if !now.is_finite() {
        return Earliest {
            at: None,
            unknown: true,
        };
    }
    for time in times {
        match time {
            Due::At(at) if at.is_finite() && at > 0.0 => {
                if at > now {
                    found.at = Some(found.at.map_or(at, |old| old.min(at)));
                }
            }
            Due::At(_) | Due::Unknown => found.unknown = true,
            Due::None => {}
        }
    }
    found
}

#[derive(Clone, Copy, Debug)]
pub struct Recovery<'a> {
    pub state: Option<&'a str>,
    pub usage_limit: Option<bool>,
    pub held: Option<bool>,
    pub retry_at: Option<f64>,
    pub reset_at: Option<f64>,
    pub not_before: Option<f64>,
    pub blocked_pool: Pool,
}

/// `domain/public.eligible_at`, only for the waiting usage-limit recoveries wake cares about.
pub fn recovery_due(r: Recovery<'_>) -> Due {
    if r.usage_limit == Some(false)
        || r.held == Some(true)
        || r.state
            .is_some_and(|state| !switching::is_waiting_state(state))
    {
        return Due::None;
    }
    if r.usage_limit.is_none() || r.held.is_none() || r.state.is_none() {
        return Due::Unknown;
    }
    let times = [r.retry_at, r.reset_at, r.not_before];
    if times
        .iter()
        .flatten()
        .any(|at| !at.is_finite() || *at < 0.0)
    {
        return Due::Unknown;
    }
    times
        .into_iter()
        .flatten()
        .filter(|at| *at > 0.0)
        .reduce(f64::max)
        .map_or(Due::None, Due::At)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Armed {
    pub runtime: Option<bool>,
    pub stored: Option<bool>,
}
impl Armed {
    pub fn acting(self) -> Option<bool> {
        match (self.runtime, self.stored) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        }
    }
}

fn enabled(armed: Armed, when: impl FnOnce() -> Due) -> Due {
    match armed.acting() {
        Some(true) => when(),
        Some(false) => Due::None,
        None => Due::Unknown,
    }
}

/// A rule's due time and its next counted reset both contribute if its capability is on.
pub fn reset_due(
    armed: Armed,
    rule: Rule,
    row: Option<Counted>,
    due_at: Option<f64>,
    now: f64,
) -> Earliest {
    match armed.acting() {
        Some(true) => earliest(
            now,
            [
                due_at.map_or(Due::None, Due::At),
                resets::next_due(rule, row).map_or(Due::None, Due::At),
            ],
        ),
        Some(false) => Earliest::default(),
        None => Earliest {
            at: None,
            unknown: true,
        },
    }
}

/// The pause belongs to the exact reset it named; a newer reading can make the old pause irrelevant.
pub fn pause_due(armed: Armed, paused_reset: Option<f64>, reset: Option<f64>) -> Due {
    enabled(armed, || match (paused_reset, reset) {
        (Some(held), Some(at)) if held == at => Due::At(held),
        (Some(_), None) => Due::Unknown,
        _ => Due::None,
    })
}

/// The caller supplies the corresponding anchor function's next occasion (including its next look).
pub fn anchor_due(armed: Armed, occasion: Due) -> Due {
    enabled(armed, || occasion)
}

/// A sent wrap-up without its after-reset continuation contributes the window's close time.
pub fn wrap_due(
    armed: Armed,
    after_reset: Option<bool>,
    sent: Option<bool>,
    follow_up: Option<bool>,
    reset: Option<f64>,
) -> Due {
    enabled(armed, || match (after_reset, sent, follow_up) {
        (Some(false), _, _) | (_, Some(false), _) | (_, _, Some(true)) => Due::None,
        (Some(true), Some(true), Some(false)) => {
            reset.map_or(Due::Unknown, |at| Due::At(at + resets::CLOSE_AFTER))
        }
        _ => Due::Unknown,
    })
}

/// When both pools are spent, the other pool might return first. No held or postponed record wakes early.
pub fn earlier_pool_reset(
    armed: Armed,
    r: Recovery<'_>,
    picks: Picks<'_>,
    reading: Option<&Pools>,
    now: f64,
) -> Due {
    enabled(armed, || {
        if r.usage_limit == Some(false)
            || r.held == Some(true)
            || r.state
                .is_some_and(|state| !switching::is_waiting_state(state))
        {
            return Due::None;
        }
        if recovery_due(r) == Due::Unknown {
            return Due::Unknown;
        }
        let Some((Some(picked), pool)) = picks.for_pool(r.blocked_pool) else {
            return Due::None;
        };
        if models::prefix(picked) != pool {
            return Due::Unknown;
        }
        let Some(entry) = reading.and_then(|p| p.get(pool)) else {
            return Due::Unknown;
        };
        match entry.available {
            Some(false) => match entry.reset_at {
                Some(at) if at.is_finite() && at > now => {
                    Due::At(at.max(r.not_before.unwrap_or(0.0)))
                }
                Some(at) if at.is_finite() => Due::None,
                _ => Due::Unknown,
            },
            Some(true) => Due::None,
            None => Due::Unknown,
        }
    })
}

pub fn lead(raw: Option<i64>) -> u64 {
    match raw {
        Some(n @ (1 | 2 | 5)) => n as u64,
        _ => 2,
    }
}

pub fn stale_after(poll: Option<i64>) -> u64 {
    match poll {
        Some(n @ 1..=3600) => STALE.max(2 * n as u64 + WATCH_EVERY),
        _ => STALE,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Permission {
    pub asked_at: Option<f64>,
    pub allowed: Option<bool>,
}

pub fn ask_permission(previous: Permission, now: f64) -> bool {
    previous
        .asked_at
        .is_none_or(|at| !(0.0..ASK_EVERY).contains(&(now - at)))
}

/// A permission query that fails leaves the allowance unknown, and therefore cancels the timer.
pub fn permission_read(previous: Permission, now: f64, answer: Option<bool>) -> (Permission, bool) {
    (
        Permission {
            asked_at: Some(now),
            allowed: answer,
        },
        answer != Some(true) && (previous.asked_at.is_none() || previous.allowed == Some(true)),
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Timer {
    None,
    Cancel,
    AskPermission,
    Keep,
    Set { at: f64, first: bool },
}

/// Pick a timer action, asking the OS for permission only when a future wake is actually needed.
pub fn timer(
    due: Earliest,
    now: f64,
    lead_minutes: Option<i64>,
    current: Option<f64>,
    permission: Permission,
) -> Timer {
    let cancel = || {
        if current.is_some() {
            Timer::Cancel
        } else {
            Timer::None
        }
    };
    let Some(at) = due
        .at
        .filter(|at| at.is_finite() && now.is_finite())
        .map(|at| at - lead(lead_minutes) as f64 * 60.0)
        .filter(|at| *at > now)
    else {
        return cancel();
    };
    if ask_permission(permission, now) {
        return Timer::AskPermission;
    }
    if permission.allowed != Some(true) {
        return cancel();
    }
    if current == Some(at) {
        Timer::Keep
    } else {
        Timer::Set {
            at,
            first: current.is_none(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetResult {
    Watch { count_set: bool },
    Cancel,
}
pub fn timer_set(first: bool, succeeded: Option<bool>) -> SetResult {
    if succeeded == Some(true) {
        SetResult::Watch { count_set: first }
    } else {
        SetResult::Cancel
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    Stop,
    Continue,
    Cancel,
}

/// The timer is withdrawn after the last tick becomes stale, a pause, or either arming state changes.
pub fn watch(
    current: Option<f64>,
    armed: Armed,
    paused: Option<bool>,
    ticked: Option<f64>,
    stale: u64,
    now: f64,
) -> Watch {
    if current.is_none() {
        return Watch::Stop;
    }
    if armed.acting() == Some(true)
        && paused == Some(false)
        && ticked.is_some_and(|at| (0.0..stale as f64).contains(&(now - at)))
    {
        Watch::Continue
    } else {
        Watch::Cancel
    }
}
