//! The five traits an application implements, and [`Application`]. No method sends, decides that
//! something may be sent, or records that it arrived; the shared core does each of these from the answers.

use crate::app::error::{Answer, FaultKind, Found, Read, ReadFault, Reason};
use crate::app::evidence::{
    Activity, Anchor, Check, Conversation, History, Instance, Listing, PendingItem, Probe,
    QuotaKey, Scope, Seen, Usage,
};
use crate::app::ids::{RouteId, Time, TurnId};

mod act;
mod send;
pub use act::{Act, Claim, Encoding, Piece, Place, Publish, Start, Text, Variable, Write};
pub use send::{
    Cause, MAX_PREPARED, PrepareFault, PrepareRequest, Prepared, Proof, Receipt, Timing, Undo,
    WireReply, Withdrawal,
};

/// A question about one stop. An answer from before `not_older_than` is no answer: whatever a part keeps between two
/// looks, it says when it looked.
#[derive(Clone, Debug)]
pub struct CheckRequest {
    pub conversation: Conversation,
    pub stop: Anchor,
    pub not_older_than: Time,
}

/// What came after `after`, and how the turn `outcome_of` ended.
/// An optional proof identifies our contribution. All markers are still reported.
#[derive(Clone, Debug)]
pub struct HistoryRequest {
    pub conversation: Conversation,
    pub after: Anchor,
    pub outcome_of: Option<TurnId>,
    pub proof: Option<Proof>,
}

/// Reading the app.
pub trait Reader {
    /// The installations that are there. A folder alone is not one that runs.
    fn discover(&self) -> Read<Found<Instance>>;
    /// What holds for one installation of the evidence `route` needs.
    fn probe(&self, instance: &Instance, route: &RouteId) -> Read<Probe>;
    /// The conversations, for the lists a person sees and to settle which root owns one.
    fn list(&self, scope: &Scope) -> Read<Found<Listing>>;
    /// Every conversation whose newest event is a failure from `since` or later, each one passed over, each one whose newest
    /// turn runs, and each one that could not be read. Every category and every kind of conversation is given; which of them matter
    /// is in the product's tables.
    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>>;
    /// One answer for each request, in their order. Ask through [`check`], which holds it to that.
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>>;
    /// What came after an anchor, and every marker of ours in it.
    fn history(&self, request: &HistoryRequest) -> Read<History>;
    /// Independent of a stop. A missing observation must never count as zero.
    fn proof_counts(
        &self,
        _conversation: &Conversation,
        _proof: &Proof,
    ) -> Read<crate::app::evidence::ProofCounts> {
        Err(ReadFault::new(
            FaultKind::Undetermined,
            "counts_unavailable",
        ))
    }
}

/// Ask `reader` and take only answers to what was asked: with the wrong number of them there is no telling which is
/// whose, so none is taken; one about another stop, from before the time that was asked for or from later than now is a
/// fault. `clock` gives the time, and is asked after the part has looked: a moment taken before it would be earlier than
/// every honest answer.
pub fn check(
    reader: &dyn Reader,
    requests: &[CheckRequest],
    clock: impl FnOnce() -> Time,
) -> Vec<Read<Check>> {
    let wrong = |kind, reason| Err(ReadFault { kind, reason });
    let answers = reader.check(requests);
    let now = clock();
    if answers.len() != requests.len() {
        return requests
            .iter()
            .map(|_| wrong(FaultKind::Malformed, Reason::NOT_THE_QUESTION))
            .collect();
    }
    requests
        .iter()
        .zip(answers)
        .map(|(request, answer)| match answer {
            Ok(check)
                if check.conversation != request.conversation || check.stop != request.stop =>
            {
                wrong(FaultKind::Malformed, Reason::NOT_THE_QUESTION)
            }
            Ok(check) if check.observed_at < request.not_older_than => {
                wrong(FaultKind::Changed, Reason::STALE)
            }
            Ok(check) if check.observed_at > now => wrong(FaultKind::Changed, Reason::FROM_LATER),
            other => other,
        })
        .collect()
}

