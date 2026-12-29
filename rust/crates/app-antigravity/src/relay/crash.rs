//! What the files on disk mean when nobody is left who remembers the send.
//!
//! The reference has no such function: a watcher that starts again finds a row still claimed and treats it as a send
//! that may have happened. This says the same from the files, and names the two cases where they do prove an end.
use super::{Meaning, Outcome};

/// What is there of one request, each fact read after the watcher stopped waiting. `None` is a fact that could not
/// be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Traces {
    /// The request is in the drop.
    pub pending: Option<bool>,
    /// A taken file with this request's ID is in the claims folder.
    pub taken: Option<bool>,
    /// The marker of this request's ID is there: a relay's, or the watcher's own from a withdrawal it did not finish.
    pub marked: Option<bool>,
    /// The marker of its durable reservation is there.
    pub attempted: Option<bool>,
    /// The believable answer to exactly this request (`Request::read_answer`).
    pub answer: Option<Outcome>,
    /// Whether this is the only request ever dropped for its reservation. The core keeps it so; where it does not
    /// know, an attempt's marker may be another request's.
    pub only_request: bool,
}
/// What the traces prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aftermath {
    /// The relay said that its child ended well. The transcript's marker still has to prove delivery.
    Accepted,
    /// The relay said why it started no child.
    NotStarted(Outcome),
    /// No relay has taken it, and one still may, until it expires and even after. Removing the file settles it
    /// (`watcher::withdraw`); its being there does not.
    StillInDrop,
    /// A child may have run. Never sent again; only the transcript can settle it.
    Unclear,
}

/// Read the traces of one request. Files are kept for a limited time (`name::FileKind::kept_for`), so nothing being
/// there proves nothing.
pub fn aftermath(traces: &Traces) -> Aftermath {
    if let Some(answer) = traces.answer {
        return match answer.meaning() {
            Meaning::Accepted => Aftermath::Accepted,
            // A second request for one reservation can be refused after the first one was sent. That no attempt's
            // marker is there does not speak against it: it is removed after an hour.
            Meaning::NotStarted if traces.only_request => Aftermath::NotStarted(answer),
            Meaning::NotStarted | Meaning::Unclear => Aftermath::Unclear,
        };
    }
    if traces.pending == Some(true)
        && traces.taken == Some(false)
        && traces.marked == Some(false)
        && traces.attempted == Some(false)
    {
        Aftermath::StillInDrop
    } else {
        Aftermath::Unclear
    }
}
