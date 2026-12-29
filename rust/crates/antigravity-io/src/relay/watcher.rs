//! The watcher's end of one send, done with files (`relay.request_send`).
//!
//! The caller makes a `Draft`, takes the core's write lock, asks consent, calls [`Watcher::publish`], lets the lock go, and
//! only then calls [`Waiting::finish`], which can take 50 seconds. Where letting the lock go raised a fault it drops the
//! [`Waiting`] instead and takes `watcher::publish_failed(true)` for the end.
use super::{Folders, NOBODY, Step, Told};
use crate::clock::Clock;
use crate::files::{self, NotPublished, Sharing};
use app_antigravity::relay::{
    MAX_RECORD, Meaning, Outcome, PROOF_LASTS, Refusal,
    document::{RelayStatus, Request},
    name::document_file,
    watcher::{self, Draft},
};
use app_contract::traits::{Act, Claim, Piece, Prepared};
use std::fs;

/// Both the core's prepared act and the live watcher use this exact claim.
pub(crate) fn claim(id: &str) -> Claim {
    Claim {
        make: format!("claims\\{id}"),
        body: Vec::new(),
    }
}

use std::path::PathBuf;
use std::time::Duration;

/// How often the watcher looks for the answer (`relay.POLL_INTERVAL`).
const LOOK: Duration = Duration::from_millis(100);

pub struct Watcher<'a> {
    folders: &'a Folders,
    clock: &'a dyn Clock,
    told: Told<'a>,
}
impl<'a> Watcher<'a> {
    pub fn new(folders: &'a Folders, clock: &'a dyn Clock) -> Self {
        Self {
            folders,
            clock,
            told: NOBODY,
        }
    }
    pub fn telling(self, told: Told<'a>) -> Self {
        Self { told, ..self }
    }

    /// Under the core's lock: write the request, whole or not at all. `Err` is the end already, and then this side has nothing
    /// to wait for.
    pub fn publish(
        &self,
        draft: Draft,
        permitted: Option<bool>,
        timeout: f64,
    ) -> Result<Waiting<'a>, Outcome> {
        // Before the wall clock is read, so that what is counted is never less than what went by.
        let begun = self.clock.steady();
        let request = draft.publish(permitted, self.clock.wall(), timeout)?;
        self.drop_request(request, begun, timeout, None)
    }

    /// Transport for a filled Publish under the same consent lock. Keep the
    /// prepared identity and expiry. Drafting again here would lose both.
    pub fn publish_prepared(
        &self,
        prepared: &Prepared,
        bytes: &[u8],
        permitted: Option<bool>,
        timeout: f64,
    ) -> Result<Waiting<'a>, Outcome> {
        let begun = self.clock.steady();
        let bad = Outcome::Refused(Refusal::Format);
        if permitted != Some(true) {
            return Err(Outcome::Refused(Refusal::Consent));
        }
        let Act::Publish(act) = prepared.act() else {
            return Err(bad);
        };
        let id = prepared.request().ok_or(bad)?.as_str();
        let request = Request::read(Some(bytes), id, self.clock.wall())?;
        let [Piece::Fixed(head), Piece::Words, Piece::Fixed(tail)] = act.body.pieces.as_slice()
        else {
            return Err(bad);
        };
        let encoded = serde_json::to_string(request.text()).map_err(|_| bad)?;
        let inner = encoded
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or(bad)?;
        if format!("{head}{inner}{tail}").as_bytes() != bytes
            || prepared.conversation().id().as_str() != request.conversation()
            || prepared.expires_at().map(|t| t.seconds()) != Some(request.expires_at())
        {
            return Err(bad);
        }
        self.drop_request(request, begun, timeout, Some(act))
    }

    fn drop_request(
        &self,
        request: Request,
        begun: Duration,
        timeout: f64,
        prepared: Option<&app_contract::traits::Publish>,
    ) -> Result<Waiting<'a>, Outcome> {
        let wait = watcher::wait_seconds(timeout)
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            .ok_or(Outcome::Refused(Refusal::Consent))?;
        let name = document_file(request.id()).ok_or(Outcome::Refused(Refusal::RequestId))?;
        let RelayStatus::On(beat) = self.folders.status(|| self.clock.wall()) else {
            return Err(Outcome::Refused(Refusal::RelayChanged));
        };
        if beat.identity != request.relay() {
            return Err(Outcome::Refused(Refusal::RelayChanged));
        }
        let marker = claim(request.id());
        if let Some(plan) = prepared
            && (plan.claim != marker
                || plan.file != format!("{}\\{name}", beat.drop_folder)
                || plan.answer_at != format!("results\\{name}"))
        {
            return Err(Outcome::Refused(Refusal::Unbound));
        }
        let drop = self.folders.root.join(beat.drop_folder);
        let bytes = request.document().to_string().into_bytes();
        let waiting = Waiting {
            pending: drop.join(&name),
            answer: self.folders.results.join(&name),
            marker: self.folders.root.join(marker.make),
            clock: self.clock,
            told: self.told,
            request,
            begun,
            wait,
        };
        // A restarted caller may still hold a prepared act that was used.
        // Its claim or answer cannot be attributed to a new publication.
        if files::is_there(&waiting.marker) != Some(false)
            || files::is_there(&waiting.answer) != Some(false)
        {
            return Err(Outcome::Unanswered);
        }
        let made = files::write_whole(
            &drop,
            &name,
            &bytes,
            |time| self.clock.sleep(time),
            || (self.told)(Step::Written),
        );
        match made {
            Ok(()) => {
                (self.told)(Step::Published);
                Ok(waiting)
            }
            // No relay looks at a file without its name, so none can have begun.
            Err(NotPublished::Before(_)) => Err(Outcome::Refused(Refusal::DropFolder)),
            // The marker proves what the fault does not: whether anybody has begun, and that nobody will.
            Err(NotPublished::AtTheName(_)) => Err(waiting.withdraw()),
        }
    }
}