/// Preparing a send and reading its receipt: two steps, with the act between them and in neither.
///
/// What the runner has to do, since no type here can. For one send, in this order:
///
/// 1. Save the reservation. `reserved_at` is that saved time, and the store alone makes it.
/// 2. Call [`Self::prepare`].
/// 3. Look at the app for the last time ([`check`]): the stop still stands, and the conversation is open to the route
///    ([`Check::open_to`]). Then ask for usage and what waits in the app: anything there, a person's message or one of ours,
///    is a reason to wait, and so is a list that is not whole ([`Application::nothing_waits`]; `foreign_queued` and
///    `marker_presence` in `presend_problem`). The check comes first, so that its time is the oldest of the three. All this
///    can take seconds, so no lock is held.
/// 4. Take the store's write lock. Under it compare only: consent, the reservation is still this one, and
///    [`Prepared::timing`]; then do the act once. The store may wait ten seconds for its lock. Where the look has grown old,
///    let go and go back to 3; where the request is nearly over, let go, drop it and go back to 2 under the same
///    reservation. Do either a few times at most.
/// 5. Let the lock go, and only then wait for the reply that [`Self::receipt`] reads, no longer than the route's `reply_wait`.
///    No method here is given the lock, so a Pause, a Cancel or a Postpone is saved meanwhile (`request_send`).
///
/// Every way out before the act calls [`Self::drop_prepared`]: a Pause, a stop that is over, no usage, a message that waits, an
/// old look too often. After the act nothing does, also where no reply came.
///
/// It quotes a command line itself. It refuses words longer than the route's `max_chars`, and words that begin with a dash
/// where the route says `as_argument` or an argument begins with [`Piece::Words`]. It writes at most once, and a write that
/// failed half-way is unclear, never unsent.
///
/// What the store has to keep: one open reservation in a conversation, whichever [`Cause`] it has. One table with a unique
/// index over the open rows, written in the transaction that reads consent. Its test: for each of the two causes reserve one
/// and then the other in one conversation, from two connections at once too; exactly one is saved, the second one can be
/// once the first is closed, and another conversation is never held up.
pub trait Sender {
    /// True only when delivery is conditional on this exact stop still standing.
    /// Either the receiver rejects a moved conversation, or the party performing
    /// the send checks again immediately before sending and withholds the message
    /// on movement or uncertainty. A relay must do that after handover. A check
    /// made only before handing off the request is insufficient.
    fn conditional(&self, _prepared: &Prepared) -> bool {
        false
    }

    /// Everything up to, and not, the act that could send. It may look and start what cannot send by itself. A helper it
    /// opened stays its own, and where it gives a fault it has closed it.
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared>;
    /// `prepared` will not be used: close what was opened for it, or the app finds the conversation held. A helper that was
    /// used stays open until its turn ends (`follower.start`), and the part closes it then. Whether this one closed is seen
    /// at the next look.
    fn drop_prepared(&self, prepared: Prepared);
    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt>;
}

/// Reading what is left.
pub trait Meter {
    /// True only for a scope which can spend exactly one account's quota and
    /// cannot switch accounts. Other scopes need a product rule explicitly
    /// permitting usage without either observation naming the account.
    fn single_account(&self, _scope: &Scope) -> bool {
        false
    }

    /// What is known of `quota` in `scope`. A reading that was kept says when it was taken.
    /// Report Unknown("refresh_pending") for the live reading only while a
    /// refresh is underway. A failed read keeps its own reason.
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage>;
}

/// Messages that wait in the app, for an app or relay that has a place where they wait.
pub trait Pending {
    /// Everybody's, a person's own too.
    fn pending(&self, conversation: &Conversation) -> Read<Found<PendingItem>>;
    /// How to take `item` back while nobody has begun on it. The shared core does it, and looks again to see whether it worked.
    fn withdraw(&self, item: &PendingItem) -> Read<Withdrawal>;
    /// Release the preparation after the attempt or when it is abandoned.
    fn drop_withdrawal(&self, withdrawal: Withdrawal);
}

/// What is asked about the app's rest.
#[derive(Clone, Debug)]
pub struct ActivityRequest {
    pub scope: Scope,
    /// What was begun before Windows started is over.
    pub since_boot: Time,
    /// The conversations the power action waits for: they are looked at however old they are, the others only where something
    /// was written lately.
    pub own: Vec<Conversation>,
}

/// Whether the app is at rest, for the power action.
pub trait ActivityReader {
    fn activity(&self, request: &ActivityRequest) -> Read<Activity>;
}

/// What one application can do. `None` is a declared absence: the product's tables may then offer nothing that needs it
/// ([`crate::app::spec::absent`]), and nothing asks.
#[derive(Clone, Copy, Default)]
pub struct Application<'a> {
    pub reader: Option<&'a dyn Reader>,
    pub sender: Option<&'a dyn Sender>,
    pub meter: Option<&'a dyn Meter>,
    pub pending: Option<&'a dyn Pending>,
    pub activity: Option<&'a dyn ActivityReader>,
}

impl Application<'_> {
    /// Whether no message waits in `conversation`, whoever wrote it. One settles it, and none does so only in a whole list. An
    /// application that declares no [`Pending`] has no place where one could wait.
    /// A join lending optional parts must verify that declaration against the
    /// product's rules before treating a missing reader as an empty queue.
    pub fn nothing_waits(&self, conversation: &Conversation) -> Answer<bool> {
        let Some(pending) = self.pending else {
            return Answer::Known(true);
        };
        let waiting = Answer::from(pending.pending(conversation));
        waiting
            .and_then(|found| found.any(|_| true))
            .map(|any| !any)
    }
}
