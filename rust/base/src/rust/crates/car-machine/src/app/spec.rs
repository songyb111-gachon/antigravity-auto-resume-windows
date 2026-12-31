//! The eight tables a product is built with, and the check that they agree. A table says how the app's words are to be
//! understood and what more is needed; none can take a shared rule away.

use crate::app::error::{Answer, Reason};
use crate::app::evidence::{Origin, Ownership};
use crate::app::ids::{
    AccountRef, CategoryId, EvidenceId, FeatureId, Form, KindId, PoolId, ProductId, ReceiptId,
    RootId, RouteId, SurfaceId, WindowId,
};
use std::time::Duration;

mod check;
pub use check::{SpecError, SpecFault, Table, absent, validate};

/// The product's own identity. The installer's, the registry's and the release's names join it when the installer moves
/// (contract.md B3, B19); no application part reads them.
#[derive(Clone, Copy, Debug)]
pub struct ProductSpec {
    pub id: ProductId,
    /// "Antigravity Auto Resume".
    pub name: &'static str,
    /// The app it watches, as a person knows it.
    pub app: &'static str,
    pub repository: &'static str,
}

/// The forms of the names that differ between products. A conversation, a turn and an event are UUIDs in all four.
#[derive(Clone, Copy, Debug)]
pub struct IdentitySpec {
    pub product: ProductId,
    /// Every root but the default one. No two of the forms may accept one text.
    pub roots: &'static [Form],
    /// Each part of an account's name; `None` where the app's files do not name one.
    pub account: Option<Form>,
    /// The name of one request; `None` where the app gives and takes none.
    pub receipt: Option<Form>,
}

impl IdentitySpec {
    pub fn root(&self, text: &str) -> Option<RootId> {
        if text.is_empty() {
            return Some(RootId::standard(self.product));
        }
        self.roots
            .iter()
            .find_map(|form| RootId::checked(self.product, *form, text))
    }

    /// The account, and the organization in it that the usage belongs to where the app has one.
    pub fn account(&self, parts: &[&str]) -> Option<AccountRef> {
        AccountRef::checked(self.product, self.account?, parts)
    }

    pub fn receipt(&self, text: &str) -> Option<ReceiptId> {
        ReceiptId::checked(self.product, self.receipt?, text)
    }
}

/// What a category means to every product (`failures.TRANSIENT`, `TERMINAL`, the usage limit, `unknown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// Usage is used up; it comes back at a reset.
    Limit,
    /// It may pass by itself.
    Transient,
    /// A person has to decide something, and is told.
    NeedsPerson,
    /// Nothing helps, and nobody is asked.
    Terminal,
    /// Never continued.
    Unknown,
}

impl FailureKind {
    pub fn recoverable(self) -> bool {
        matches!(self, Self::Limit | Self::Transient)
    }
}

/// The word of the category nobody could place; every product has it.
pub const UNKNOWN_CATEGORY: CategoryId = CategoryId::lit("unknown");

/// One category. How the app's codes lead to it stays in the part's code: Antigravity weighs a code against a reason and
/// its metadata, and Claude four fields against a sentence, which no table of codes says.
#[derive(Clone, Debug)]
pub struct FailureRule {
    pub category: CategoryId,
    pub kind: FailureKind,
    /// The least the first wait may be, whatever a person set (a passing rate limit: a minute).
    pub minimum: Duration,
}

/// When this product takes usage to be there without causing paid use. Each product's own decided rule; the shared core
/// carries all three out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidRule {
    /// Only where the app says that paid use is off for the account (Claude; Grok, until it is measured).
    Excluded,
    /// A live reading with something left in every window (Codex).
    LiveReading,
    /// Never before the reset the newest stop wrote. After it, by a live reading or, for a limit and without one, by the
    /// reset having passed (Antigravity, the maintainer, 2026-12-13).
    WrittenReset,
}

#[derive(Clone, Debug)]
pub struct WindowSpec {
    pub id: WindowId,
    /// `None` where the app does not say how long it is. A reset is never worked out from it.
    pub span: Option<Duration>,
}

/// One pool. A window that is not listed is still read and still binds; it only has no name to show.
#[derive(Clone, Debug)]
pub struct QuotaSpec {
    pub pool: PoolId,
    pub windows: &'static [WindowSpec],
    pub paid: PaidRule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Standard,
    Advanced,
}

/// What the act of sending is; [`crate::app::traits::Act`] is the act itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    StartProcess,
    WriteRequest,
    PublishRelay,
    ReplyToHook,
}

