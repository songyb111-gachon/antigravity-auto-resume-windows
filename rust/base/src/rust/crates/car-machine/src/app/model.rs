//! Optional change to a single recovery. This never creates another cause or reservation.
//! The ordinary consent, queue, identity and schedule checks still apply. Only a limit
//! can skip its own reset. The caller journals the choice with the existing claim.
use crate::app::error::{Answer, Coverage};
use crate::app::evidence::{Anchor, Conversation, PaidUse, Remaining, Reset, Usage};
use crate::app::ids::{AccountRef, PoolId, Time, WindowId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Return {
    Stay,
    /// Only on a later due recovery, while the verified replacement is still current.
    NextRecovery,
    /// Record the original settings before launch. Read them back after restoring.
    RestoreSettings,
}

/// No choice is represented by absence, and never by the default model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The application's own default, after its capacity rule and attempt threshold.
    Default,
    /// An exact listed id. The application verifies its pool and syntax.
    Named {
        id: String,
        pool: PoolId,
        minimum: u8,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    Capacity,
    Limit,
    DueReturn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub conversation: Conversation,
    pub stop: Anchor,
    pub account: AccountRef,
    pub original: String,
    pub from: PoolId,
    pub target: Target,
    pub after: Return,
    pub when: When,
}

/// Fresh facts supplied again under the launch lock. For a return, the user's
/// authorization includes a verified prior switch in this account and conversation.
pub struct Look<'a> {
    pub choice: &'a Choice,
    pub armed: Answer<bool>,
    pub matches_stop: Answer<bool>,
    pub current: Answer<&'a str>,
    pub supported: Answer<bool>,
    pub listed_at: Answer<Time>,
    pub usage: &'a Usage,
    pub windows: &'a [WindowId],
    pub stopped_at: Time,
    pub now: Time,
}

fn name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 128 && !text.chars().any(char::is_control)
}

impl Look<'_> {
    fn allows(&self) -> bool {
        let c = self.choice;
        let quota = &self.usage.quota;
        if !matches!(self.armed, Answer::Known(true))
            || !matches!(self.matches_stop, Answer::Known(true))
            || !matches!(self.supported, Answer::Known(true))
            || !matches!(self.current, Answer::Known(id) if id == c.original)
            || !name(&c.original)
            || c.account.product() != c.conversation.product()
            || c.stop.event.product() != c.conversation.product()
            || !quota.owner.as_ref().holds(|owner| *owner == &c.account)
            || !matches!(self.usage.paid, Answer::Known(PaidUse::Excluded))
            || self.usage.last_stop.coverage != Coverage::Whole
        {
            return false;
        }
        let Answer::Known(live) = &self.usage.live else {
            return false;
        };
        let age = |at: Time| self.now.seconds() - at.seconds();
        if !(0.0..=300.0).contains(&age(live.read_at))
            || live.read_at < self.stopped_at
            || self.stopped_at.seconds() == 0.0
            || !matches!(live.blocked, Answer::Known(None))
            || self.windows.is_empty()
            || self.windows.len() > 32
            || live.windows.len() != self.windows.len()
            || !live.complete(self.windows)
            || self
                .windows
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != self.windows.len()
        {
            return false;
        }
        match self.usage.last_stop.items.as_slice() {
            [] => (),
            [last]
                if matches!(last.stopped_at, Answer::Known(t) if t.seconds() > 0.0 && t <= live.read_at)
                    && matches!(last.reset, Answer::Known(Reset::At(t)) if t <= live.read_at) => {}
            _ => return false,
        }
        match &c.target {
            Target::Default => {
                c.when == When::Capacity
                    && c.after == Return::RestoreSettings
                    && quota.pool == c.from
                    && matches!(live.some_left(), Answer::Known(true))
            }
            Target::Named { id, pool, minimum } => {
                c.when != When::Capacity
                    && c.after != Return::RestoreSettings
                    && (c.when != When::DueReturn || c.after == Return::NextRecovery)
                    && name(id)
                    && *id != c.original
                    && *pool != c.from
                    && *pool == quota.pool
                    && matches!(self.listed_at, Answer::Known(t) if t.seconds() > 0.0 && (0.0..=600.0).contains(&age(t)))
                    && (1..=100).contains(minimum)
                    && live.windows.iter().all(|w| {
                        matches!(w.remaining,
                        Answer::Known(Remaining::Share(left))
                            if (f64::from(*minimum)/100.0..=1.0).contains(&left))
                    })
            }
        }
    }
}

/// Cannot be copied or used to authorize a second act.
pub struct Selected {
    choice: Choice,
    at: Time,
    stopped_at: Time,
    windows: Vec<WindowId>,
}
impl Selected {
    pub fn new(look: &Look<'_>) -> Option<Self> {
        look.allows().then(|| Self {
            choice: look.choice.clone(),
            at: look.now,
            stopped_at: look.stopped_at,
            windows: look.windows.to_vec(),
        })
    }
    pub fn choice(&self) -> &Choice {
        &self.choice
    }
    /// The adapter can reject a caller that supplied a subset of the binding windows.
    pub fn requires(&self, names: &[&str]) -> bool {
        names.len() == self.windows.len()
            && self
                .windows
                .iter()
                .all(|window| names.contains(&window.as_str()))
    }
    /// Call immediately before the act. A mismatch drops the preparation.
    pub fn recheck(self, last: &Look<'_>) -> bool {
        last.now >= self.at
            && last.stopped_at == self.stopped_at
            && last.windows == self.windows
            && *last.choice == self.choice
            && last.allows()
    }
}