/// A request in the drop, and the wait for its answer.
#[must_use = "a request in the drop is sent whether or not anybody waits for its answer"]
pub struct Waiting<'a> {
    pending: PathBuf,
    answer: PathBuf,
    marker: PathBuf,
    clock: &'a dyn Clock,
    told: Told<'a>,
    request: Request,
    /// The steady clock just before the request was made.
    begun: Duration,
    wait: Duration,
}
impl Waiting<'_> {
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// Wait for the answer, and withdraw the request where none comes. The caller holds no lock.
    pub fn finish(self) -> Outcome {
        loop {
            // Asked before the look: an answer that came while the PC slept is still read.
            let gone = self.gone_by();
            if let Some(end) = self.answered() {
                return end;
            }
            if gone >= self.wait {
                return self.withdraw();
            }
            self.clock.sleep(LOOK.min(self.wait - gone));
        }
    }

    fn gone_by(&self) -> Duration {
        self.clock.steady().saturating_sub(self.begun)
    }

    /// The believable answer, if it is there now. A file that is missing, held or damaged is no answer, and the wait goes on.
    fn answered(&self) -> Option<Outcome> {
        // Shared with everybody: the relay may be writing it, and its clean-up removing it.
        let raw = files::read(&self.answer, MAX_RECORD, Sharing::Everyone).ok()?;
        let outcome = self.request.read_answer(&raw)?;
        // The relay's clean-up removes one that cannot be removed here.
        let _ = fs::remove_file(&self.answer);
        (self.told)(Step::AnswerRead);
        Some(self.still_provable(outcome))
    }

    /// Nobody answered in time: take the request back and end its ID for good (`watcher::withdraw`).
    fn withdraw(self) -> Outcome {
        let marker = files::make_marker(&self.marker);
        let marked_at = self.clock.wall();
        (self.told)(Step::Ended);
        // A crash during cleanup must leave proof. Never take a pending
        // request away on a failed or uncertain claim.
        let removed = marker == app_antigravity::relay::worker::Created::Made
            && fs::remove_file(&self.pending).is_ok();
        (self.told)(Step::TakenBack);
        let end = watcher::withdraw(removed, marker, self.request.created_at(), marked_at);
        match self.still_provable(end) {
            // The relay had begun. It may have answered between the last look and the marker.
            Outcome::Unanswered => self.answered().unwrap_or(Outcome::Unanswered),
            end => end,
        }
    }

    /// "Nothing was started" is proved by a relay's marker still being there, and markers go after an hour. The part counts that
    /// time from the wall clock's two readings, and a clock put back meanwhile makes it look short. This clock cannot be.
    fn still_provable(&self, end: Outcome) -> Outcome {
        if end.meaning() == Meaning::NotStarted && self.gone_by().as_secs_f64() > PROOF_LASTS {
            Outcome::Unanswered
        } else {
            end
        }
    }
}
