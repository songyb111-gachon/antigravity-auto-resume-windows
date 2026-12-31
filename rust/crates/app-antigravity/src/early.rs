//! The early-reset probe and the request for it (`engine/earlyreset.py`, `control/earlycheck.py`).
use crate::errors::Pool;
use std::collections::BTreeSet;

pub const SPACING: f64 = 300.0;
pub const WINDOW: f64 = 30.0;
pub const LANDED: f64 = 90.0;
const KEPT_ANSWERS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    Checked,
    Asked,
    Found,
    Available,
    Lifted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Count {
    Probed,
    Lifted,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Writes {
    pub stamps: Vec<(Stamp, Option<i64>)>,
    pub counts: Vec<Count>,
}

impl Writes {
    fn stamp(&mut self, key: Stamp, time: Option<f64>) {
        self.stamps.push((key, time.map(|at| (at as i64).max(1))));
    }
}

#[derive(Clone, Copy, Debug)]
struct Answer {
    looked: f64,
    taken: f64,
}

#[derive(Debug, Default)]
struct PoolAnswers {
    reached: bool,
    answers: Vec<Answer>,
}

#[derive(Debug, Default)]
pub struct Probe {
    pub probe_at: Option<f64>,
    pub read_at: Option<f64>,
    pub lifted_at: Option<f64>,
    gemini: PoolAnswers,
    claude: PoolAnswers,
    released: BTreeSet<String>,
}

impl Probe {
    pub fn first_available_at(&self) -> Option<f64> {
        [&self.gemini, &self.claude]
            .into_iter()
            .filter_map(|pool| pool.answers.first().map(|a| a.looked))
            .reduce(f64::min)
    }

    fn pool_mut(&mut self, pool: Pool) -> Option<&mut PoolAnswers> {
        match pool {
            Pool::Gemini => Some(&mut self.gemini),
            Pool::ClaudeGpt => Some(&mut self.claude),
            Pool::Unknown => None,
        }
    }

    fn open(&self, now: f64, patient: bool) -> bool {
        match (self.probe_at, self.read_at, patient) {
            (Some(at), _, false) => recent(now, at, WINDOW),
            (Some(_), Some(at), true) => recent(now, at, LANDED),
            (Some(at), None, true) => recent(now, at, SPACING),
            _ => false,
        }
    }
}

fn recent(now: f64, at: f64, span: f64) -> bool {
    (0.0..span).contains(&(now - at))
}

fn asked_since(now: f64, asked: Option<f64>, opened: Option<f64>) -> bool {
    asked.is_some_and(|at| {
        recent(now, at, SPACING + 1.0) && opened.is_none_or(|start| at > start.trunc())
    })
}

#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    pub id: Option<&'a str>,
    pub usage_limit: Option<bool>,
    pub waiting: Option<bool>,
    pub not_before: Option<f64>,
    pub stopped_at: Option<f64>,
    pub blocked_pool: Pool,
    pub sending_pool: Option<Pool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Schedule {
    Defer,
    Early,
}

/// Release this record into a probe, starting one only when its pace permits.
pub fn schedule(
    state: &mut Probe,
    record: Record<'_>,
    now: f64,
    eligible_at: Option<f64>,
    asked: Option<f64>,
    patient: bool,
) -> (Schedule, Writes) {
    let mut writes = Writes::default();
    let Some(id) = record.id.filter(|id| !id.is_empty()) else {
        return (Schedule::Defer, writes);
    };
    if record.usage_limit != Some(true)
        || record.waiting != Some(true)
        || !now.is_finite()
        || !eligible_at.is_some_and(|at| at.is_finite() && at > now)
        || record
            .not_before
            .is_some_and(|at| !at.is_finite() || at > now)
    {
        return (Schedule::Defer, writes);
    }
    if !state.open(now, patient) {
        if state
            .read_at
            .or(state.probe_at)
            .is_some_and(|at| recent(now, at, SPACING))
            && !asked_since(now, asked, state.probe_at)
        {
            return (Schedule::Defer, writes);
        }
        let mut forgotten = false;
        for pool in [&mut state.gemini, &mut state.claude] {
            if !pool.reached && !pool.answers.is_empty() {
                forgotten = true;
                pool.answers.clear();
            }
            pool.reached = false;
        }
        if forgotten {
            writes.stamp(Stamp::Available, state.first_available_at());
        }
        state.probe_at = Some(now);
        state.read_at = None;
        state.released.clear();
        writes.stamp(Stamp::Checked, Some(now));
        writes.stamp(Stamp::Asked, None);
    }
    state.released.insert(id.to_owned());
    (Schedule::Early, writes)
}

/// Withdraw a release when a different capability's schedule answer won.
pub fn not_taken(state: &mut Probe, id: Option<&str>) {
    if let Some(id) = id {
        state.released.remove(id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Unrelated,
    Unknown,
    FirstReading,
    Confirmed,
}

/// The caller supplies the usage gate and the actual positive reading of the stopped pool.
/// Only `Confirmed` lifts the early-reset hold; `Unrelated` leaves another capability's gate alone.
pub fn gate(
    state: &mut Probe,
    record: Record<'_>,
    now: f64,
    usage_gate: bool,
    looked_early: bool,
    available: Option<bool>,
    reading_at: Option<f64>,
) -> (Gate, Writes) {
    let mut writes = Writes::default();
    if !usage_gate || !looked_early || !record.id.is_some_and(|id| state.released.contains(id)) {
        return (Gate::Unrelated, writes);
    }
    if record
        .sending_pool
        .is_some_and(|pool| pool != record.blocked_pool && pool != Pool::Unknown)
    {
        return (Gate::Unrelated, writes);
    }
    let (Some(opened), Some(taken), Some(stopped)) =
        (state.probe_at, reading_at, record.stopped_at)
    else {
        return (Gate::Unknown, writes);
    };
    if available != Some(true)
        || record.blocked_pool == Pool::Unknown
        || record.sending_pool == Some(Pool::Unknown)
        || !recent(now, taken, SPACING + 1.0)
        || !stopped.is_finite()
        || taken < stopped
        || taken < opened
    {
        return (Gate::Unknown, writes);
    }
    let looked = *state.read_at.get_or_insert_with(|| {
        writes.stamp(Stamp::Found, Some(opened));
        now
    });
    let Some(pool) = state.pool_mut(record.blocked_pool) else {
        return (Gate::Unknown, writes);
    };
    let new_first = !pool.reached && pool.answers.is_empty();
    if !pool.reached {
        pool.reached = true;
        pool.answers.push(Answer { looked, taken });
        if pool.answers.len() > KEPT_ANSWERS + 1 {
            pool.answers.remove(1);
        }
    }
    let confirmed = pool
        .answers
        .iter()
        .any(|a| a.taken >= stopped && looked - a.looked >= SPACING && taken - a.taken >= SPACING);
    if new_first {
        writes.stamp(Stamp::Available, state.first_available_at());
        writes.counts.push(Count::Probed);
    }
    if !confirmed {
        return (Gate::FirstReading, writes);
    }
    if state.lifted_at != Some(opened) {
        state.lifted_at = Some(opened);
        writes.counts.push(Count::Lifted);
        writes.stamp(Stamp::Lifted, Some(opened));
    }
    (Gate::Confirmed, writes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    UnknownCapability,
    NotOn,
    Unknown,
    NothingWaits,
    Coalesced,
    Request,
}

/// Decide whether a Retry now or Rescan click should write the two request stamps and wake the watcher.
pub fn check(
    registered: Option<bool>,
    armed: Option<bool>,
    waiting: Option<usize>,
    now: f64,
    checked: Option<f64>,
    asked: Option<f64>,
    core_asked: Option<bool>,
) -> Check {
    match (registered, armed, waiting) {
        (Some(false), _, _) => Check::UnknownCapability,
        (Some(true), Some(false), _) => Check::NotOn,
        (Some(true), Some(true), Some(0)) => Check::NothingWaits,
        (Some(true), Some(true), Some(_)) if now.is_finite() => {
            if checked.is_some_and(|at| recent(now, at, WINDOW))
                || (asked_since(now, asked, checked) && core_asked == Some(true))
            {
                Check::Coalesced
            } else {
                Check::Request
            }
        }
        _ => Check::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestResult {
    Asked,
    NotRunning,
    StateUnavailable,
}

/// A failed write or wake withdraws the request. The caller clears the capability stamp on either failure
/// and clears the core request when the wake failed after both writes succeeded.
pub fn finish_check(written: Option<bool>, running: Option<bool>) -> RequestResult {
    match (written, running) {
        (Some(true), Some(true)) => RequestResult::Asked,
        (Some(true), _) => RequestResult::NotRunning,
        _ => RequestResult::StateUnavailable,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Available,
    Limited,
    Unknown,
    NotRead,
}

#[derive(Clone, Copy, Debug)]
pub struct Observation {
    pub evaluated_at: Option<f64>,
    pub read: Read,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stamps {
    pub checked: Option<f64>,
    pub available: Option<f64>,
    pub lifted: Option<f64>,
    pub asked: Option<f64>,
    pub found: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub checked_at: Option<f64>,
    pub read: Option<Read>,
    pub available_at: Option<f64>,
    pub confirm_at: Option<f64>,
    pub lifted_at: Option<f64>,
    pub lifted: bool,
    pub waiting: Option<usize>,
    pub asked: bool,
}

/// Project the last probe for Pending. An inaccessible collection has an unknown count.
pub fn view(
    armed: Option<bool>,
    desktop: bool,
    now: f64,
    stamps: Stamps,
    rows: Option<&[Observation]>,
) -> Option<View> {
    if armed != Some(true) {
        return None;
    }
    let mut checked = stamps.checked.filter(|at| *at != 0.0 && at.is_finite());
    let mut read = checked.map(|at| {
        if stamps.found == Some(at) {
            Read::Available
        } else if let Some(rows) = rows {
            [Read::Available, Read::Limited, Read::Unknown]
                .into_iter()
                .find(|word| {
                    rows.iter().any(|row| {
                        row.read == *word && row.evaluated_at.is_some_and(|time| time >= at)
                    })
                })
                .unwrap_or(Read::NotRead)
        } else {
            Read::Unknown
        }
    });
    if desktop && read == Some(Read::Unknown) && checked.is_some_and(|at| recent(now, at, 60.0)) {
        checked = None;
        read = None;
    }
    Some(View {
        checked_at: checked,
        read,
        available_at: stamps.available,
        confirm_at: stamps
            .available
            .filter(|at| *at != 0.0)
            .map(|at| at + SPACING),
        lifted_at: stamps.lifted,
        lifted: checked.is_some() && checked == stamps.lifted,
        waiting: rows.map(<[Observation]>::len),
        asked: asked_since(now, stamps.asked, checked),
    })
}
