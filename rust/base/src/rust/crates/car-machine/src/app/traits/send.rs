//! What a part is given to prepare a send with, what it gives back, and what the app's answer comes to.

use super::act::{self, Act, Claim, Piece, Start, Write};
use crate::app::error::Reason;
use crate::app::evidence::{Anchor, Check, Conversation, Occurrence, PendingItem};
use crate::app::ids::{ClientId, Marker, ReceiptId, RecordId, RootId, RouteId, Time, TurnId};
use crate::app::spec::{ActionKind, Lifetime, RouteSpec};
use std::time::Duration;

/// Why a message is sent. It is one or the other, never both; that a conversation has only one reservation of either kind at
/// a time is the store's to keep ([`super::Sender`]).
#[derive(Clone, Copy, Debug)]
pub enum Cause<'a> {
    /// A stop is continued.
    Stop(&'a Occurrence),
    /// A message of the advanced edition's own, which belongs to no stop. A relay's request carries this record, and its
    /// receiver looks it up (`record_claim`).
    Own(&'a RecordId),
}

/// What the shared core will look for to know that the message arrived (`proof`). It is chosen and saved before the claim, and
/// what is written has to carry it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// The marker after the words.
    Marker(Marker),
    /// The id on the message, whose words have no marker (`continuation_client_id`; the advanced edition's exception).
    Client(ClientId),
    /// The turn the receipt names ([`Receipt::Began`]), where it stands after the stop
    /// ([`crate::app::evidence::TurnEnd::proves`]). A turn begun with no words keeps nothing of ours in the history
    /// (`silent_proven`), so a receipt without a turn proves nothing.
    Turn,
}

/// What a part is given to prepare a send with. The words are not here.
#[derive(Clone, Copy, Debug)]
pub struct PrepareRequest<'a> {
    /// The last look at the conversation it goes to.
    pub check: &'a Check,
    pub cause: Cause<'a>,
    pub route: &'a RouteSpec,
    pub proof: &'a Proof,
    /// When the reservation was saved. It comes first, before consent, the request and the relay's own claim, so that a
    /// restart in between finds it.
    pub reserved_at: Time,
    /// Not to be acted on before this moment.
    pub not_before: Time,
    pub now: Time,
}

/// Why a [`Prepared`] or a [`Withdrawal`] was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepareFault {
    /// The look and the stop are of two conversations, or the request does not name the stopped one: an app that is asked for
    /// "the latest" chooses for itself. Only an answer to a hook goes back to where the question came from without a name.
    AnotherConversation,
    /// It is not the kind of act the route is for.
    AnotherAct,
    /// One of the route's times is needed and nobody has measured it ([`RouteSpec::unmeasured`]).
    NotMeasured,
    /// The places do not fit the proof: one for the words and one more for the marker at most; one for the words and one for
    /// the id; none where the route has no words, and then a stop to continue, since the proof is a turn after it.
    Places,
    /// A fixed piece holds the beginning of a marker or a character no text may have, or the whole is longer than any app
    /// reads.
    Fixed,
    /// A program, folder, file, address or variable that is none.
    Endpoint,
    /// The conversation is not in the program's default home and the act does not say in which, or says it twice.
    Home,
    Expired,
    /// The route's receiver refuses a request after a time, and this one does not say when, or says later.
    NoEnd,
    /// The reservation is from later than now.
    NotReserved,
}

/// The longest request any of the relays reads (`MAX_RECORD`, `read_json`).
pub const MAX_PREPARED: usize = 64 * 1024;

/// One act, ready but not done, with places left for the words. It names the stopped conversation, has one place for one
/// message and no marker of its own. The rest of its fixed pieces is the part's to answer for, in its own tests against the
/// app's format.
#[derive(Clone, Debug)]
pub struct Prepared {
    conversation: Conversation,
    stop: Anchor,
    route: RouteId,
    act: Act,
    request: Option<ReceiptId>,
    expires_at: Option<Time>,
    look_age: Duration,
    time_left: Duration,
}

/// What the times say under the store's lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    Act,
    /// The last look has grown old, was made later than now, or is one at another stop. What was prepared is still good.
    LookAgain,
    /// Too little is left before the receiver refuses it.
    PrepareAgain,
}

