//! Pure pool-switch decisions: offer, launch-guard recheck, lifecycle moves, and answer verification
//! (`advanced/.../engine/poolswitch.py`).
//!
//! No database, clock, process, or notice rendering lives here. The caller supplies facts and carries
//! out any listing call, ledger update, stand-aside count, or tray notice the returned decision names.
mod lifecycle;
pub use lifecycle::{
    Notice, OffReason, Row, RowState, SwitchRow, Verdict, is_verify_state, is_waiting_state, moved,
    verify,
};

use crate::errors::Pool;
use crate::models::{ReadingProblem, direction_for_pool, prefix, reading_problem, valid_id};
use crate::quota::Pools;
use crate::text;
use std::collections::BTreeMap;

/// Default minimum remaining percent in both windows of the target pool (`models.DEFAULT_MIN_PERCENT`).
pub const DEFAULT_MIN_PERCENT: u8 = 10;
/// Valid inclusive range for `pool_min_percent` (`models.MIN_PERCENT_RANGE`).
pub const MIN_PERCENT_LOW: u8 = 1;
pub const MIN_PERCENT_HIGH: u8 = 95;
/// Maximum age of a cached `agy models` listing (`models.CACHE_SECONDS`).
pub const LISTING_CACHE_SECONDS: f64 = 600.0;

/// Normalize a stored `pool_min_percent` option (`PoolSwitch._min_percent`).
pub fn clamp_min_percent(raw: Option<i64>) -> u8 {
    match raw.and_then(|v| u8::try_from(v).ok()) {
        Some(v) if (MIN_PERCENT_LOW..=MIN_PERCENT_HIGH).contains(&v) => v,
        _ => DEFAULT_MIN_PERCENT,
    }
}

/// Whether later continuations carry the conversation's original model back (`models.RETURN_CHOICES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnMode {
    Back,
    Stay,
}
impl ReturnMode {
    /// Decode stored option value (1 = Back, 2 = Stay; anything else defaults to Back).
    pub fn from_code(code: Option<i64>) -> Self {
        match code {
            Some(2) => Self::Stay,
            _ => Self::Back,
        }
    }
}

/// The person's configured replacement model id for each switch direction (`wordings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Picks<'a> {
    pub to_claude: Option<&'a str>,
    pub to_gemini: Option<&'a str>,
}
impl<'a> Picks<'a> {
    pub fn from_wordings(wordings: &'a BTreeMap<String, String>) -> Self {
        Self {
            to_claude: wordings.get("pool_switch_to_claude").map(String::as_str),
            to_gemini: wordings.get("pool_switch_to_gemini").map(String::as_str),
        }
    }

    /// Return `(picked_model, target_pool)` for a stop in `from_pool`, or `None` when `from_pool` is unknown.
    pub fn for_pool(self, from_pool: Pool) -> Option<(Option<&'a str>, Pool)> {
        let dir = direction_for_pool(from_pool)?;
        let raw = match dir.target {
            Pool::ClaudeGpt => self.to_claude,
            Pool::Gemini => self.to_gemini,
            Pool::Unknown => None,
        };
        let picked = raw.map(text::strip).filter(|s| !s.is_empty());
        Some((picked, dir.target))
    }
}

/// An active verified switch on this conversation and home (`pool_switches.active`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveSwitch<'a> {
    pub from_model: Option<&'a str>,
    pub from_pool: Pool,
    pub to_model: &'a str,
    pub to_pool: Pool,
}

/// Result of asking the model lister whether a candidate model is present.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listed {
    Present,
    Absent,
    Unavailable,
    Stale,
}

/// Closed reason why `decide` deferred without offering a model (`models.CODES` + `reading_problem` + credits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    NoModelPicked,
    WrongPoolPrefix,
    RelayUnsupported,
    Reading(ReadingProblem),
    ListingUnavailable,
    ListingStale,
    ModelNotListed,
    UserPickedOther,
    AiCreditsNotSafe,
}
impl Why {
    /// Exact reference word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoModelPicked => "no_model_picked",
            Self::WrongPoolPrefix => "wrong_pool_prefix",
            Self::RelayUnsupported => "relay_unsupported",
            Self::Reading(problem) => problem.as_str(),
            Self::ListingUnavailable => "listing_unavailable",
            Self::ListingStale => "listing_stale",
            Self::ModelNotListed => "model_not_listed",
            Self::UserPickedOther => "user_picked_other",
            Self::AiCreditsNotSafe => "ai_credits_not_safe",
        }
    }

    /// Whether `_stand_aside` counts this reason once per interruption (`models.CODES`).
    /// Pending live readings and uncertain credit safety defer without counting a stand-aside code.
    pub fn counts_stand_aside(self) -> bool {
        !matches!(
            self,
            Self::Reading(ReadingProblem::ReadingPending) | Self::AiCreditsNotSafe
        )
    }
}