/// How long a request can still take effect after it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifetime {
    /// Only while the app waits for the answer.
    AtTheStop,
    /// The receiver refuses it after this long.
    Expires(Duration),
    /// Until it is taken back.
    UntilWithdrawn,
}

#[derive(Clone, Debug)]
pub struct RouteSpec {
    pub id: RouteId,
    pub surface: SurfaceId,
    pub edition: Edition,
    pub action: ActionKind,
    pub lifetime: Lifetime,
    /// How the message looks in the history when it arrives. A marker under another origin proves nothing.
    pub arrives_as: Origin,
    /// Whose hands the conversation must be in: the app's, reachable (`Exact`), or nobody's (`Closed`: a turn of its own).
    pub owner: Ownership,
    /// Whether a message is written. A silent continuation begins a turn with no input (`silent_continuation`).
    pub words: bool,
    /// The longest text the receiver takes, in characters, marker and all.
    pub max_chars: u32,
    /// The receiver puts the text on a command line that has no end-of-options mark (`agentapi`): one that begins with a dash
    /// could be read as an option and is refused.
    pub as_argument: bool,
    /// How old the last look may be when the act is done ([`crate::app::traits::Prepared::timing`]). This and the next two are
    /// measured on the app or stand in the Codex core. One that is needed and is not set keeps the route shut
    /// ([`Self::unmeasured`]); a guess never stands here.
    pub look_age: Option<Duration>,
    /// How long the runner waits for the reply (`SEND_SECONDS`, `CALL_SECONDS`). After it, what came of the act is unclear. An
    /// answer to a hook has no reply.
    pub reply_wait: Option<Duration>,
    /// How much must be left before the end of a request that has one.
    pub time_left: Option<Duration>,
    /// What must be seen to hold; never empty.
    pub evidence: &'static [EvidenceId],
}

impl RouteSpec {
    /// The first number this route needs and nobody has measured. While there is one, nothing can be prepared on it.
    pub fn unmeasured(&self) -> Option<Reason> {
        let replies = self.action != ActionKind::ReplyToHook;
        let ends = matches!(self.lifetime, Lifetime::Expires(_));
        if self.look_age.is_none() {
            Some(Reason::new("look_age_not_measured"))
        } else if replies && self.reply_wait.is_none() {
            Some(Reason::new("reply_wait_not_measured"))
        } else if ends && self.time_left.is_none() {
            Some(Reason::new("time_left_not_measured"))
        } else {
            None
        }
    }
}

/// A trait a feature cannot do without.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ability {
    Read,
    Send,
    Meter,
    Pending,
    Activity,
}

#[derive(Clone, Debug)]
pub struct FeatureSpec {
    pub id: FeatureId,
    pub edition: Edition,
    pub needs: &'static [Ability],
    pub evidence: &'static [EvidenceId],
}

/// One kind of conversation the app has.
#[derive(Clone, Debug)]
pub struct KindSpec {
    pub id: KindId,
    /// The least edition that may watch it; `None` where none does. The advanced edition's are off until a person chooses them.
    pub watched: Option<Edition>,
}

/// Something this product puts into the app or beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integration {
    Plugin,
    Relay,
    Hook,
    Panel,
}

/// The eight tables, and the words of evidence the part's `probe` can answer for, so that a misspelled one is an error
/// and not a route that silently never opens.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub product: &'static ProductSpec,
    pub identities: &'static IdentitySpec,
    pub failures: &'static [FailureRule],
    pub quotas: &'static [QuotaSpec],
    pub kinds: &'static [KindSpec],
    pub routes: &'static [RouteSpec],
    pub features: &'static [FeatureSpec],
    pub integration: &'static [Integration],
    pub evidence: &'static [EvidenceId],
}

impl Spec {
    /// What `category` means. A word that is not in the table is unknown and never continued.
    pub fn kind(&self, category: &CategoryId) -> FailureKind {
        self.failures
            .iter()
            .find(|rule| rule.category == *category)
            .map_or(FailureKind::Unknown, |rule| rule.kind)
    }

    /// Whether `edition` may watch a conversation of this kind. One that is not in the table never is.
    pub fn may_watch(&self, kind: &Answer<KindId>, edition: Edition) -> Answer<bool> {
        kind.as_ref().map(|kind| {
            let mut kinds = self.kinds.iter();
            kinds.any(|known| {
                known.id == *kind
                    && (known.watched == Some(Edition::Standard)
                        || (known.watched.is_some() && edition == Edition::Advanced))
            })
        })
    }
}
