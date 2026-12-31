//! A second look at one stop, and the two questions it answers.

use super::{Anchor, Conversation, Instance};
use crate::app::error::{Answer, Reason};
use crate::app::ids::{AccountRef, EventId, HistoryId, PoolId, TaskPrint, Time};

/// Who holds a conversation. None of these says that a stop is over but [`Self::Gone`]; which one a route needs is in its
/// table ([`crate::app::spec::RouteSpec::owner`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ownership {
    /// The one owner that was expected, reachable (`loaded`).
    Exact,
    /// Nobody (`notLoaded`; Claude's `open_the_session`). A person has to open it for a route through the app, and only then
    /// may a turn of its own on a server of ours run (`unheld`). A conversation that only a helper of ours holds is
    /// nobody's too, or the helper that [`crate::app::traits::Sender::prepare`] opened would shut out its own turn (`holder`'s
    /// "ours", `unheld_now`). Which it is only the part can tell, by the process it started itself (`own_holder`); where it
    /// cannot, the owner is unknown.
    Closed,
    /// Somebody else does (`elsewhere`, `another_account`).
    Elsewhere,
    /// The conversation was deleted or archived.
    Gone,
}

/// What came after a stop. A newer stop is not here: then it is `current` that is another event. `Other` is anything else
/// that is there, whether or not it can be named: a person, another plugin, later activity whose row was not found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Later {
    Nothing,
    /// The app went on by itself.
    Native,
    /// A continuation of ours is already there.
    Ours,
    Other,
}

#[derive(Clone, Debug)]
pub struct TaskFacts {
    pub print: Answer<TaskPrint>,
    pub context_tokens: Answer<u64>,
}

/// Whether a look saw the app's newest committed rows. A part has to say it, because an immutable read of a database looks
/// like any other and misses the turn that runs now (Antigravity, live check of 2026-12-18).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The write-ahead log too, or files that have none.
    Newest,
    /// Only what was already moved out of the log.
    Settled,
}

/// A second look at one stop. Each fact stands alone, because each app can give some and not others.
#[derive(Clone, Debug)]
pub struct Check {
    pub conversation: Conversation,
    /// The stop that was asked about: `later` is told from it, and one conversation can have two.
    pub stop: Anchor,
    pub instance: Answer<Instance>,
    pub history: Answer<HistoryId>,
    pub account: Answer<AccountRef>,
    /// The pool the conversation would spend from now; a person may have changed the model since the stop.
    pub pool: Answer<PoolId>,
    /// The newest event of the conversation, whatever it is.
    pub current: Answer<EventId>,
    pub owner: Answer<Ownership>,
    /// Whether a turn or a background task runs now.
    pub running: Answer<bool>,
    /// What came after `stop`.
    pub later: Answer<Later>,
    /// Whether the app may still continue this stop by itself (Claude's own auto-continue, which acts on a five-hour limit
    /// and not on a weekly one). How long it is given is the shared core's to decide.
    pub app_continues: Answer<bool>,
    pub task: TaskFacts,
    pub view: View,
    pub observed_at: Time,
}

impl Check {
    /// Whether the conversation still stands where it stopped. A known no means that the stop is over, and any one fact is
    /// enough for it: the conversation is gone, another event is the newest, something came after. A no from an old view is
    /// one too, since what was seen there does not go away; a yes is not. This is evidence and allows nothing.
    pub fn still_stopped(&self) -> Answer<bool> {
        Answer::every([
            self.owner.map(|owner| owner != Ownership::Gone),
            self.current.as_ref().map(|event| *event == self.stop.event),
            self.later.map(|later| later == Later::Nothing),
            self.newest(),
        ])
    }

    /// Whether a route that needs `owner` could act now: that owner is there and nothing runs. A known no is a reason to wait
    /// and never says that the stop is over: an app that is closed can be opened, a background task ends.
    pub fn open_to(&self, owner: Ownership) -> Answer<bool> {
        Answer::every([
            self.owner.map(|found| found == owner),
            self.running.map(|running| !running),
            self.newest(),
        ])
    }

    fn newest(&self) -> Answer<bool> {
        match self.view {
            View::Newest => Answer::Known(true),
            View::Settled => Answer::Unknown(Reason::SETTLED_ONLY),
        }
    }
}