/// Everything `Selected::new` and the switch ledger row need when a model is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub model: String,
    pub pool: Pool,
    pub from_model: Option<String>,
    pub from_pool: Pool,
    pub returning: bool,
    pub early: bool,
    pub minimum: u8,
}

/// Outcome of `decide`: either an offer or a deferral with optional reason and return-completion mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Offer(Offer),
    Defer {
        why: Option<Why>,
        mark_returned: bool,
    },
}

/// All pure facts needed by `decide` (`_decide_switch`, `_decide_return`, `_offer`).
#[derive(Clone, Copy)]
pub struct Facts<'a> {
    pub model_due: bool,
    pub blocked_pool: Pool,
    pub conversation_model: Option<&'a str>,
    /// The model the conversation was on before another capability of this edition put it on `conversation_model`
    /// (`pool_switches.first_model`). `None` where none did.
    pub model_before_ours: Option<&'a str>,
    /// Every model an unreturned switch of this conversation names, whichever capability made it
    /// (`pool_switches.ours`). A person did not pick these.
    pub ours: &'a [String],
    pub primary_home: bool,
    pub relay_takes_model: Option<bool>,
    /// Paid use must be certainly excluded (`Some(true)`) before any model switch is offered.
    pub credits_safe: Option<bool>,
    pub live_reading: Option<&'a Pools>,
    pub reading_at: Option<f64>,
    pub stop_at: Option<f64>,
    pub now: f64,
    pub min_percent: Option<i64>,
    pub return_mode: ReturnMode,
    pub picks: Picks<'a>,
    pub active: Option<ActiveSwitch<'a>>,
}

fn defer(why: Option<Why>, mark_returned: bool) -> Decision {
    Decision::Defer { why, mark_returned }
}

