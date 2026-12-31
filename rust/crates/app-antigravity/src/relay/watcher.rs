//! The watcher's end of one send (`relay.request_send`, `transport.AntigravityBackend.send`).
//!
//! The order the caller keeps: `Draft::new`, take the core's launch guard, `Draft::publish`, write the file by
//! temporary name and rename, let the guard go, look for the answer until `wait_seconds` have passed, then try to
//! make the marker of its ID, remove the request, and read `withdraw`. The guard is the core's write lock: held
//! through the wait, it would keep a person's Pause, Cancel or Postpone from being saved for that long.
use super::{
    MAX_REQUEST_AGE, NotStarted, Outcome, Refusal, SEND_TIMEOUT, SendAnswer,
    document::{Identity, RecordClaim, Request, payload_problem, valid_time},
    name,
    worker::Created,
};
use crate::{delivery::find_markers, digest::is_digest};

/// The digits of a short marker with its prefix and bracket. The relay route takes no other marker.
const SHORT_MARKER: usize = "[antigravity-auto-resume:]".len() + 16;

/// A request that has passed every check that needs no guard, and is not yet permitted.
#[derive(Debug, PartialEq)]
pub struct Draft {
    id: String,
    conversation: String,
    text: String,
    model: Option<String>,
    relay: Identity,
    home_key: String,
    record_claim: Option<RecordClaim>,
}
/// What a draft is made of.
#[derive(Debug, Clone)]
pub struct DraftFacts<'a> {
    /// Fresh for every request: 32 lowercase hex digits.
    pub id: &'a str,
    pub conversation: &'a str,
    pub text: &'a str,
    /// The relay run the engine checked. `None` where none is known.
    pub relay: Option<Identity>,
    /// The key of the desktop folder the conversation was read from (`name::home_key`).
    pub home_key: Option<&'a str>,
    /// The reservation of a message of the edition's own.
    pub record_claim: Option<RecordClaim>,
}
impl Draft {
    /// Check a send before anything is written (`transport.send`, then the first lines of `relay.request_send`).
    pub fn new(facts: DraftFacts<'_>) -> Result<Self, SendAnswer> {
        let refused = |why| {
            Err(SendAnswer::NotStarted(NotStarted::Relay(Outcome::Refused(
                why,
            ))))
        };
        let one_short_marker = find_markers(facts.text)
            .is_some_and(|all| matches!(all.as_slice(), [one] if one.len() == SHORT_MARKER));
        if payload_problem(facts.conversation, facts.text) == Some(Refusal::ConversationId)
            || !one_short_marker
        {
            return Err(SendAnswer::NotStarted(NotStarted::Preflight));
        }
        let relay = facts
            .relay
            .filter(|run| run.pid > 0 && valid_time(run.started_at));
        let home = facts.home_key.filter(|key| is_digest(key));
        let (Some(relay), Some(home)) = (relay, home) else {
            return refused(Refusal::Unbound);
        };
        if let Some(why) = payload_problem(facts.conversation, facts.text) {
            return refused(why);
        }
        if !name::is_request_id(facts.id) {
            return refused(Refusal::RequestId);
        }
        Ok(Self {
            id: facts.id.to_owned(),
            conversation: facts.conversation.to_owned(),
            text: facts.text.to_owned(),
            model: None,
            relay,
            home_key: home.to_owned(),
            record_claim: facts.record_claim,
        })
    }

    /// Bind the choice only to the process that advertised it.
    pub fn with_model(
        mut self,
        id: &str,
        beat: &super::document::RelayStatus,
    ) -> Result<Self, Refusal> {
        if !beat.takes_model()
            || beat.identity() != Some(self.relay)
            || crate::models::prefix(id) == crate::errors::Pool::Unknown
            || self.record_claim.is_some()
            || self.model.is_some()
        {
            return Err(Refusal::Model);
        }
        self.model = Some(id.to_owned());
        Ok(self)
    }

    /// Under the core's launch guard: the request to write now (`relay.request_send`). `permitted` is the guard's
    /// word, and only a plain yes is one. `timeout` is how long the caller means to wait.
    pub fn publish(
        self,
        permitted: Option<bool>,
        now: f64,
        timeout: f64,
    ) -> Result<Request, Outcome> {
        let claim_ok = self.record_claim.as_ref().is_none_or(|claim| {
            is_digest(&claim.record_id) && valid_time(claim.claimed_at) && claim.claimed_at <= now
        });
        if permitted != Some(true) || !claim_ok || wait_seconds(timeout).is_none() {
            return Err(Outcome::Refused(Refusal::Consent));
        }
        if !valid_time(now) {
            return Err(Outcome::Refused(Refusal::Timestamp));
        }
        Ok(Request {
            model: self.model,
            id: self.id,
            conversation: self.conversation,
            text: self.text,
            relay: self.relay,
            home_key: self.home_key,
            created_at: now,
            expires_at: now + timeout.min(MAX_REQUEST_AGE),
            record_claim: self.record_claim,
        })
    }
}

/// How long the watcher looks for an answer (`relay.request_send`): the request's life and the child's, at most.
/// `None` for a time that is none.
pub fn wait_seconds(timeout: f64) -> Option<f64> {
    (timeout.is_finite() && timeout >= 0.0).then(|| timeout.min(MAX_REQUEST_AGE + SEND_TIMEOUT))
}

/// Writing the request, or letting the guard go, raised a fault. Once writing began the relay may already have the
/// file, so the end is unclear (`relay.request_send`).
pub fn publish_failed(writing_began: bool) -> Outcome {
    if writing_began {
        Outcome::Unanswered
    } else {
        Outcome::Refused(Refusal::Consent)
    }
}

/// The wait has ended without an answer (`relay.request_send`). The watcher first tried to make the marker of its ID in the claims folder, the same file the relay makes (`name::document_file`
/// without its ending).
///
/// `marker` is what making the marker came to, and it alone decides. Either version of the relay makes the same file
/// before it starts any child, and starts none where the file is there. So whoever makes it first ends the ID for
/// good, and `Made` proves both that no relay had come as far and that none will.
///
/// `_removed` is whether the removal succeeded. It decides nothing, and the caller tries it only so that no request
/// is left lying in the drop. The reference takes it for the proof, and it is none: Windows lets a rename and a
/// deletion of one file both succeed (34 of 600 measured races), and a second copy of a request already taken could
/// stand in the drop (a restored backup, a synchronised folder). Nor does a file that was gone prove a send: a relay
/// can end between its rename and its marker, and a virus scanner can take the file.
pub fn withdraw(_removed: bool, marker: Created, created_at: f64, marked_at: f64) -> Outcome {
    let elapsed = marked_at - created_at;
    if marker == Created::Made && elapsed.is_finite() && elapsed >= 0.0 {
        Outcome::Withdrawn
    } else {
        Outcome::Unanswered
    }
}

/// How long after the start of a wait a relay in Python is believed that it started nothing. It keeps the claim of a
/// request's ID for an hour, and while the claim is there a second copy of the request is not looked at.
pub const LEGACY_BELIEVED: f64 = 1800.0;

/// What an end proves. The legacy drop belongs to a relay in Python: it removes the claim of an ID after an hour, and
/// the watcher's own marker does not keep it from a request it has taken. So there "nothing was sent" holds only as the
/// relay's own answer, `soon` after the request was made, as the reference takes it. A withdrawal is never `soon`.
pub fn confirmed(end: Outcome, durable: bool, soon: bool) -> Outcome {
    if !durable && !soon && end.meaning() == super::Meaning::NotStarted {
        Outcome::Unanswered
    } else {
        end
    }
}
