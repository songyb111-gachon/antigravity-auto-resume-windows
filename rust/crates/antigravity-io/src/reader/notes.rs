//! What the last check saw of the stop, for the questions a [`Check`] has no field for.
//!
//! A step's number names a place. After a person edits a message the app uses the same numbers again, so which attempt
//! stands there now is told by the time of the message it began with (`errors.identify`).
use super::words::event;
use app_antigravity::errors::Category;
use app_antigravity::passed::{Judged, Skip};
use app_contract::error::Answer;
use app_contract::evidence::Check;
use app_contract::ids::{ConversationId, EventId, Time};
use std::sync::{Mutex, PoisonError};

/// The newest error of one conversation, as one check saw it.
#[derive(Clone, Debug)]
pub struct Noted {
    pub conversation: ConversationId,
    pub stop: Option<Attempt>,
    observed_at: Time,
}

/// One attempt at a turn that failed.
#[derive(Clone, Debug)]
pub struct Attempt {
    /// Its error step.
    pub event: EventId,
    /// When the person's message was sent that began it.
    pub began: Time,
    /// When it failed, or `began` where its step gives no time that can be right.
    pub failed: Option<Time>,
    /// Whether a quota was used up.
    pub limit: bool,
}

impl Noted {
    pub(super) fn of(id: &ConversationId, newest: Option<&Judged>, observed_at: Time) -> Self {
        let stop = newest.and_then(|one| {
            // The files did not tell the same yet, so the message can still be the one before.
            let told = !matches!(&one.verdict, Err(why) if why.skip == Skip::ProjectionStale);
            Some(Attempt {
                event: event(id, one.step_index)?,
                began: one.identity_at.filter(|_| told).and_then(Time::new)?,
                failed: one.completed_at.and_then(Time::new),
                limit: one.category == Some(Category::UsageLimit),
            })
        });
        Self {
            conversation: id.clone(),
            stop,
            observed_at,
        }
    }
}

/// The note of the last check only: one check, then its questions.
#[derive(Debug, Default)]
pub struct Notes(Mutex<Option<Noted>>);

impl Notes {
    pub(super) fn keep(&self, noted: Noted) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(noted);
    }
    pub fn last(&self) -> Option<Noted> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    /// When the attempt began that `seen` found standing. Nothing where `seen` is not the last check.
    pub fn began(&self, seen: &Check) -> Answer<Time> {
        let last = self.last().filter(|note| {
            note.conversation == *seen.conversation.id() && note.observed_at == seen.observed_at
        });
        let stop = last.and_then(|note| note.stop);
        let same = stop.filter(|stop| seen.current.as_ref().holds(|now| **now == stop.event));
        Answer::of(same.map(|stop| stop.began), "attempt_not_seen")
    }
}