impl Prepared {
    /// `named` is the request's own name where this side makes it (both relays); Codex names its queue item in its receipt.
    pub fn new(
        request: &PrepareRequest<'_>,
        act: Act,
        named: Option<ReceiptId>,
        expires_at: Option<Time>,
    ) -> Result<Self, PrepareFault> {
        let conversation = &request.check.conversation;
        let product = conversation.product();
        let elsewhere =
            matches!(request.cause, Cause::Stop(stop) if stop.conversation() != conversation);
        let not_ours = match request.proof {
            Proof::Marker(marker) => marker.product() != product,
            Proof::Client(id) => id.product() != product,
            Proof::Turn => false,
        };
        let named_for_another = named.as_ref().is_some_and(|name| name.product() != product);
        if elsewhere || not_ours || named_for_another {
            return Err(PrepareFault::AnotherConversation);
        }
        if act.kind() != request.route.action {
            return Err(PrepareFault::AnotherAct);
        }
        // An end may stand in a request whose route needs none.
        let time_left = match (expires_at, request.route.time_left) {
            (_, Some(left)) => left,
            (None, None) => Duration::ZERO,
            (Some(_), None) => return Err(PrepareFault::NotMeasured),
        };
        let (Some(look_age), None) = (request.route.look_age, request.route.unmeasured()) else {
            return Err(PrepareFault::NotMeasured);
        };
        if !fits(&act, request) {
            return Err(PrepareFault::Places);
        }
        let texts: Vec<String> = act.texts().into_iter().map(act::fixed).collect();
        let length = texts
            .iter()
            .fold(0usize, |sum, text| sum.saturating_add(text.len()));
        let prefix = product.marker_prefix();
        let bad = |text: &String| text.contains(prefix) || text.contains('\0');
        if length > MAX_PREPARED || texts.iter().any(bad) {
            return Err(PrepareFault::Fixed);
        }
        if let (Act::Publish(publish), Some(id)) = (&act, &named)
            && !publish.claim.names(id.as_str())
        {
            return Err(PrepareFault::Endpoint);
        }
        if !act.places_are_sound() {
            return Err(PrepareFault::Endpoint);
        }
        let id = conversation.id().as_str();
        let in_file = matches!(&act, Act::Publish(publish) if publish.file.contains(id));
        let is_named = in_file || texts.iter().any(|text| text.contains(id));
        if !is_named && act.kind() != ActionKind::ReplyToHook {
            return Err(PrepareFault::AnotherConversation);
        }
        if let Act::Start(start) = &act
            && !says_its_home(start, &conversation.scope().root)
        {
            return Err(PrepareFault::Home);
        }
        if request.reserved_at > request.now {
            return Err(PrepareFault::NotReserved);
        }
        if expires_at.is_some_and(|end| end <= request.now || end <= request.not_before) {
            return Err(PrepareFault::Expired);
        }
        if let Lifetime::Expires(life) = request.route.lifetime {
            // Claude's relay counts from the moment it may act, Antigravity's from when the request was made.
            let from = request.now.seconds().max(request.not_before.seconds());
            let last = from + life.as_secs_f64();
            if expires_at.is_none_or(|end| end.seconds() > last) {
                return Err(PrepareFault::NoEnd);
            }
        }
        Ok(Self {
            conversation: conversation.clone(),
            stop: request.check.stop.clone(),
            route: request.route.id.clone(),
            act,
            request: named,
            expires_at,
            look_age,
            time_left,
        })
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    pub fn route(&self) -> &RouteId {
        &self.route
    }

    pub fn act(&self) -> &Act {
        &self.act
    }

    pub fn request(&self) -> Option<&ReceiptId> {
        self.request.as_ref()
    }

    /// The moment from which the receiver refuses it.
    pub fn expires_at(&self) -> Option<Time> {
        self.expires_at
    }

    /// Whether there is still time, asked under the store's lock: `last` is the look of step 3 at [`super::Sender`]. It says
    /// nothing of what was seen, of consent or of the reservation.
    pub fn timing(&self, last: &Check, now: Time) -> Timing {
        let now = now.seconds();
        let late = |end: Time| end.seconds() - now < self.time_left.as_secs_f64();
        if self.expires_at.is_some_and(late) {
            return Timing::PrepareAgain;
        }
        let same = last.conversation == self.conversation && last.stop == self.stop;
        let age = now - last.observed_at.seconds();
        if same && (0.0..=self.look_age.as_secs_f64()).contains(&age) {
            Timing::Act
        } else {
            Timing::LookAgain
        }
    }
}

fn count(act: &Act, wanted: &Piece) -> usize {
    let texts = act.texts().into_iter().flatten();
    texts.filter(|piece| *piece == wanted).count()
}

/// Whether the places are those the route and the proof need.
fn fits(act: &Act, request: &PrepareRequest<'_>) -> bool {
    let places = [Piece::Words, Piece::Marker, Piece::Client].map(|piece| count(act, &piece));
    match (request.proof, places) {
        (Proof::Marker(_), [1, 0 | 1, 0]) | (Proof::Client(_), [1, 0, 1]) => request.route.words,
        (Proof::Turn, [0, 0, 0]) => !request.route.words && matches!(request.cause, Cause::Stop(_)),
        _ => false,
    }
}

/// Whether the program will work on the conversation's own data: its home is named once, or it is the default one.
fn says_its_home(start: &Start, root: &RootId) -> bool {
    match &start.home {
        None => *root == RootId::standard(root.product()),
        // Windows knows a variable by its name in any case.
        Some(home) => {
            let mut others = start.environment.iter();
            !others.any(|other| other.name.eq_ignore_ascii_case(&home.name))
        }
    }
}

/// What came back: a process's output and exit code, a server's answer, or a file's bytes.
#[derive(Clone, Copy, Debug)]
pub struct WireReply<'a> {
    pub bytes: &'a [u8],
    pub exit: Option<i32>,
}

