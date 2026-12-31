//! What an application part reports (`domain/errors.normalize`, and what the engines ask their sources and backends).
//! Every fact a part may be unable to give is an [`Answer`]; one that is not is one without which there is nothing to
//! report. Where the four apps differ, the doc says who can fill it.

use crate::app::error::{Answer, Found, ReadFault, Reason};
use crate::app::ids::{
    BuildId, CategoryId, ClientId, ConversationId, EventId, EvidenceId, HistoryId, KindId, Marker,
    NativeCode, PoolId, ProcessStamp, ProductId, ProjectKey, ReceiptId, RootId, SafeLabel,
    Sequence, SurfaceId, Time, TurnId, WindowId,
};
use std::time::Duration;

mod check;
mod usage;
pub use check::{Check, Later, Ownership, TaskFacts, View};
pub use usage::{LastStop, Live, PaidUse, QuotaKey, Remaining, Reset, Usage, Window};

/// Where conversations live: one surface of one installation's data. The account is not here: one conversation can change
/// hands, and an account that could not be read once must not make it another conversation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Scope {
    pub surface: SurfaceId,
    pub root: RootId,
}

impl Scope {
    pub fn product(&self) -> ProductId {
        self.root.product()
    }
}

/// One conversation, exactly. There is no "latest" or "open" one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Conversation {
    scope: Scope,
    id: ConversationId,
}

impl Conversation {
    /// Refused where the id is another product's.
    pub fn new(scope: Scope, id: ConversationId) -> Option<Self> {
        (scope.product() == id.product()).then_some(Self { scope, id })
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn id(&self) -> &ConversationId {
        &self.id
    }

    pub fn product(&self) -> ProductId {
        self.id.product()
    }
}

/// One installation of the app. `process` is `Known(None)` where it is certainly not running.
#[derive(Clone, Debug)]
pub struct Instance {
    pub scope: Scope,
    pub build: Answer<BuildId>,
    pub process: Answer<Option<ProcessStamp>>,
    /// The other process in a verified pair. Its presence alone says nothing about ownership.
    pub companion: Answer<Option<ProcessStamp>>,
}

/// A place in a conversation's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position {
    pub history: HistoryId,
    pub index: Sequence,
}

impl Position {
    /// Whether it comes after `other`: unknown where the two are of two histories (two CLI sessions of one Claude
    /// conversation).
    pub fn after(&self, other: &Self) -> Answer<bool> {
        if self.history == other.history {
            Answer::Known(self.index.get() > other.index.get())
        } else {
            Answer::Unknown(Reason::new("another_history"))
        }
    }
}

/// What a stored record names a stop by (`turn_id`, `ordinal`): enough to ask about it again after a restart, when nobody
/// remembers its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub event: EventId,
    pub index: Sequence,
}

/// One interruption. The event that failed and the turn the person began are two things, and so are the time that names it
/// and the time it stopped (Antigravity: `identity_at` is when the person's message was written and never changes).
#[derive(Clone, Debug)]
pub struct Occurrence {
    conversation: Conversation,
    failed: EventId,
    initiated_by: Answer<TurnId>,
    position: Position,
    identity_at: Time,
    stopped_at: Answer<Time>,
}

