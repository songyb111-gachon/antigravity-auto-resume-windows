//! Local calendar conversion belongs to the caller. Adjacent days can be 23 or 25 hours apart.
use crate::{
    errors::Pool,
    models,
    quota::{Bucket, Pools, Window},
};
use serde_json::Value;
use std::collections::BTreeSet;

mod decision;
mod occasion;
pub use decision::*;
pub use occasion::*;

pub fn encode_time(hour: i64, minute: i64) -> Option<i64> {
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then(|| hour * 60 + minute + 2)
}

pub fn decode_time(value: i64) -> Option<i64> {
    (2..=1441).contains(&value).then(|| value - 2)
}

pub fn picked_times(options: &Value) -> BTreeSet<i64> {
    ["anchor_at_1", "anchor_at_2", "anchor_at_3"]
        .into_iter()
        .filter_map(|k| decode_time(options[k].as_i64()?))
        .collect()
}

pub fn after_reset_on(options: &Value) -> bool {
    options
        .get("anchor_after_reset")
        .is_none_or(|v| v.as_i64() == Some(1))
}

/// Convert (current epoch second, local day offset, minute of day) to epoch seconds.
pub type Occurrence<'a> = dyn Fn(i64, i32, i64) -> Option<i64> + 'a;

fn occasions<'a>(
    options: &Value,
    now: f64,
    offset: i32,
    zone: &'a Occurrence<'_>,
) -> impl Iterator<Item = i64> + 'a {
    picked_times(options).into_iter().flat_map(move |minute| {
        [0, offset]
            .into_iter()
            .filter_map(move |day| zone(now as i64, day, minute))
    })
}

pub fn slot_due(
    options: &Value,
    now: f64,
    done: Option<i64>,
    zone: &Occurrence<'_>,
) -> Option<i64> {
    occasions(options, now, -1, zone)
        .filter(|&at| at as f64 <= now && now < at as f64 + 1800.0 && done.is_none_or(|d| at > d))
        .max()
}

pub fn reset_due(options: &Value, now: f64, seen: Option<i64>, done: Option<i64>) -> Option<i64> {
    seen.filter(|&s| {
        after_reset_on(options) && now >= s as f64 + 60.0 && done.is_none_or(|d| s > d)
    })
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Stamps {
    pub slot_done: Option<i64>,
    pub seen_reset: Option<i64>,
    pub reset_done: Option<i64>,
    pub next_look: Option<f64>,
}

pub fn next_due_pool(
    options: &Value,
    now: f64,
    stamps: Stamps,
    zone: &Occurrence<'_>,
) -> Option<i64> {
    let reset = stamps
        .seen_reset
        .filter(|&s| after_reset_on(options) && stamps.reset_done.is_none_or(|d| s > d))
        .and_then(|s| s.checked_add(60));
    occasions(options, now, 1, zone)
        .filter(|&at| stamps.slot_done.is_none_or(|d| at > d))
        .chain(reset)
        .filter(|&at| at as f64 > now)
        .min()
}

pub fn pool_active<'a>(pool: Pool, options: &Value, wordings: &'a Value) -> Option<&'a str> {
    let key = match pool {
        Pool::Gemini => "anchor_gemini",
        Pool::ClaudeGpt => "anchor_claude_gpt",
        Pool::Unknown => return None,
    };
    let enabled = options
        .get(key)
        .map_or(pool == Pool::Gemini, |v| v.as_i64() == Some(1));
    let model = wordings[key].as_str()?.trim();
    (enabled && models::prefix(model) == pool).then_some(model)
}

pub fn next_due_any(
    options: &Value,
    wordings: &Value,
    now: f64,
    stamped: impl Fn(Pool) -> Stamps,
    zone: &Occurrence<'_>,
) -> Option<f64> {
    [Pool::Gemini, Pool::ClaudeGpt]
        .into_iter()
        .filter(|&pool| pool_active(pool, options, wordings).is_some())
        .flat_map(|pool| {
            let stamps = stamped(pool);
            [
                next_due_pool(options, now, stamps, zone).map(|n| n as f64),
                stamps.next_look,
            ]
        })
        .flatten()
        .filter(|at| at.is_finite() && *at > now)
        .reduce(f64::min)
}

fn last(reading: &Pools, pool: Pool, window: Window) -> Option<&Bucket> {
    reading
        .get(pool)?
        .buckets
        .iter()
        .rev()
        .find(|b| b.window == Some(window))
}

/// Idle describes an unstarted window. It is never permission to spend.
#[derive(Debug, Eq, PartialEq, Clone, Copy)]
pub enum State {
    Idle,
    Running,
    WeeklyFull,
    Unreadable,
}
use State::*;

pub fn judge_one(pool: Pool, reading: &Pools) -> State {
    let (Some(five), Some(weekly)) = (
        last(reading, pool, Window::FiveHours),
        last(reading, pool, Window::Weekly),
    ) else {
        return Unreadable;
    };
    if weekly.disabled || weekly.remaining.is_none_or(|n| n <= 0.0) || five.disabled {
        return WeeklyFull;
    }
    if five.reset_at.is_some() {
        return Running;
    }
    let (Some(f), Some(w)) = (five.remaining, weekly.remaining) else {
        return Unreadable;
    };
    if !f.is_finite()
        || !w.is_finite()
        || (five.fraction && f > 1.0)
        || (weekly.fraction && w > 1.0)
    {
        return Unreadable;
    }
    if f < 1.0 {
        return Running;
    }
    if weekly.reset_at.is_none() && w < 1.0 {
        return Unreadable;
    }
    Idle
}

pub fn judge_pool(
    pool: Pool,
    first: (Option<f64>, &Pools),
    second: (Option<f64>, &Pools),
) -> State {
    let (Some(a), Some(b)) = (first.0, second.0) else {
        return Unreadable;
    };
    if !a.is_finite() || !b.is_finite() || b - a < 300.0 {
        return Unreadable;
    }
    match judge_one(pool, first.1) {
        Idle => judge_one(pool, second.1),
        state => state,
    }
}

pub fn reset(pool: Pool, reading: &Pools, window: Window, now: f64) -> Option<i64> {
    let b = last(reading, pool, window)?;
    if window == Window::FiveHours && b.disabled {
        return None;
    }
    b.reset_at
        .filter(|at| at.is_finite() && *at > now)
        .map(|at| at as i64)
}