/// What a reply says of the request. Neither is proof of what happened to the message, and no reply that says neither can
/// be read as "not sent": that is the unknown answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receipt {
    /// It was taken. Codex names its queue item here.
    Accepted(Option<ReceiptId>),
    /// It began this turn (`turn/start`). A silent route's receipt has to be this one: nothing else could show what came of it.
    Began(TurnId),
    /// It was not taken and never will be. `lasting`: another one like it would be refused as well (`impossible.py`), so
    /// there is nothing to wait for.
    Refused { reason: Reason, lasting: bool },
}

/// How a waiting message is taken back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Undo {
    /// Ask the app (`thread/queue/delete`).
    Ask(Write),
    /// Acquire the claim first. Only remove the same request, by handle
    /// where another request can reuse its path. Removal proves nothing.
    Claim { claim: Claim, then_remove: String },
}

/// Taking one waiting message back. Whose it is and which it is stand in the fields, also where the undoing has no room for
/// both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Withdrawal {
    conversation: Conversation,
    item: ReceiptId,
    undo: Undo,
}

impl Withdrawal {
    /// A question to the app writes nothing of ours and names both the conversation and the item.
    pub fn new(item: &PendingItem, undo: Undo) -> Result<Self, PrepareFault> {
        match &undo {
            Undo::Claim { claim, then_remove } => {
                if !claim.sound(then_remove) || !claim.names(item.id.as_str()) {
                    return Err(PrepareFault::Endpoint);
                }
            }
            Undo::Ask(ask) => {
                let pieces = &ask.body.pieces;
                let text = act::fixed(pieces);
                if !Act::Write(ask.clone()).places_are_sound() {
                    return Err(PrepareFault::Endpoint);
                }
                if pieces.iter().any(|piece| !matches!(piece, Piece::Fixed(_))) {
                    return Err(PrepareFault::Places);
                }
                if text.len() > MAX_PREPARED || text.contains('\0') {
                    return Err(PrepareFault::Fixed);
                }
                if !text.contains(item.conversation.id().as_str())
                    || !text.contains(item.id.as_str())
                {
                    return Err(PrepareFault::AnotherConversation);
                }
            }
        }
        Ok(Self {
            conversation: item.conversation.clone(),
            item: item.id.clone(),
            undo,
        })
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    pub fn item(&self) -> &ReceiptId {
        &self.item
    }

    pub fn undo(&self) -> &Undo {
        &self.undo
    }
}
