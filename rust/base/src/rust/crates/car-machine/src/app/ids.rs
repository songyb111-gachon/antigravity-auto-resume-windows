//! The validated names (`domain/ids.py`, one near-identical copy in each product). Each type says what it names, who makes
//! it, and refuses every other spelling. A conversation, a turn and a failed event are all UUIDs in all four products, so
//! the kind is the type; and one UUID may stand in two products, so each of these names also carries its [`ProductId`]:
//! the same text of two products is not equal, and [`crate::app::evidence`] puts no two products' names into one fact.
//!
//! ```compile_fail
//! use car_machine::app::ids::{EventId, ProductId, TurnId};
//! fn failed(_: &EventId) {}
//! failed(&TurnId::read(ProductId::Codex, "00000000-0000-4000-8000-000000000001").unwrap());
//! ```

use std::borrow::Cow;
use std::fmt;

/// The four products. One is chosen when a program is built; a second one is only ever seen by a test or an upgrade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProductId {
    Codex,
    Grok,
    Antigravity,
    Claude,
}

impl ProductId {
    pub const ALL: [Self; 4] = [Self::Codex, Self::Grok, Self::Antigravity, Self::Claude];

    /// The product this build is for. Its slug and marker are the ones of its table of names; [`super::this_product`]
    /// refuses to compile a table whose id and names are two different products'.
    pub const THIS: Self = super::this_product::THIS;

    /// The stable word in repositories, folders and markers.
    pub const fn slug(self) -> &'static str {
        if self as u8 == Self::THIS as u8 {
            return super::this_product::SLUG;
        }
        self.known_slug()
    }

    pub(super) const fn known_slug(self) -> &'static str {
        match self {
            Self::Codex => "codex-auto-resume",
            Self::Grok => "grok-auto-resume",
            Self::Antigravity => "antigravity-auto-resume",
            Self::Claude => "claude-auto-resume",
        }
    }

    /// `MARKER_PREFIX`: how this product's marker begins. No other product's begins the same way.
    pub const fn marker_prefix(self) -> &'static str {
        if self as u8 == Self::THIS as u8 {
            return super::this_product::MARKER;
        }
        match self {
            Self::Codex => "[codex-auto-resume:",
            Self::Grok => "[grok-auto-resume:",
            Self::Antigravity => "[antigravity-auto-resume:",
            Self::Claude => "[claude-auto-resume:",
        }
    }
}

/// How a name is spelled. Which form a product's root, account and receipt take is in its
/// [`crate::app::spec::IdentitySpec`]; the other names have one form in all four products.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A UUID's canonical text: lowercase hex, 8-4-4-4-12 (`is_uuid`).
    Uuid,
    /// Exactly this many lowercase hex digits (`is_digest` with 64, Antigravity's relay `REQUEST_ID` with 32).
    Hex(usize),
    /// Lowercase letters, digits and `-`, beginning with a letter or digit (Claude's relay claim id).
    Slug { min: usize, max: usize },
    /// ASCII letters, digits, `_`, `.` and `-`, beginning with a letter or digit (Claude's `safe_name`).
    Name { min: usize, max: usize },
}

fn lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
}

impl Form {
    /// Whether `text` is spelled this way, with nothing around it.
    pub fn accepts(self, text: &str) -> bool {
        let bytes = text.as_bytes();
        let sized = |min: usize, max: usize| (min.max(1)..=max).contains(&bytes.len());
        match self {
            Self::Uuid => {
                bytes.len() == 36
                    && bytes.iter().enumerate().all(|(at, byte)| {
                        if matches!(at, 8 | 13 | 18 | 23) {
                            *byte == b'-'
                        } else {
                            lower_hex(*byte)
                        }
                    })
            }
            Self::Hex(digits) => sized(digits, digits) && bytes.iter().all(|byte| lower_hex(*byte)),
            Self::Slug { min, max } => {
                let plain = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
                sized(min, max)
                    && bytes.first().is_some_and(plain)
                    && bytes.iter().all(|byte| plain(byte) || *byte == b'-')
            }
            Self::Name { min, max } => {
                sized(min, max)
                    && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
                    && bytes
                        .iter()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(byte))
            }
        }
    }

    /// Whether some text is spelled both ways, so that it could be read as either.
    pub fn overlaps(self, other: Self) -> bool {
        let size = |form: Self| match form {
            Self::Uuid => (36, 36),
            Self::Hex(digits) => (digits.max(1), digits),
            Self::Slug { min, max } | Self::Name { min, max } => (min.max(1), max),
        };
        if matches!(
            (self, other),
            (Self::Uuid, Self::Hex(_)) | (Self::Hex(_), Self::Uuid)
        ) {
            return false;
        }
        let ((low, high), (from, to)) = (size(self), size(other));
        low.max(from) <= high.min(to)
    }
}

/// The names that carry their product: private fields, read through a check and never changed after it.
macro_rules! product_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name {
            product: ProductId,
            text: String,
        }

        impl $name {
            pub fn product(&self) -> ProductId {
                self.product
            }

            /// The text it was read from and is stored as.
            pub fn as_str(&self) -> &str {
                &self.text
            }
        }
    };
}

