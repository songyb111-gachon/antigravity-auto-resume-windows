//! The one act of a send, as data: one form for each [`ActionKind`], with places left for what the shared core puts in. A
//! part never quotes, joins or runs anything, and no live handle is in here.

use crate::app::spec::ActionKind;

/// One piece of a text that is written to the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Written as it is.
    Fixed(String),
    /// Here the shared core puts the approved words, with the marker after them where that is the proof.
    Words,
    /// Here it puts the marker alone, for a protocol that also wants it apart (Claude's go file).
    Marker,
    /// Here it puts the id the message is found by, where that is the proof (`clientUserMessageId`).
    Client,
}

/// How what is put in is spelled inside the fixed pieces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// As it is.
    Plain,
    /// As the inside of a JSON string.
    JsonString,
}

/// A whole document or message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub pieces: Vec<Piece>,
    pub encoding: Encoding,
}

/// One variable of a process's environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
}

/// Start a program without a window (`send_start`). Its output and its exit code are the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    pub program: String,
    /// Each argument apart. The runner quotes them for Windows and puts the words in as they are.
    pub arguments: Vec<Vec<Piece>>,
    /// Set in the program's environment, which is otherwise this program's own.
    pub environment: Vec<Variable>,
    /// The folder it starts in.
    pub folder: String,
    /// The variable that names the data folder the program works on (`CODEX_HOME`). `None` is the program's own default, and
    /// allowed only for a conversation of the default root: in another one it would not find it, or find another.
    pub home: Option<Variable>,
}

/// Where a request is written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A helper this part opened while it prepared, by the number the part gave it (`open_helper`). The part keeps it; the
    /// composition of the product lets the runner write to it once.
    Helper(u64),
    /// A named pipe or a local server's address.
    Pipe(String),
}

/// Write one request to a helper or a server that is there already. What it answers is the reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    pub to: Place,
    pub body: Text,
}

/// On cancellation or timeout, create this file whole and exclusively before
/// cleaning up the request. An occupied or uncertain claim requires a final
/// receipt check. Absence of a reply never proves cancellation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    pub make: String,
    /// Empty for a request ID, a fixed refusal document for an ack.
    pub body: Vec<u8>,
}

impl Claim {
    pub(super) fn sound(&self, request: &str) -> bool {
        is_place(request)
            && is_place(&self.make)
            && !self.make.eq_ignore_ascii_case(request)
            && self.body.len() <= super::MAX_PREPARED
    }

    pub(super) fn names(&self, id: &str) -> bool {
        self.make
            .rsplit(['/', '\\'])
            .next()
            .is_some_and(|name| name == id || name.strip_suffix(".json") == Some(id))
    }
}

/// Publish a file for a relay, whole or not at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publish {
    pub file: String,
    /// The file the relay answers in. It is read after the store's lock was let go, however long that takes.
    pub answer_at: String,
    /// The claim must be absent before publication. Create it only to cancel,
    /// using the adapter's clock checks and conditional file removal.
    pub claim: Claim,
    pub body: Text,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Start(Start),
    Write(Write),
    Publish(Publish),
    /// Answer the hook that asked. It goes back to where the question came from and has no other place.
    Reply(Text),
}

/// Whether it is a path or address: not empty, with nothing a line or a C string ends at.
pub(super) fn is_place(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 4096 && !text.chars().any(char::is_control)
}

impl Variable {
    fn sound(&self) -> bool {
        is_place(&self.name) && !self.name.contains('=') && !self.value.contains('\0')
    }
}

impl Act {
    pub fn kind(&self) -> ActionKind {
        match self {
            Self::Start(_) => ActionKind::StartProcess,
            Self::Write(_) => ActionKind::WriteRequest,
            Self::Publish(_) => ActionKind::PublishRelay,
            Self::Reply(_) => ActionKind::ReplyToHook,
        }
    }

    /// Every text the shared core puts something into: each argument alone, or the one body.
    pub fn texts(&self) -> Vec<&[Piece]> {
        match self {
            Self::Start(start) => start.arguments.iter().map(Vec::as_slice).collect(),
            Self::Write(Write { body, .. })
            | Self::Publish(Publish { body, .. })
            | Self::Reply(body) => {
                vec![body.pieces.as_slice()]
            }
        }
    }

    pub(super) fn places_are_sound(&self) -> bool {
        match self {
            Self::Start(start) => {
                let mut variables = start.environment.iter().chain(&start.home);
                is_place(&start.program)
                    && is_place(&start.folder)
                    && variables.all(Variable::sound)
            }
            Self::Write(Write { to, .. }) => match to {
                Place::Helper(_) => true,
                Place::Pipe(address) => is_place(address),
            },
            Self::Publish(publish) => {
                publish.claim.sound(&publish.file) && is_place(&publish.answer_at)
            }
            Self::Reply(_) => true,
        }
    }
}

/// The fixed pieces of one text, joined.
pub(super) fn fixed(pieces: &[Piece]) -> String {
    let fixed = pieces.iter().filter_map(|piece| match piece {
        Piece::Fixed(text) => Some(text.as_str()),
        Piece::Words | Piece::Marker | Piece::Client => None,
    });
    fixed.collect()
}