impl Occurrence {
    /// Refused where the names are of two products. A stop known to be earlier than what names it is an unknown stop time
    /// (`normalize`: `completed < started`), not a reason to lose the interruption.
    pub fn new(
        conversation: Conversation,
        failed: EventId,
        initiated_by: Answer<TurnId>,
        position: Position,
        identity_at: Time,
        stopped_at: Answer<Time>,
    ) -> Option<Self> {
        let product = conversation.product();
        let turn_is_ours = match &initiated_by {
            Answer::Known(turn) => turn.product() == product,
            Answer::Unknown(_) => true,
        };
        (failed.product() == product && position.history.product() == product && turn_is_ours).then(
            || Self {
                conversation,
                failed,
                initiated_by,
                position,
                identity_at,
                stopped_at: stopped_at.and_then(|stop| {
                    if stop < identity_at {
                        Answer::Unknown(Reason::new("stop_before_its_own_time"))
                    } else {
                        Answer::Known(stop)
                    }
                }),
            },
        )
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    pub fn failed(&self) -> &EventId {
        &self.failed
    }

    /// The turn whose message led to the failure (`user_turn_id`). A continuation of ours that stopped again is recognized
    /// by it, so unknown means that the chain cannot be counted.
    pub fn initiated_by(&self) -> &Answer<TurnId> {
        &self.initiated_by
    }

    pub fn position(&self) -> &Position {
        &self.position
    }

    pub fn identity_at(&self) -> Time {
        self.identity_at
    }

    pub fn stopped_at(&self) -> &Answer<Time> {
        &self.stopped_at
    }

    pub fn anchor(&self) -> Anchor {
        Anchor {
            event: self.failed.clone(),
            index: self.position.index,
        }
    }
}

/// A failed turn, classified by the part. What kind of failure the category is comes from the product's table
/// ([`crate::app::spec::Spec::kind`]) and not from here, so the two cannot disagree.
#[derive(Clone, Debug)]
pub struct Failure {
    pub occurrence: Occurrence,
    pub category: CategoryId,
    /// The app's own code, where the category does not say it all.
    pub code: Option<NativeCode>,
    /// The wait the app wrote (`retry_after`). It can only make the first wait longer.
    pub retry_after: Option<Duration>,
    pub reset: Answer<Reset>,
    pub window: Answer<WindowId>,
    pub blocked_pool: Answer<PoolId>,
    /// The pool the conversation spends from now, which can be another one than was used up.
    pub conversation_pool: Answer<PoolId>,
    /// Whether the failed turn had done anything (`turn_progress`).
    pub progress: Answer<bool>,
    /// The reset and the window are the likeliest of several (Codex's `uncertain`). It is told to a person and decides nothing.
    pub uncertain: bool,
    /// When the failed turn began. The chain of a capacity retry is timed from it (`capacity_open`).
    pub started_at: Answer<Time>,
    /// What the app wrote about its usage just before the failure. With it the shared policy can take an error nobody knows for
    /// a used-up limit (`failure_snapshot`, `snapshot_spent`).
    pub usage_then: Answer<Live>,
}

/// A stop that is not one to continue (`passed_over`).
#[derive(Clone, Debug)]
pub struct PassedOver {
    pub reason: Reason,
    pub event: Answer<EventId>,
    pub at: Answer<Time>,
    pub category: Answer<CategoryId>,
}

/// A turn that runs, for the notice about one that hangs (`stalled_turns`). How long is too long is the shared core's.
#[derive(Clone, Debug)]
pub struct Running {
    pub turn: TurnId,
    pub started_at: Answer<Time>,
    /// When it last recorded anything.
    pub moved_at: Answer<Time>,
}

/// What one conversation gave a scan. A conversation with nothing wrong gives nothing.
#[derive(Clone, Debug)]
pub enum Look {
    Failure(Box<Failure>),
    PassedOver(Box<PassedOver>),
    Running(Box<Running>),
    /// It could not be read. It is said here, by name, and never left out.
    Unread(ReadFault),
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub conversation: Conversation,
    /// Told for every kind. Whether this kind is watched is the shared core's to say ([`crate::app::spec::Spec::may_watch`] and what
    /// the person chose).
    pub kind: Answer<KindId>,
    pub look: Look,
}

/// One row of a list of conversations.
#[derive(Clone, Debug)]
pub struct Listing {
    pub conversation: Conversation,
    pub project: Option<ProjectKey>,
    pub label: Option<SafeLabel>,
    pub kind: Answer<KindId>,
    /// Whether it could be continued if its kind is watched: it is not archived, and its file is there.
    pub eligible: Answer<bool>,
}

/// What was measured about one installation, for the evidence each route needs.
#[derive(Clone, Debug)]
pub struct Probe {
    pub build: Answer<BuildId>,
    pub evidence: Vec<(EvidenceId, Answer<bool>)>,
    pub observed_at: Time,
}

impl Probe {
    /// Whether everything in `required` was seen to hold. Nothing required proves nothing, and what nobody looked at is
    /// unknown.
    pub fn proves(&self, required: &[EvidenceId]) -> Answer<bool> {
        Answer::every(required.iter().map(|wanted| {
            let mut told = self.evidence.iter().filter(|(id, _)| id == wanted);
            match told.next() {
                None => Answer::Unknown(Reason::NOT_LOOKED_AT),
                Some((_, first)) => told.fold(*first, |all, (_, next)| all.agree(*next)),
            }
        }))
    }
}

/// Who put a message there, as the app's own record says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// In the person's place. A continuation through Codex's queue or Antigravity's relay looks the same, and only its
    /// marker tells ([`crate::app::spec::RouteSpec::arrives_as`]).
    User,
    OwnRelay,
    OtherPlugin,
    Native,
    Assistant,
    Tool,
}

