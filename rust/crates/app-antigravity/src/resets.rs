//! Counting the four quota windows and scheduling a person's reset message.
use crate::{
    errors::Pool,
    quota::{LiveWindow, Pools, Window, live_windows},
};

mod messages;
pub use messages::*;

pub const TOL: f64 = 600.0;
pub const CLOSE_AFTER: f64 = 60.0;
pub const POLL: f64 = 900.0;
pub const AFTER_FAILED: f64 = 300.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Family {
    pub pool: Pool,
    pub window: Window,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counted {
    pub open_reset_at: Option<f64>,
    pub open_full: bool,
    pub last_closed_at: Option<f64>,
    pub resets: u64,
    pub hits: u64,
    pub seen_at: Option<f64>,
    pub misses: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Gap,
    Reset,
    Opened,
    Hit,
    Missing,
    Gone,
}

/// Close a known window by time, including after a restart. Overflow leaves the count unknown.
pub fn by_time(mut row: Counted, now: f64) -> Option<(Counted, bool)> {
    if !now.is_finite() || row.open_reset_at.is_some_and(|at| !at.is_finite()) {
        return None;
    }
    if let Some(opened) = row.open_reset_at
        && now >= opened + CLOSE_AFTER
    {
        row = close(row, opened)?;
        return Some((row, true));
    }
    Some((row, false))
}

fn close(mut row: Counted, at: f64) -> Option<Counted> {
    row.resets = row.resets.checked_add(1)?;
    row.last_closed_at = Some(at);
    row.open_reset_at = None;
    row.open_full = false;
    Some(row)
}

/// A confirmed early lift closes only the window it names, once.
pub fn early_close(row: Counted, family: Family, lift: Lift) -> Option<Counted> {
    if lift.pool == family.pool
        && family.pool != Pool::Unknown
        && lift.reset.is_finite()
        && lift.at.is_finite()
        && row
            .open_reset_at
            .is_some_and(|at| (at - lift.reset).abs() <= TOL)
    {
        close(row, lift.at.trunc())
    } else {
        Some(row)
    }
}

/// One successful reading of this family. None is a missing window; Err is an unreadable reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen<'a> {
    Window(&'a LiveWindow),
    Missing,
    Resting,
    Unknown,
}

pub fn family_window(windows: &[LiveWindow], family: Family) -> Option<&LiveWindow> {
    // Python's max keeps the first of equal percentages.
    windows
        .iter()
        .filter(|w| w.pool == family.pool && w.window == family.window)
        .reduce(|a, b| {
            if b.used_percent > a.used_percent {
                b
            } else {
                a
            }
        })
}

/// Project one family of a live quota reading using the existing fraction-window parser.
pub fn observed<'a>(pools: &Pools, windows: Option<&'a [LiveWindow]>, family: Family) -> Seen<'a> {
    let Some(windows) = windows else {
        return Seen::Unknown;
    };
    let Some(pool) = pools.get(family.pool) else {
        return Seen::Unknown;
    };
    if let Some(window) = family_window(windows, family) {
        Seen::Window(window)
    } else if pool
        .buckets
        .iter()
        .any(|b| b.window == Some(family.window) && b.disabled)
    {
        Seen::Resting
    } else if pool.buckets.iter().any(|b| b.window == Some(family.window)) {
        Seen::Unknown
    } else {
        Seen::Missing
    }
}

pub fn advance(
    family: Family,
    mut row: Counted,
    seen: Seen<'_>,
    now: f64,
    early: bool,
) -> Option<(Counted, Vec<Event>)> {
    if !now.is_finite()
        || family.pool == Pool::Unknown
        || row.seen_at.is_some_and(|at| !at.is_finite() || at > now)
        || row.last_closed_at.is_some_and(|at| !at.is_finite())
    {
        return None;
    }
    if seen == Seen::Unknown {
        return None;
    }
    if seen == Seen::Resting {
        row.seen_at = Some(now);
        row.misses = 0;
        return Some((row, vec![]));
    }
    let mut events = Vec::new();
    if row
        .seen_at
        .is_some_and(|at| now - at > family.window.length().as_secs_f64())
    {
        events.push(Event::Gap);
    }
    let (mut row, reset) = by_time(row, now)?;
    if reset {
        events.push(Event::Reset);
    }
    let Seen::Window(window) = seen else {
        row.misses = row.misses.checked_add(1)?;
        events.push(if row.misses >= 3 {
            Event::Gone
        } else {
            Event::Missing
        });
        return Some((row, events));
    };
    if window.pool != family.pool
        || window.window != family.window
        || !(0.0..=100.0).contains(&window.used_percent)
    {
        return None;
    }
    row.misses = 0;
    row.seen_at = Some(now);
    let reset_at = window.reset_at.map(|at| at as f64);
    if early
        && row
            .open_reset_at
            .is_some_and(|opened| reset_at.is_none_or(|at| (at - opened).abs() > TOL))
    {
        // A missing reset on a partially used window is ambiguous, rather than evidence of a reset.
        if reset_at.is_none() && window.used_percent > 0.0 {
            return None;
        }
        row = close(row, now.trunc())?;
        events.push(Event::Reset);
    }
    if row.open_reset_at.is_none()
        && window.used_percent > 0.0
        && let Some(at) =
            reset_at.filter(|at| *at > now && *at > row.last_closed_at.unwrap_or(0.0) + TOL)
    {
        row.open_reset_at = Some(at);
        row.open_full = false;
        events.push(Event::Opened);
    }
    if row.open_reset_at.is_some() && window.used_percent >= 100.0 && !row.open_full {
        row.open_full = true;
        row.hits = row.hits.checked_add(1)?;
        events.push(Event::Hit);
    }
    Some((row, events))
}

