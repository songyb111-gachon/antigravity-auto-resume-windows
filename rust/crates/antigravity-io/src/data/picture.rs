//! One conversation from its three files, and whether they were read of one moment.
//!
//! Each file alone is one picture: a transaction for a database, a handle for the transcript. Nothing holds all three at
//! once, so after the last of them each is asked whether it is still the same. Where one is not, the look is made again, and
//! after the last try the answer says that the three do not belong together ([`Picture::settled`]).
use super::Home;
use super::steps::{Conversation, Steps};
use super::summaries::{Summaries, Summary};
use super::transcript::{self, Text};
use crate::clock::Clock;
use crate::files::Fault;
use app_antigravity::steps::LatestError;
use app_contract::ids::ConversationId;
use std::time::Duration;

const LOOKS: u32 = 3;
const PAUSE: Duration = Duration::from_millis(100);

/// How much of a conversation is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need<'a> {
    Proof(&'a str),
    Everything,
    /// The transcript only where the newest turn is an error: a scan has thousands of conversations that stand well.
    ForAStop,
}

#[derive(Debug)]
pub struct Picture {
    /// `None` where the list does not have it.
    pub summary: Result<Option<Summary>, Fault>,
    /// `None` where it has no database here: the app lists conversations of its other programs too.
    pub steps: Result<Option<Steps>, Fault>,
    /// `None` where it has none, or nobody needed it.
    pub transcript: Result<Option<Text>, Fault>,
    /// Whether nothing changed from the first read to the last. What was seen is true either way; what was not seen is only
    /// missing where this holds.
    pub settled: bool,
}
impl Picture {
    pub fn take(
        home: &Home,
        summaries: &Summaries,
        id: &ConversationId,
        need: Need<'_>,
        clock: &dyn Clock,
    ) -> Self {
        let mut looks = 1;
        loop {
            let one = Self::once(home, summaries, id, need);
            if one.settled || looks == LOOKS {
                return one;
            }
            looks += 1;
            clock.sleep(PAUSE);
        }
    }

    fn once(home: &Home, summaries: &Summaries, id: &ConversationId, need: Need<'_>) -> Self {
        let summary = summaries.one(id);
        let history =
            HistoryPicture::once(home, id, need, Conversation::steps, |steps| {
                match &steps.latest {
                    LatestError::Found(found) => found.latest_turn_index == Some(found.error_index),
                    LatestError::NoError | LatestError::Unknown => false,
                }
            });
        let same = match (&summary, summaries.one(id)) {
            (Ok(Some(before)), Ok(Some(now))) => before.same(&now),
            (Ok(None), Ok(None)) => true,
            _ => false,
        };
        Self {
            summary,
            steps: history.steps,
            transcript: history.transcript,
            settled: history.settled && same,
        }
    }
}

/// Rescan needs the step metadata and transcript together, without asking the list anything.
pub(crate) struct HistoryPicture<S> {
    pub steps: Result<Option<S>, Fault>,
    pub transcript: Result<Option<Text>, Fault>,
    settled: bool,
}

impl<S> HistoryPicture<S> {
    pub(crate) fn take(
        home: &Home,
        id: &ConversationId,
        clock: &dyn Clock,
        read: impl Fn(&Conversation) -> Result<S, Fault>,
    ) -> Self {
        let mut looks = 1;
        loop {
            let one = Self::once(home, id, Need::Everything, &read, |_| true);
            if one.settled() || looks == LOOKS {
                return one;
            }
            looks += 1;
            clock.sleep(PAUSE);
        }
    }

    pub(crate) fn settled(&self) -> bool {
        self.settled
            && self
                .transcript
                .as_ref()
                .is_ok_and(|text| text.as_ref().is_none_or(|text| text.stable))
    }

    fn once(
        home: &Home,
        id: &ConversationId,
        need: Need<'_>,
        read: impl Fn(&Conversation) -> Result<S, Fault>,
        stopped: impl Fn(&S) -> bool,
    ) -> Self {
        let opened = match Conversation::open(home, id) {
            // Only where the folder of all of them is there. Without it nothing can be said of any.
            Err(Fault::NotFound) if home.conversations().is_dir() => Ok(None),
            Err(fault) => Err(fault),
            // Asked before the first row is read, so that a write from then on shows.
            Ok(open) => open.version().map(|version| Some((open, version))),
        };
        let steps = match &opened {
            Ok(Some((open, _))) => read(open).map(Some),
            Ok(None) => Ok(None),
            Err(fault) => Err(*fault),
        };
        let wanted = need != Need::ForAStop
            || steps
                .as_ref()
                .is_ok_and(|steps| steps.as_ref().is_some_and(stopped));
        let transcript = if let Need::Proof(marker) = need {
            transcript::read_for(home, id, Some(marker))
        } else if wanted {
            transcript::read(home, id)
        } else {
            Ok(None)
        };
        let settled = {
            let transcript = !wanted
                || transcript
                    .as_ref()
                    .is_ok_and(|text| transcript::is_unchanged(home, id, text.as_ref()));
            let steps = match &opened {
                Ok(Some((open, version))) => open.version().is_ok_and(|now| now == *version),
                Ok(None) => matches!(Conversation::open(home, id), Err(Fault::NotFound)),
                Err(_) => false,
            };
            transcript && steps
        };
        Self {
            steps,
            transcript,
            settled,
        }
    }
}