/// Decide whether to offer a switched or returning model (`PoolSwitch.model`).
///
/// The reading is checked before calling `list_model` because `agy models` takes seconds:
/// when an earlier check defers, `list_model` is never called.
pub fn decide<F>(facts: &Facts<'_>, list_model: F) -> Decision
where
    F: FnOnce(&str) -> Listed,
{
    if facts.model_due {
        decide_return(facts, list_model)
    } else {
        decide_switch(facts, list_model)
    }
}

fn decide_switch<F>(facts: &Facts<'_>, list_model: F) -> Decision
where
    F: FnOnce(&str) -> Listed,
{
    let Some((mut picked, target_pool)) = facts.picks.for_pool(facts.blocked_pool) else {
        return defer(None, false);
    };
    let last_model = facts.model_before_ours.or(facts.conversation_model);
    let mut returning = false;
    if let Some(active) = facts.active
        && active.from_pool == target_pool
        && facts.return_mode == ReturnMode::Back
        && let Some(first_model) = active.from_model.filter(|m| !m.is_empty())
        && last_model.is_none_or(|last| last == first_model || last == active.to_model)
    {
        picked = Some(first_model);
        returning = true;
    }
    let Some(model) = picked else {
        return defer(Some(Why::NoModelPicked), false);
    };
    offer(
        facts,
        model,
        target_pool,
        last_model,
        facts.blocked_pool,
        returning,
        true,
        list_model,
    )
}

fn decide_return<F>(facts: &Facts<'_>, list_model: F) -> Decision
where
    F: FnOnce(&str) -> Listed,
{
    let Some(active) = facts.active else {
        return defer(None, false);
    };
    if facts.return_mode != ReturnMode::Back {
        return defer(None, false);
    }
    let Some(first_model) = active.from_model.filter(|m| !m.is_empty()) else {
        return defer(None, false);
    };
    let target_pool = active.from_pool;
    if target_pool == Pool::Unknown {
        return defer(None, false);
    }
    if let Some(last) = facts.conversation_model {
        if last != first_model
            && last != active.to_model
            && !facts.ours.iter().any(|model| model == last)
        {
            return defer(Some(Why::UserPickedOther), true);
        }
        if last == first_model {
            return defer(None, true);
        }
    }
    offer(
        facts,
        first_model,
        target_pool,
        Some(active.to_model),
        active.to_pool,
        true,
        false,
        list_model,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn offer<F>(
    facts: &Facts<'_>,
    model: &str,
    pool: Pool,
    from_model: Option<&str>,
    from_pool: Pool,
    returning: bool,
    early: bool,
    list_model: F,
) -> Decision
where
    F: FnOnce(&str) -> Listed,
{
    if facts.credits_safe != Some(true) {
        return defer(Some(Why::AiCreditsNotSafe), false);
    }
    let minimum = clamp_min_percent(facts.min_percent);
    if prefix(model) != pool {
        return defer(Some(Why::WrongPoolPrefix), false);
    }
    if facts.primary_home && facts.relay_takes_model != Some(true) {
        return defer(Some(Why::RelayUnsupported), false);
    }
    if let Some(problem) = reading_problem(
        facts.live_reading,
        facts.reading_at,
        facts.stop_at,
        pool,
        minimum,
        facts.now,
    ) {
        return defer(Some(Why::Reading(problem)), false);
    }
    match list_model(model) {
        Listed::Present => {}
        Listed::Absent => return defer(Some(Why::ModelNotListed), false),
        Listed::Unavailable => return defer(Some(Why::ListingUnavailable), false),
        Listed::Stale => return defer(Some(Why::ListingStale), false),
    }
    let recorded_from = from_model
        .filter(|m| from_pool != Pool::Unknown && prefix(m) == from_pool)
        .map(str::to_owned);
    Decision::Offer(Offer {
        model: model.to_owned(),
        pool,
        from_model: recorded_from,
        from_pool,
        returning,
        early,
        minimum,
    })
}

/// Cached listing snapshot handed to `recheck` (never starts a subprocess).
#[derive(Clone, Copy, Debug)]
pub struct FreshListing<'a> {
    pub taken_at: f64,
    pub models: &'a BTreeMap<String, String>,
}

/// Facts re-verified under the launch guard right before sending (`PoolSwitch._recheck`).
pub struct RecheckFacts<'a> {
    pub armed: Option<bool>,
    pub credits_safe: Option<bool>,
    pub from_pool: Pool,
    pub target_pool: Pool,
    pub model: &'a str,
    pub returning: bool,
    pub return_mode: Option<ReturnMode>,
    pub active: Option<ActiveSwitch<'a>>,
    pub picks: Picks<'a>,
    pub fresh_listing: Option<FreshListing<'a>>,
    pub now: f64,
}

/// Re-check armed state, paid-use exclusion, pick or return path, pool prefix, and cached listing freshness.
/// Any doubt (`None`, non-finite time, stale listing) returns `false`.
pub fn recheck(facts: &RecheckFacts<'_>) -> bool {
    if !recheck_model(facts) {
        return false;
    }
    if facts.returning {
        if facts.return_mode != Some(ReturnMode::Back) {
            return false;
        }
        let Some(active) = facts.active else {
            return false;
        };
        active.from_model == Some(facts.model)
    } else {
        let Some((Some(picked), pool)) = facts.picks.for_pool(facts.from_pool) else {
            return false;
        };
        picked == facts.model && pool == facts.target_pool
    }
}

/// The launch guard shared by both model-changing capabilities.
pub(crate) fn recheck_model(facts: &RecheckFacts<'_>) -> bool {
    if facts.armed != Some(true) || facts.credits_safe != Some(true) {
        return false;
    }
    if facts.target_pool == Pool::Unknown
        || !valid_id(facts.model)
        || prefix(facts.model) != facts.target_pool
    {
        return false;
    }
    let Some(fresh) = facts.fresh_listing else {
        return false;
    };
    facts.now.is_finite()
        && fresh.taken_at.is_finite()
        && facts.now >= fresh.taken_at - 1.0
        && facts.now - fresh.taken_at <= LISTING_CACHE_SECONDS
        && fresh.models.contains_key(facts.model)
}
