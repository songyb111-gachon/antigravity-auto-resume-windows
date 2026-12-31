//! A Rescan's first look at one history, even when its list cannot be read.
use crate::clock::Clock;
use crate::data::{
    Home,
    picture::{HistoryPicture, Need, Picture},
    summaries::Summaries,
};
use crate::files::Fault;
use app_antigravity::{
    listing::projection_agrees,
    rescan::{StepsRead, TranscriptRead},
    steps::Step,
};
use app_contract::ids::ConversationId;

pub struct History(HistoryPicture<Vec<Step>>);

impl History {
    pub fn read(home: &Home, id: &ConversationId, clock: &dyn Clock) -> Self {
        Self(HistoryPicture::take(home, id, clock, |open| {
            open.step_summaries()?
                .into_iter()
                .map(|step| {
                    Some(Step {
                        index: u64::try_from(step.idx).ok()?,
                        step_type: u64::try_from(step.step_type).ok()?,
                    })
                })
                .collect::<Option<Vec<_>>>()
                .ok_or(Fault::Malformed)
        }))
    }

    pub fn steps(&self) -> StepsRead<'_> {
        match &self.0.steps {
            Ok(Some(steps)) => StepsRead::Read(steps),
            Ok(None) => StepsRead::Read(&[]),
            _ => StepsRead::Unreadable,
        }
    }

    pub fn transcript(&self) -> TranscriptRead<'_> {
        match &self.0.transcript {
            Ok(Some(text)) => TranscriptRead::Read(&text.parsed),
            Ok(None) => TranscriptRead::Missing,
            Err(Fault::TooLarge) => TranscriptRead::TooLarge,
            Err(_) => TranscriptRead::Unreadable,
        }
    }

    pub fn settled(&self) -> bool {
        self.0.settled()
    }
}

/// The list matters only when the judge has no later work to retire the record by.
pub fn projection_current(home: &Home, id: &ConversationId, clock: &dyn Clock) -> bool {
    let Ok(list) = Summaries::open(home) else {
        return false;
    };
    let picture = Picture::take(home, &list, id, Need::Everything, clock);
    let row = picture
        .summary
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .and_then(|summary| summary.row.as_deref())
        .filter(|row| !row.is_subagent());
    let text = picture.transcript.as_ref().ok().and_then(Option::as_ref);
    picture.settled && projection_agrees(row, text.map(|text| &text.parsed))
}
