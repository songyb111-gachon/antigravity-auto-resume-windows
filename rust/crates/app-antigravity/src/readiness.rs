//! Whether a recovery may be offered a route now, and the published reason where it may not (`runtime/app.py`
//! `engine_state`, `transport.py`, `cli_backend.py`, `engine/dispatch.py` and `engine/livequota.py`).
//!
//! Three questions in the dispatcher's order: is the client on the other end one that may be sent to, does it have the
//! conversation, and is there quota. The maintainer decided on 2026-12-13 that a stop at a usage limit goes on after
//! the reset written in that stop, with no live reading needed; `Basis::AfterReset` says so. The setting for AI
//! credits cannot be read, and holds nothing back: safety is that nothing is sent before that reset.
pub mod compat;
pub mod plugin;
pub mod reported;

use crate::{
    cli::{Loaded, gate},
    errors::Pool,
    quota::{Pools, QuotaReason, complete_pool, pool_usage},
    relay::document::{Identity, RelayStatus},
};
use compat::Verdict;

/// How old a live reading may be (`pools.READING_SECONDS`).
pub const READING_SECONDS: f64 = gate::READING_SECONDS;

/// What an offer rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// The reset written in the pool's newest stop has passed, and nothing newer was read. Enough for a stop at a
    /// usage limit, never for a temporary error.
    AfterReset,
    /// A live reading says that the pool has quota.
    LiveReading,
}
/// Why no route may be offered now, in the dispatcher's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The compatibility data, or this PC, says that this version cannot be sent to.
    EngineIncompatible,
    /// The relay is off or silent, or the version of the client cannot be told.
    EngineUnknown,
    /// The app went away between two looks.
    NotLoaded,
    /// A person has the conversation open in another client.
    HeldByOtherSession,
    LoadedStateUnknown,
    UsageUnavailable,
    UsageUnknown,
}
impl Reason {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EngineIncompatible => "engine_incompatible",
            Self::EngineUnknown => "engine_unknown",
            Self::NotLoaded => "notLoaded",
            Self::HeldByOtherSession => "held_by_other_session",
            Self::LoadedStateUnknown => "loaded_state_unknown",
            Self::UsageUnavailable => "usage_unavailable",
            Self::UsageUnknown => "usage_unknown",
        }
    }
}

/// How AI credits are kept from being spent (`usage.ai_credits_spend_prevented`, `CliBackend.credits_safe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreditGuard {
    /// The desktop's setting cannot be read. Nothing goes before the stop's own reset, and that is the guard.
    AfterResetOnly,
    /// A run of `agy` gets a setting of its own. Whether that was seen to work (`gate::credits_safe`).
    RunSetting { works: bool },
}
impl CreditGuard {
    /// Whether spending is prevented. An unreadable desktop setting is no reason to hold a send.
    pub fn prevented(self) -> bool {
        match self {
            Self::AfterResetOnly => true,
            Self::RunSetting { works } => works,
        }
    }
    /// The word that goes with it in the published reading.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AfterResetOnly => "after_reset_only",
            Self::RunSetting { .. } => "run_setting",
        }
    }
}

/// What is known of the client at the other end.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Client<'a> {
    Desktop {
        /// Whether Antigravity's own folder was found.
        home_found: bool,
        relay: &'a RelayStatus,
        verdict: Verdict,
    },
    Cli(gate::EngineState),
}
/// The gate's word. Only a reachable desktop needs a version probe.
pub fn desktop_verdict(
    home_found: bool,
    relay: &RelayStatus,
    credits: CreditGuard,
    read: impl FnOnce() -> Verdict,
) -> Verdict {
    if home_found && matches!(relay, RelayStatus::On(_)) && credits.prevented() {
        read()
    } else {
        Verdict::Unknown
    }
}

/// Whether the client may be sent to at all (`App.engine_state` with the `engine_compatible` gate of `dispatch`).
pub fn client_ready(client: Client<'_>, credits: CreditGuard) -> Result<(), Reason> {
    let verdict = match client {
        Client::Desktop {
            home_found,
            relay,
            verdict,
        } => desktop_verdict(home_found, relay, credits, || verdict),
        Client::Cli(gate::EngineState::Checked) => Verdict::Checked,
        Client::Cli(gate::EngineState::Incompatible) => Verdict::Incompatible,
        Client::Cli(gate::EngineState::Unknown) => Verdict::Unknown,
    };
    match verdict {
        Verdict::Verified | Verdict::Checked | Verdict::Compatible => Ok(()),
        Verdict::Incompatible | Verdict::FailedHere => Err(Reason::EngineIncompatible),
        Verdict::Unknown => Err(Reason::EngineUnknown),
    }
}