/// A read may count once. Missing and failed readings have different retry paces.
pub fn reading_needed(now: f64, age: Option<f64>, good: bool, since: Option<f64>) -> Option<f64> {
    if !now.is_finite() {
        return None;
    }
    let needed = age.is_none_or(|age| {
        !age.is_finite()
            || age < 0.0
            || age > if good { POLL } else { AFTER_FAILED }
            || since.is_some_and(|at| now - age < at)
    });
    needed.then(|| since.map_or(POLL, |at| (now - at).clamp(0.0, POLL)))
}

pub fn reading_at(
    now: f64,
    age: Option<f64>,
    applied: Option<f64>,
    pools: &Pools,
) -> Option<(f64, Vec<LiveWindow>)> {
    let age = age.filter(|a| a.is_finite() && *a >= 0.0)?;
    let at = now - age;
    if !at.is_finite() || applied.is_some_and(|a| !a.is_finite() || at <= a + 1.0) {
        return None;
    }
    Some((at, live_windows(pools)?))
}

/// The most recent adoption or closed window needing a fresh reading.
pub fn wanted(now: f64, rules: &[Rule], rows: &[Counted]) -> Option<f64> {
    rules
        .iter()
        .filter(|r| r.state == RuleState::Counting && r.adopted_at.is_none())
        .map(|r| r.created_at)
        .chain(rows.iter().filter_map(|row| {
            row.last_closed_at
                .map(|at| at + CLOSE_AFTER)
                .filter(|at| *at <= now && row.seen_at.unwrap_or(0.0) < *at)
        }))
        .filter(|at| at.is_finite())
        .reduce(f64::max)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleState {
    Counting,
    Ready,
    Held,
    Done,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule {
    pub family: Family,
    pub state: RuleState,
    pub ordinal: u64,
    pub base: Option<u64>,
    pub adopted_at: Option<f64>,
    pub created_at: f64,
    pub credit: bool,
}

fn count(rule: Rule, row: Counted) -> u64 {
    if rule.credit { row.hits } else { row.resets }
}

pub fn due(rule: Rule, row: Option<Counted>) -> Option<bool> {
    if rule.state != RuleState::Counting {
        return Some(false);
    }
    let (Some(base), Some(row)) = (rule.base, row) else {
        return None;
    };
    Some(count(rule, row) >= base.checked_add(rule.ordinal)?)
}

pub fn next_due(rule: Rule, row: Option<Counted>) -> Option<f64> {
    if rule.credit || rule.state != RuleState::Counting {
        return None;
    }
    let row = row?;
    (row.resets.checked_add(1)? >= rule.base?.checked_add(rule.ordinal)?)
        .then_some(row.open_reset_at? + CLOSE_AFTER)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settle {
    Keep,
    Gap { ordinal: u64 },
    Gone { ordinal: u64 },
    Adopt { base: u64 },
}

/// Return the rule edit to write, after counting the reading.
pub fn settle(rule: Rule, row: Option<Counted>, events: &[Event], adopts: bool) -> Settle {
    let Some(row) = row.filter(|_| rule.state == RuleState::Counting) else {
        return Settle::Keep;
    };
    let ordinal = rule
        .ordinal
        .saturating_sub(
            rule.base
                .map_or(0, |base| count(rule, row).saturating_sub(base)),
        )
        .max(1);
    if events.contains(&Event::Gone) {
        Settle::Gone { ordinal }
    } else if events.contains(&Event::Gap) {
        Settle::Gap { ordinal }
    } else if rule.adopted_at.is_none() && adopts {
        Settle::Adopt {
            base: count(rule, row),
        }
    } else {
        Settle::Keep
    }
}