#[derive(Clone, Debug)]
pub struct Message {
    /// Unknown where the app's row has no id (Claude's `LaterRow.uuid`).
    pub turn: Answer<TurnId>,
    /// Unknown while the app has not given its turn a place yet (`marker_row`): the message is there all the same.
    pub position: Answer<Position>,
    pub origin: Answer<Origin>,
    /// Every marker of ours in it, copies too: two copies are not one delivery.
    pub markers: Vec<Marker>,
    pub client_id: Option<ClientId>,
    /// Whether it began a turn, or was put into one already going.
    pub starts_turn: Answer<bool>,
}

/// How a turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnOutcome {
    Running,
    Completed,
    /// Also a turn the service refused at once: its message is in the history all the same (Grok, at the limit).
    Failed,
    Interrupted,
    /// Taken back out of the history after it was sent (Grok's Agents Window, Codex's rollback).
    RolledBack,
}

/// Whether a person wrote into a turn of ours (`foreign_user_messages`, `progress_before_foreign`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joined {
    Nobody,
    /// Before the turn had done anything: it is the person's now.
    BeforeWork,
    /// After it had: the continuation worked.
    AfterWork,
}

/// The end of one turn, or how far it is (`turn_observation`). A turn that ended and did nothing is no recovery, and only
/// `progress` tells the two apart.
#[derive(Clone, Debug)]
pub struct TurnEnd {
    pub outcome: TurnOutcome,
    /// Where the turn stands. Unknown while the app has not given it a place yet.
    pub position: Answer<Position>,
    /// Whether it did anything: an answer, a command, a changed file, a tool's call.
    pub progress: Answer<bool>,
    pub joined: Answer<Joined>,
    pub ended_at: Answer<Time>,
    /// It only made its context smaller, so a stop before it still stands (`compaction_only`).
    pub only_compacted: Answer<bool>,
}

impl TurnEnd {
    /// Whether this turn, which a receipt named ([`crate::app::traits::Receipt::Began`]), shows that a silent continuation of `stop`
    /// arrived. It has to come after the stop and not be the stop: a receipt can name the turn that failed, or an old one.
    /// What came after it does not matter, so it stays proof once a person went on. The core trusts the answer alone
    /// (`silent_proven`); here a turn without a place proves nothing yet. A no is never "it was not sent".
    pub fn proves(&self, named: &TurnId, stop: &Occurrence) -> Answer<bool> {
        let after = self.position.as_ref();
        Answer::every([
            Answer::Known(EventId::of(named) != *stop.failed()),
            after.and_then(|place| place.after(stop.position())),
        ])
    }
}

/// Who began a turn. A running turn may still be waiting for its first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstMessage {
    MatchesProof,
    Other,
    Absent,
}

/// A turn can exist even when no message was projected for it.
#[derive(Clone, Debug)]
pub struct LaterTurn {
    pub turn: Answer<TurnId>,
    pub position: Answer<Position>,
    pub outcome: Answer<TurnOutcome>,
    pub first: Answer<FirstMessage>,
}

/// Stop at a second verified copy. There is no unique delivery beyond that point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Copies {
    None,
    One,
    Multiple,
}

#[derive(Clone, Debug)]
pub struct ProofCounts {
    /// Rows containing the literal, including unrelated fields.
    pub raw_history: Answer<u64>,
    pub raw_pending: Answer<u64>,
    /// Verified copies across the whole history, including before the anchor.
    pub copies: Answer<Copies>,
    pub foreign_pending: Answer<u64>,
}

/// What came after an anchor, in order. The list is whole when nothing after the anchor is missing; what is older does not
/// count.
#[derive(Clone, Debug)]
pub struct History {
    pub conversation: Conversation,
    pub messages: Found<Message>,
    pub later: Answer<Found<LaterTurn>>,
    /// The turn that was asked about.
    pub outcome: Answer<TurnEnd>,
}

/// One message that waits in the app or its relay. An item with our id and no marker was edited, and is the person's now.
#[derive(Clone, Debug)]
pub struct PendingItem {
    pub conversation: Conversation,
    pub id: ReceiptId,
    /// A retained marker alone cannot rule out a change to the words.
    pub words_hash: Answer<crate::app::ids::WordsHash>,
    pub marker: Answer<Option<Marker>>,
    pub client_id: Option<ClientId>,
    /// Whether somebody has begun to act on it, so that it may already be sent.
    pub taken: Answer<bool>,
}

/// How much goes on in the app, for the power action. A partial count is not a small one.
#[derive(Clone, Copy, Debug)]
pub struct Activity {
    pub running: Answer<u32>,
    pub pending: Answer<u32>,
}
