//! Capacity retry duration and same-pool model fallback. The core's claim and retry ladder remain its own.
use crate::{
    admission,
    errors::{Category, Pool},
    switching::{
        self, ActiveSwitch, Decision, Facts, Listed, RecheckFacts, Row, RowState, Verdict, Why,
    },
    text,
};

pub const WAITS: [u64; 4] = [60, 120, 240, 300];
pub const SPACING: u64 = 60;
pub const PER_DAY: u64 = 96;
pub const MAX_SECONDS: u64 = 86400;

pub fn ceiling_hours(raw: Option<i64>) -> u64 {
    match raw {
        Some(h @ (1 | 2 | 3 | 4 | 6 | 8 | 12 | 24)) => h as u64,
        _ => 2,
    }
}

pub fn attempts(raw: Option<i64>) -> u64 {
    match raw {
        Some(n @ 1..=5) => n as u64,
        _ => 2,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Retry {
    Capacity,
    Defer,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Chain {
    First,
    Existing(Option<f64>),
    Unknown,
}

fn within(started: Option<f64>, now: f64, hours: Option<i64>) -> Retry {
    let Some(at) = started.filter(|at| at.is_finite() && now.is_finite()) else {
        return Retry::Unknown;
    };
    if (0.0..(ceiling_hours(hours) as f64 * 3600.0)).contains(&(now - at)) {
        Retry::Capacity
    } else {
        Retry::Defer
    }
}

/// Admission is still fenced by the exact structured Antigravity failure.
pub fn admission(
    failure: &admission::Facts<'_>,
    chain: Chain,
    now: f64,
    hours: Option<i64>,
) -> Retry {
    if !admission::admits(failure, "capacity") {
        return Retry::Defer;
    }
    match chain {
        Chain::First if now.is_finite() => Retry::Capacity,
        Chain::Existing(at) => within(at, now, hours),
        _ => Retry::Unknown,
    }
}

/// P3 only for a record known to have been admitted by the capacity capability.
pub fn gate(
    known_failure: bool,
    category: Category,
    admitted: Option<bool>,
    started: Option<f64>,
    now: f64,
    hours: Option<i64>,
) -> Retry {
    if !known_failure || category != Category::Server5xx || admitted == Some(false) {
        Retry::Defer
    } else if admitted.is_none() {
        Retry::Unknown
    } else {
        within(started, now, hours)
    }
}

/// Base wait for a zero-based retry count. Core applies its jitter and other bounds.
pub fn base_wait(continuations: u64) -> u64 {
    WAITS
        .get(usize::try_from(continuations).unwrap_or(usize::MAX))
        .copied()
        .unwrap_or(300)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Picks<'a> {
    pub gemini: Option<&'a str>,
    pub claude_gpt: Option<&'a str>,
}

impl<'a> Picks<'a> {
    pub fn for_pool(self, pool: Pool) -> Option<&'a str> {
        match pool {
            Pool::Gemini => self.gemini,
            Pool::ClaudeGpt => self.claude_gpt,
            Pool::Unknown => None,
        }
        .map(text::strip)
        .filter(|s| !s.is_empty())
    }
}

pub struct FallbackFacts<'a> {
    pub shared: Facts<'a>,
    pub ledger_known: bool,
    pub conversation_pool: Pool,
    pub category: Category,
    pub at_capacity: Option<bool>,
    pub continuations: Option<u64>,
    pub attempts: Option<i64>,
    pub picks: Picks<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandAside {
    OnPicked,
    OtherOwner,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FallbackDecision {
    pub selection: Decision,
    /// Settle this capability's old rows, even when a new offer is made.
    pub mark_returned: bool,
    pub why: Option<StandAside>,
}

impl FallbackDecision {
    /// A spent quota is ordinary for a fallback within that quota; it has no stand-aside counter.
    pub fn count(&self) -> Option<&'static str> {
        if self.why == Some(StandAside::OnPicked) {
            return Some("on_picked_model");
        }
        match &self.selection {
            Decision::Defer { why: Some(why), .. }
                if why.counts_stand_aside() && why.as_str() != "both_pools_spent" =>
            {
                Some(why.as_str())
            }
            _ => None,
        }
    }
}

fn defer(mark_returned: bool, why: Option<StandAside>, shared: Option<Why>) -> FallbackDecision {
    FallbackDecision {
        selection: Decision::Defer {
            why: shared,
            mark_returned: false,
        },
        mark_returned,
        why,
    }
}

/// Same-pool fallback at a due continuation, using the shared listing, quota and credit checks.
pub fn decide<F: FnOnce(&str) -> Listed>(facts: &FallbackFacts<'_>, list: F) -> FallbackDecision {
    let mut shared = facts.shared;
    if !shared.model_due {
        return defer(false, None, None);
    }
    if !facts.ledger_known
        || facts.conversation_pool == Pool::Unknown
        || shared.conversation_model.is_none()
    {
        return defer(false, Some(StandAside::Unknown), None);
    }
    shared.min_percent = Some(1);
    let mut mark_returned = false;
    if let Some(active) = shared.active {
        if active.from_pool != active.to_pool || active.to_pool == Pool::Unknown {
            return defer(false, Some(StandAside::Unknown), None);
        }
        if shared.conversation_model == Some(active.to_model)
            && let Some(first) = active.from_model
        {
            if facts.conversation_pool != active.from_pool {
                return defer(false, Some(StandAside::OtherOwner), None);
            }
            return FallbackDecision {
                selection: switching::offer(
                    &shared,
                    first,
                    active.from_pool,
                    Some(active.to_model),
                    active.to_pool,
                    true,
                    false,
                    list,
                ),
                mark_returned: false,
                why: None,
            };
        }
        if shared.conversation_model != active.from_model
            && shared
                .conversation_model
                .is_some_and(|last| shared.ours.iter().any(|m| m == last))
        {
            return defer(false, Some(StandAside::OtherOwner), None);
        }
        mark_returned = true;
    }
    if facts.category != Category::Server5xx || facts.at_capacity == Some(false) {
        return defer(mark_returned, None, None);
    }
    if facts.at_capacity.is_none() || facts.continuations.is_none() {
        return defer(mark_returned, Some(StandAside::Unknown), None);
    }
    if facts
        .continuations
        .is_some_and(|n| n < attempts(facts.attempts))
    {
        return defer(mark_returned, None, None);
    }
    let Some(picked) = facts.picks.for_pool(facts.conversation_pool) else {
        return defer(mark_returned, None, Some(Why::NoModelPicked));
    };
    if shared.conversation_model == Some(picked) {
        return defer(mark_returned, Some(StandAside::OnPicked), None);
    }
    FallbackDecision {
        selection: switching::offer(
            &shared,
            picked,
            facts.conversation_pool,
            shared.conversation_model,
            facts.conversation_pool,
            false,
            false,
            list,
        ),
        mark_returned,
        why: None,
    }
}

/// Same-pool launch recheck. A chosen model must still be the person's pick or the recorded first model.
pub fn recheck(facts: &RecheckFacts<'_>, picks: Picks<'_>) -> bool {
    if facts.from_pool != facts.target_pool || !switching::recheck_model(facts) {
        return false;
    }
    if facts.returning {
        facts.active.is_some_and(|a| {
            a.from_pool == facts.target_pool
                && a.to_pool == facts.target_pool
                && a.from_model == Some(facts.model)
        })
    } else {
        picks.for_pool(facts.from_pool) == Some(facts.model)
    }
}

/// Same verification and tripwire, with no separate success notice for a fallback.
pub fn verify(row: &Row<'_>, model: Option<&str>) -> Verdict {
    match switching::verify(row, model) {
        Verdict::Verified {
            answer_model,
            mark_returned,
            count,
            ..
        } => Verdict::Verified {
            answer_model,
            mark_returned,
            count,
            notice: None,
        },
        verdict => verdict,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Capacity,
    PoolSwitch,
}

pub fn owner(from: Pool, to: Pool) -> Option<Owner> {
    if from == Pool::Unknown || to == Pool::Unknown {
        None
    } else if from == to {
        Some(Owner::Capacity)
    } else {
        Some(Owner::PoolSwitch)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SwitchRecord<'a> {
    pub models: ActiveSwitch<'a>,
    pub state: RowState,
    pub returning: bool,
    pub returned_at: Option<f64>,
    pub switched_at: f64,
}

fn active_row(row: &SwitchRecord<'_>) -> bool {
    !row.returning
        && row.returned_at.is_none()
        && matches!(row.state, RowState::Sent | RowState::Verified)
        && row.switched_at.is_finite()
}

/// Rows are already scoped to the exact conversation and home by the caller.
pub fn active<'a>(rows: &[SwitchRecord<'a>], who: Owner) -> Option<ActiveSwitch<'a>> {
    rows.iter()
        .filter(|row| {
            active_row(row) && owner(row.models.from_pool, row.models.to_pool) == Some(who)
        })
        .max_by(|a, b| a.switched_at.total_cmp(&b.switched_at))
        .map(|row| row.models)
}

pub fn ours<'a>(rows: &[SwitchRecord<'a>]) -> Vec<&'a str> {
    let mut models: Vec<_> = rows
        .iter()
        .filter(|row| active_row(row))
        .flat_map(|row| [row.models.from_model, Some(row.models.to_model)])
        .flatten()
        .collect();
    models.sort_unstable();
    models.dedup();
    models
}

pub fn first_model<'a>(rows: &[SwitchRecord<'a>], who: Owner, model: &'a str) -> &'a str {
    let other = match who {
        Owner::Capacity => Owner::PoolSwitch,
        Owner::PoolSwitch => Owner::Capacity,
    };
    active(rows, other)
        .filter(|row| row.to_model == model)
        .and_then(|row| row.from_model)
        .unwrap_or(model)
}

/// Pool-switch return settles both owners. Fallback return settles only its own rows.
pub fn settles(who: Owner, row: Owner) -> bool {
    who == Owner::PoolSwitch || who == row
}

pub fn recent_to(rows: &[SwitchRecord<'_>], pool: Pool, since: f64) -> Option<f64> {
    rows.iter()
        .filter(|row| {
            owner(row.models.from_pool, row.models.to_pool) == Some(Owner::PoolSwitch)
                && row.models.to_pool == pool
                && matches!(
                    row.state,
                    RowState::Submitting | RowState::Sent | RowState::Verified
                )
                && row.switched_at.is_finite()
                && row.switched_at > since
        })
        .map(|row| row.switched_at)
        .reduce(f64::max)
}