/// Whether the desktop has the conversation (`AntigravityBackend.loaded`). `checked` is the relay run the engine
/// looked at before, `after` the one that beats after the conversation was read, and `answered_by_cli` whether
/// `cli::store::owner` gives the conversation to `agy`, `None` where that could not be told.
pub fn desktop_loaded(
    relay: &RelayStatus,
    checked: Option<Identity>,
    idle: Option<bool>,
    after: Option<Identity>,
    answered_by_cli: Option<bool>,
) -> Loaded {
    if answered_by_cli != Some(false) {
        return Loaded::Unknown;
    }
    match relay {
        RelayStatus::Off => Loaded::NotLoaded,
        RelayStatus::On(beat)
            if checked == Some(beat.identity)
                && idle == Some(true)
                && after == Some(beat.identity) =>
        {
            Loaded::Loaded
        }
        _ => Loaded::Unknown,
    }
}
fn conversation_ready(loaded: Loaded) -> Result<(), Reason> {
    match loaded {
        Loaded::Loaded => Ok(()),
        Loaded::NotLoaded => Err(Reason::NotLoaded),
        Loaded::Elsewhere => Err(Reason::HeldByOtherSession),
        Loaded::Unknown => Err(Reason::LoadedStateUnknown),
    }
}

/// What a stop is, for the question of quota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopKind {
    UsageLimit,
    /// Any other error that is recovered.
    Temporary,
}
/// The live reader's answer. `age` is `None` while the first reading is being taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Live<'a> {
    pub age: Option<f64>,
    pub pools: Option<&'a Pools>,
}
/// Everything the question of quota is answered from.
#[derive(Debug, Clone, Copy)]
pub struct Quota<'a> {
    pub stop: StopKind,
    /// The pool the stop named, and the pool of the conversation's model.
    pub blocked_pool: Pool,
    pub conversation_pool: Pool,
    /// Each pool from its newest stop and the live reading (`quota::combined`).
    pub pools: Option<&'a Pools>,
    pub credits: CreditGuard,
    /// `None` where there is no reader at all, or it answered nothing.
    pub live: Option<Live<'a>>,
    /// When the pool's newest stop was.
    pub newest_stop: Option<f64>,
    /// When this stop was found, and when its turn ended.
    pub detected_at: Option<f64>,
    pub failed_at: Option<f64>,
    pub now: f64,
    /// Whether this client is sent to on a live reading alone (`requires_live_quota`: `agy`).
    pub requires_live: bool,
}
/// Whether there is quota (`LiveQuotaMixin.usage_for`, with nothing that a person or the advanced edition brought
/// forward). The second value is the reading's own word for it.
pub fn quota_ready(facts: &Quota<'_>) -> (Result<Basis, Reason>, QuotaReason) {
    let live_only = facts.requires_live || facts.stop == StopKind::Temporary;
    let found = pool_usage(
        facts.pools,
        facts.blocked_pool,
        Some(facts.credits.prevented()),
        live_only,
    );
    let answer = |available: Option<bool>, reason| match available {
        Some(true) => (Ok(facts.basis()), reason),
        Some(false) => (Err(Reason::UsageUnavailable), reason),
        None => (Err(Reason::UsageUnknown), reason),
    };
    let same = answer(found.available, found.reason);
    if facts.live.is_none() && !facts.requires_live {
        // No reader, or none that answers now: what the stops say stands, except for a stop that waits on a reading.
        return if found.available == Some(false)
            && found.reason == QuotaReason::QuotaStopReset
            && facts.failed_since_stop()
        {
            (Err(Reason::UsageUnknown), QuotaReason::UnknownUsage)
        } else {
            same
        };
    }
    if found.available == Some(false)
        && found.reason == QuotaReason::QuotaStopReset
        && facts.failed_since_stop()
    {
        return facts.live_usage(false);
    }
    if found.available != Some(true) {
        same
    } else if facts.requires_live {
        facts.live_usage(true)
    } else {
        facts.read_since(same)
    }
}
impl Quota<'_> {
    fn basis(&self) -> Basis {
        let after_reset = self
            .pools
            .and_then(|all| all.get(self.blocked_pool))
            .is_some_and(|entry| entry.reason == QuotaReason::QuotaStopReset);
        if after_reset {
            Basis::AfterReset
        } else {
            Basis::LiveReading
        }
    }
    /// Whether this is no usage limit's, and its turn failed after the pool's newest stop (`_failed_since_stop`):
    /// work went on there, so the reset of that stop no longer says anything.
    fn failed_since_stop(&self) -> bool {
        self.stop == StopKind::Temporary
            && self
                .newest_stop
                .zip(self.failed_at)
                .is_some_and(|(stop, failed)| failed > stop)
    }
    /// The oldest reading that may open the pool for a temporary error: none from before it was found
    /// (`_oldest_reading`).
    fn oldest_reading(&self) -> Option<f64> {
        let since = self
            .detected_at
            .filter(|since| self.stop == StopKind::Temporary && self.now >= *since)?;
        Some(READING_SECONDS.min(self.now - since + 1.0))
    }
    fn fresh<'b>(live: Option<Live<'b>>, longest: f64) -> Option<(f64, Option<&'b Pools>)> {
        let live = live?;
        live.age
            .filter(|age| (0.0..=longest).contains(age))
            .map(|age| (age, live.pools))
    }
    /// What the live reading alone says (`_live_usage`). `binding_only` asks for one good window, not both.
    fn live_usage(&self, binding_only: bool) -> (Result<Basis, Reason>, QuotaReason) {
        let unknown = |why| (Err(Reason::UsageUnknown), why);
        if self.blocked_pool == Pool::Unknown || self.blocked_pool != self.conversation_pool {
            return unknown(QuotaReason::UnknownUsage);
        }
        if self.live.is_none() {
            return unknown(QuotaReason::UnknownUsage);
        }
        let longest = self.oldest_reading().unwrap_or(READING_SECONDS);
        let Some((age, pools)) = Self::fresh(self.live, longest) else {
            return unknown(QuotaReason::AgyReadingPending);
        };
        let before_stop = self
            .newest_stop
            .is_some_and(|stop| !self.now.is_finite() || self.now - age < stop);
        let Some((pools, entry)) = pools
            .filter(|_| !before_stop)
            .and_then(|all| Some((all, all.get(self.blocked_pool)?)))
        else {
            return unknown(QuotaReason::UnknownUsage);
        };
        match entry.available {
            Some(true) if binding_only || complete_pool(pools, self.blocked_pool) => {
                (Ok(Basis::LiveReading), QuotaReason::LiveReading)
            }
            Some(false) => (Err(Reason::UsageUnavailable), QuotaReason::LiveReading),
            _ => unknown(QuotaReason::UnknownUsage),
        }
    }
    /// An open pool, where a temporary error asks that the reading behind it be newer than the error (`_read_since`).
    fn read_since(
        &self,
        found: (Result<Basis, Reason>, QuotaReason),
    ) -> (Result<Basis, Reason>, QuotaReason) {
        if self.stop == StopKind::UsageLimit {
            return found;
        }
        let pending = (Err(Reason::UsageUnknown), QuotaReason::AgyReadingPending);
        // A time of finding that is missing or ahead of the clock cannot order the readings. The pool was read open all
        // the same, and holding back until a clock that was set back has caught up would strand the recovery.
        let Some(longest) = self.oldest_reading() else {
            return found;
        };
        let open = Self::fresh(self.live, longest)
            .and_then(|(_, pools)| pools?.get(self.blocked_pool))
            .is_some_and(|entry| entry.available == Some(true));
        if open { found } else { pending }
    }
}

/// The published answer for one recovery and one client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readiness {
    /// The route may be offered. The guards at the send itself still look again.
    Offered(Basis),
    Held(Reason),
}
/// Whether the route may be offered (`dispatch`, the gates `engine_compatible`, `thread_available` and `usage`). The
/// first that holds it back gives the reason.
pub fn readiness(client: Client<'_>, loaded: Loaded, quota: &Quota<'_>) -> Readiness {
    client_ready(client, quota.credits)
        .and_then(|()| conversation_ready(loaded))
        .and_then(|()| quota_ready(quota).0)
        .map_or_else(Readiness::Held, Readiness::Offered)
}