/// A name shown as its own text; [`AccountRef`] is the one that is not.
macro_rules! shown {
    ($($name:ident)*) => {$(
        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "{}({})", stringify!($name), self.as_str())
            }
        }
    )*};
}

/// A name whose form is a UUID in all four products.
macro_rules! uuid_id {
    ($(#[$doc:meta])* $name:ident) => {
        product_id!($(#[$doc])* $name);

        impl $name {
            /// `is_uuid`: the canonical text only. A caller that holds another spelling (Claude's `local_<uuid>`, capitals)
            /// normalizes it first, where it knows what it reads.
            pub fn read(product: ProductId, text: &str) -> Option<Self> {
                Form::Uuid.accepts(text).then(|| Self {
                    product,
                    text: text.to_owned(),
                })
            }
        }
    };
}

uuid_id!(
    /// The conversation a person sees in the app (`ThreadId`); made by the app. Claude's is the desktop session's UUID, never
    /// the CLI session's, which changes while the conversation stays the same.
    ConversationId
);
uuid_id!(
    /// The stored history a position counts in; made by the app. Claude's is a CLI session, of which one conversation has
    /// several, one after another. Where the app has no such thing it is the conversation ([`HistoryId::of`]).
    HistoryId
);
uuid_id!(
    /// The event that failed; made by the app, or by the part from something that never changes (Antigravity's
    /// `step_turn_id`, Claude's `derived_turn`). An interruption's stored id is computed from it, so it must be the same at
    /// every look.
    EventId
);
uuid_id!(
    /// A turn that began with a message; made by the app or derived as an [`EventId`] is.
    TurnId
);

impl HistoryId {
    /// The history of an app that keeps one for each conversation (Codex, Antigravity, Grok).
    pub fn of(conversation: &ConversationId) -> Self {
        Self {
            product: conversation.product,
            text: conversation.text.clone(),
        }
    }
}

impl EventId {
    /// The failed event of an app where the turn itself is what failed (Codex).
    pub fn of(turn: &TurnId) -> Self {
        Self {
            product: turn.product,
            text: turn.text.clone(),
        }
    }
}

product_id!(
    /// Where the app keeps its data; found by the part. The default root's text is empty, as every stored record of it has
    /// (`home_key`, which is part of an interruption's id). Another root is named in the form of
    /// [`crate::app::spec::IdentitySpec::roots`].
    RootId
);
product_id!(
    /// Who the quota belongs to, as far as the app's own files say it; read by the part. Never shown or logged: `Debug`
    /// gives no text and there is no `Display`.
    AccountRef
);
product_id!(
    /// The name of one request to send: Codex's queue item, Antigravity's relay request, Claude's claim. The form is
    /// [`crate::app::spec::IdentitySpec::receipt`]. It names the request and proves nothing about it.
    ReceiptId
);
product_id!(
    /// The client id an app keeps on a message (`is_client_id`): what proves a continuation sent without a marker. Codex
    /// only, in the advanced edition.
    ClientId
);
product_id!(
    /// This product's marker in a message (`is_marker`), made by the shared core from an interruption's id: the first 16 of
    /// its 64 hex digits, or all of them in a record made before the short form.
    Marker
);
shown!(ConversationId HistoryId EventId TurnId RootId ReceiptId ClientId Marker);

impl fmt::Debug for AccountRef {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountRef(..)")
    }
}

impl RootId {
    /// The one root most installs have.
    pub fn standard(product: ProductId) -> Self {
        Self {
            product,
            text: String::new(),
        }
    }

    pub(crate) fn checked(product: ProductId, form: Form, text: &str) -> Option<Self> {
        form.accepts(text).then(|| Self {
            product,
            text: text.to_owned(),
        })
    }
}

impl AccountRef {
    pub(crate) fn checked(product: ProductId, form: Form, parts: &[&str]) -> Option<Self> {
        (!parts.is_empty() && parts.len() <= 2 && parts.iter().all(|part| form.accepts(part))).then(
            || Self {
                product,
                text: parts.join("/"),
            },
        )
    }
}

impl ReceiptId {
    pub(crate) fn checked(product: ProductId, form: Form, text: &str) -> Option<Self> {
        form.accepts(text).then(|| Self {
            product,
            text: text.to_owned(),
        })
    }
}

impl ClientId {
    /// 1 to 64 ASCII letters, digits and dashes, in any order.
    pub fn read(product: ProductId, text: &str) -> Option<Self> {
        ((1..=64).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'))
        .then(|| Self {
            product,
            text: text.to_owned(),
        })
    }
}

impl Marker {
    /// Exactly one marker of this product, with nothing around it.
    pub fn read(product: ProductId, text: &str) -> Option<Self> {
        let digits = text
            .strip_prefix(product.marker_prefix())?
            .strip_suffix(']')?;
        (Form::Hex(16).accepts(digits) || Form::Hex(64).accepts(digits)).then(|| Self {
            product,
            text: text.to_owned(),
        })
    }
}

/// The longest [`Word`](PoolId): Codex's longest usage reason has 68 characters.
pub const WORD_MAX: usize = 96;

/// The spelling of every word: ASCII letters, digits, `_`, `.`, `:` and `-`, beginning with a letter or digit. A sentence
/// has spaces, so no message text passes for one.
pub fn is_word(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() <= WORD_MAX
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(byte))
}

/// Words of the tables and of the app's own vocabulary.
macro_rules! word {
    ($($(#[$doc:meta])* $name:ident)*) => {$(
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(Cow<'static, str>);

        impl $name {
            /// A word the program itself spells, for a table. [`crate::app::spec::validate`] refuses a badly spelled one.
            pub const fn lit(text: &'static str) -> Self {
                Self(Cow::Borrowed(text))
            }

            /// A word read from the app; anything that is not a word ([`is_word`]) is refused.
            pub fn read(text: &str) -> Option<Self> {
                is_word(text).then(|| Self(Cow::Owned(text.to_owned())))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        shown!($name);
    )*};
}

word!(
    /// Which part of the app a conversation lives in, where one app has several that behave differently (Grok's editor and
    /// Agents Window, Antigravity's desktop app and CLI).
    SurfaceId
    /// Usage that is spent together (`blocked_pool`): Antigravity's `gemini` and `claude_gpt`.
    PoolId
    /// One window of a pool (`limit_type`): `5h`, `weekly`, Claude's `seven_day_opus`. Read as the app writes it, so a new
    /// one is kept and never mistaken for an old one.
    WindowId
    /// A failure category (`failures.CATEGORIES`): the word a record is stored under.
    CategoryId
    /// The app's own error code or name, for a failure nobody has classified yet (`unknown_code`, `error_shape`).
    NativeCode
    /// The app's or engine's version.
    BuildId
    /// What a conversation is to the app: a person's own, a subagent's, one of the command line (`skips.other_kind`).
    KindId
    /// One way to continue a conversation.
    RouteId
    /// One capability a person can see or switch.
    FeatureId
    /// One thing that was measured about the app and must hold where the program runs.
    EvidenceId
);

/// Digests: 64 lowercase hex digits (`is_digest`), so that what they were made of never leaves the part.
macro_rules! digest {
    ($($(#[$doc:meta])* $name:ident)*) => {$(
        $(#[$doc])*
        #[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            pub fn read(text: &str) -> Option<Self> {
                Form::Hex(64).accepts(text).then(|| Self(text.to_owned()))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        shown!($name);
    )*};
}

digest!(
    /// A conversation's folder, for a person's rules by project (`projects.key_for`).
    ProjectKey
    /// What a task looked like, to notice that it changed (`guards.py`).
    TaskPrint
    /// The words of an item waiting to be sent.
    WordsHash
    /// A message the advanced edition sends of its own, without an interruption (`record_id`).
    RecordId
);

/// A conversation's name as the app shows it: 1 to 256 characters with no control character. Claude's part never gives
/// one: its titles are conversation text.
#[derive(Clone, PartialEq, Eq)]
pub struct SafeLabel(String);

impl SafeLabel {
    pub fn read(text: &str) -> Option<Self> {
        (!text.trim().is_empty()
            && text.chars().take(257).count() <= 256
            && !text.chars().any(char::is_control))
        .then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
shown!(SafeLabel);

/// A place in one history (`ordinal`), never negative: Codex's composite ordinal, Antigravity's step index, Claude's row
/// time in whole milliseconds. Two of them compare only in one [`HistoryId`] ([`crate::app::evidence::Position::after`]), so
/// there is no order here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sequence(i64);

impl Sequence {
    pub fn new(value: i64) -> Option<Self> {
        (value >= 0).then_some(Self(value))
    }

    pub fn get(self) -> i64 {
        self.0
    }
}

/// Seconds since 1970, from 1970 to the end of 9999 (`EPOCH_STORE`, the widest any product stores). The number is kept bit
/// for bit: an interruption's id is made from it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Time(f64);

impl Time {
    pub fn new(seconds: f64) -> Option<Self> {
        (0.0..=253_402_300_799.0)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn seconds(self) -> f64 {
        self.0
    }
}

/// One running process and not a later one with the same number (Antigravity's relay `(pid, started)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessStamp {
    pid: u32,
    started_at: Time,
    ticks: Option<u64>,
}

impl ProcessStamp {
    pub fn new(pid: u32, started_at: Time) -> Option<Self> {
        (pid != 0).then_some(Self {
            pid,
            started_at,
            ticks: None,
        })
    }

    /// Keep native clock precision for equality even when two starts round to the same second.
    pub fn with_ticks(pid: u32, started_at: Time, ticks: u64) -> Option<Self> {
        let mut stamp = Self::new(pid, started_at)?;
        stamp.ticks = Some(ticks);
        Some(stamp)
    }

    pub fn ticks(self) -> Option<u64> {
        self.ticks
    }

    pub fn pid(self) -> u32 {
        self.pid
    }

    pub fn started_at(self) -> Time {
        self.started_at
    }
}
