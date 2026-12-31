//! What is left of a quota, and what the last stop said about it. Nothing here says "available": the live reading and the
//! last stop are two observations, and the rule that joins them is shared and named by the product
//! ([`crate::app::spec::PaidRule`]).

use crate::app::error::{Answer, Found, Reason};
use crate::app::ids::{AccountRef, PoolId, Time, WindowId};

/// When usage comes back, as exactly as the app says it and no more.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reset {
    /// The moment the app wrote.
    At(Time),
    /// Not before this moment. The newest stops name different resets, and this is the latest of them (Antigravity's
    /// `ResetEvidence::Conflicting`); what holds after it is the product's rule to say.
    NotBefore(Time),
    /// Whole days, counted from an unknown hour (Grok). No moment can be made of it.
    InDays(u32),
}

/// Whose usage and which. The owner can be unknown, and then this quota is not known to be the same as any other.
#[derive(Clone, Debug)]
pub struct QuotaKey {
    pub owner: Answer<AccountRef>,
    pub pool: PoolId,
}

impl QuotaKey {
    pub fn same(&self, other: &Self) -> Answer<bool> {
        self.owner
            .as_ref()
            .zip(other.owner.as_ref())
            .map(|(one, two)| one == two && self.pool == other.pool)
    }
}

/// What is left in one window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Remaining {
    /// A share of the whole, 0 to 1.
    Share(f64),
    /// A number of something whose whole is not known (Antigravity's `remaining_amount`).
    Amount(f64),
}

impl Remaining {
    /// Refused outside 0 to 1: a share of 2 is a misread number and not plenty.
    pub fn share(value: f64) -> Option<Self> {
        (0.0..=1.0).contains(&value).then_some(Self::Share(value))
    }

    pub fn amount(value: f64) -> Option<Self> {
        (value.is_finite() && value >= 0.0).then_some(Self::Amount(value))
    }

    /// Whether there is any. A value made without the checks above counts as none.
    pub fn some(self) -> bool {
        match self {
            Self::Share(value) => value > 0.0 && value <= 1.0,
            Self::Amount(value) => value > 0.0 && value.is_finite(),
        }
    }
}

/// One window that binds. One the app switched off is not reported.
#[derive(Clone, Debug)]
pub struct Window {
    /// Unknown where the app sends a window this product has no word for; it binds all the same.
    pub id: Answer<WindowId>,
    pub remaining: Answer<Remaining>,
    /// The reported figure, even above 100. A remaining share loses that information.
    pub used_percent: Answer<f64>,
    pub length: Answer<std::time::Duration>,
    pub reset: Answer<Reset>,
}

/// One reading of the app's own usage.
#[derive(Clone, Debug)]
pub struct Live {
    pub windows: Vec<Window>,
    /// The app's own word that usage is refused, whatever the windows show: a spending limit, a limit of the workspace, one no
    /// window has (Codex's `spendControlReached`, `rateLimitReachedType`). `Known(None)` where the reading says nothing of the
    /// kind, also where the app has no such word.
    pub blocked: Answer<Option<Reason>>,
    /// When it was taken; of windows read at different times, the oldest (Claude's samples do not all name both).
    pub read_at: Time,
}

impl Live {
    /// Whether the app refuses nothing and every window has something left. One window that is used up settles it, also beside
    /// one that was not read. No window at all is no answer.
    pub fn some_left(&self) -> Answer<bool> {
        let windows = self.windows.iter();
        let left = Answer::every(windows.map(|window| window.remaining.map(Remaining::some)));
        Answer::every([self.blocked.map(|why| why.is_none()), left])
    }

    /// Whether it was taken after a stop: a temporary error waits for a reading from after it, since usage may have run out in
    /// between. Unknown where the stop's own time is.
    pub fn taken_after(&self, stopped_at: Answer<Time>) -> Answer<bool> {
        stopped_at.map(|stop| self.read_at > stop)
    }

    /// Whether every one of `wanted` is in this reading (`pools.complete_pool`): the windows the product knows for the pool,
    /// and the one that was used up, which can be another (Claude's weekly limit of one model family is in no reading). A
    /// window that is missing is not one with plenty left.
    pub fn complete<'a>(&self, wanted: impl IntoIterator<Item = &'a WindowId>) -> bool {
        wanted.into_iter().all(|wanted| {
            let mut windows = self.windows.iter();
            windows.any(|window| window.id.as_ref().holds(|id| *id == wanted))
        })
    }
}

/// The newest stop of a quota in any conversation (`usage._newest_reset`; Claude's account-wide latest limit row).
#[derive(Clone, Debug)]
pub struct LastStop {
    pub stopped_at: Answer<Time>,
    pub reset: Answer<Reset>,
}

/// Whether going on could cost money beyond the plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidUse {
    /// The app says that paid usage is off for this account.
    Excluded,
    Possible,
}

/// Everything known about one quota.
#[derive(Clone, Debug)]
pub struct Usage {
    pub quota: QuotaKey,
    /// Unknown where nothing was read, or nothing in it binds. A reading that was there and makes no sense is a `Live` with an
    /// unknown window. It says no more than none does: where a product goes on by a written reset
    /// ([`crate::app::spec::PaidRule::WrittenReset`]), one that has passed goes on beside it too (`usage._combined`, the
    /// maintainer, 2026-12-13).
    pub live: Answer<Live>,
    /// The newest stop among the conversations that could be read, and none where they had none. Partial where one could not
    /// be read: a reset still ahead holds the quota all the same, but one that has passed opens nothing, because the unread
    /// conversation may hold a later stop (`probe_usage`, `unread`).
    pub last_stop: Found<LastStop>,
    pub paid: Answer<PaidUse>,
}
