//! What an application part answers when it knows, when it does not, and when it could not look.
//!
//! There are two ways to have no answer and each has one place. A whole read that failed is a [`ReadFault`]; one fact
//! inside a read that otherwise worked is [`Answer::Unknown`]. Both mean "wait". A list says for itself whether it is whole
//! ([`Found`]), because "nothing found" is an answer only then.
//!
//! An unknown can be passed on and joined with others, and never becomes a value: there is no default, no comparison and
//! no `unwrap_or`.
//!
//! ```compile_fail
//! use car_machine::app::error::{Answer, Reason};
//! // Two accounts nobody could read are not the same account.
//! let (a, b): (Answer<u8>, Answer<u8>) = (Answer::Unknown(Reason::new("unread")), Answer::Unknown(Reason::new("unread")));
//! assert!(a == b);
//! ```
//!
//! ```compile_fail
//! use car_machine::app::error::{Answer, Reason};
//! let left: bool = Answer::<bool>::Unknown(Reason::new("unread")).unwrap_or(true);
//! ```

use crate::app::ids::is_word;
use std::fmt;

/// Why, in the reference's own word (`"transcript_unread"`, `"unmeasured:A-M2"`). Only a text the program itself spells
/// can be one, so nothing an app wrote, no path and no message, gets out this way (`AdapterError`).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reason(&'static str);

impl Reason {
    /// A list with nothing in it was asked for a value.
    pub const EMPTY: Self = Self("nothing_to_read");
    /// Two things that must be one were found.
    pub const AMBIGUOUS: Self = Self("more_than_one");
    /// Two observations of one fact differ.
    pub const CONTRADICTION: Self = Self("observations_differ");
    /// The part's answer is not one to what was asked.
    pub const NOT_THE_QUESTION: Self = Self("answered_something_else");
    /// The part answered from an older look than was asked for.
    pub const STALE: Self = Self("answer_too_old");
    /// The part says that it looked at a moment that has not come yet: a clock was set back, or misread.
    pub const FROM_LATER: Self = Self("answer_from_later");
    /// Something is needed that nobody looked at.
    pub const NOT_LOOKED_AT: Self = Self("not_looked_at");
    /// The database was read without its write-ahead log, where the newest rows are for up to half a minute.
    pub const SETTLED_ONLY: Self = Self("write_ahead_log_not_read");
    /// The word given was not a word.
    pub const UNNAMED: Self = Self("reason_not_named");

    /// The reason `word`; a sentence or an empty text gives [`Reason::UNNAMED`], which is still a reason to wait.
    pub fn new(word: &'static str) -> Self {
        if is_word(word) {
            Self(word)
        } else {
            Self::UNNAMED
        }
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl fmt::Debug for Reason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Reason({})", self.0)
    }
}

/// What kind of failure a failed read was. It decides what a person is told and how soon to look again, never whether to
/// send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaultKind {
    /// It is not there yet or not running (`HistoryNotYet`).
    Unavailable,
    /// It is there and cannot be understood.
    Malformed,
    /// It changed while it was read; look again soon.
    Changed,
    /// This version of the app keeps it in a way this program does not know.
    UnsupportedVersion,
    /// Windows refused the read.
    Io,
    /// It was read and understood, and does not say.
    Undetermined,
}

/// A read that gives no answer at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadFault {
    pub kind: FaultKind,
    pub reason: Reason,
}

impl ReadFault {
    pub fn new(kind: FaultKind, reason: &'static str) -> Self {
        Self {
            kind,
            reason: Reason::new(reason),
        }
    }
}

/// What every method that looks at the app gives back.
pub type Read<T> = Result<T, ReadFault>;

/// One fact: known, or unknown for a reason.
#[derive(Clone, Copy, Debug)]
#[must_use]
pub enum Answer<T> {
    Known(T),
    Unknown(Reason),
}

impl<T> Answer<T> {
    /// A part's `Option`, whose `None` means "it could not be told". Where `None` means "there is none", wrap the option
    /// itself: `Answer::Known(None)`.
    pub fn of(value: Option<T>, otherwise: &'static str) -> Self {
        match value {
            Some(value) => Self::Known(value),
            None => Self::Unknown(Reason::new(otherwise)),
        }
    }

    pub fn as_ref(&self) -> Answer<&T> {
        match self {
            Self::Known(value) => Answer::Known(value),
            Self::Unknown(reason) => Answer::Unknown(*reason),
        }
    }

    pub fn map<U>(self, with: impl FnOnce(T) -> U) -> Answer<U> {
        match self {
            Self::Known(value) => Answer::Known(with(value)),
            Self::Unknown(reason) => Answer::Unknown(reason),
        }
    }

    pub fn and_then<U>(self, with: impl FnOnce(T) -> Answer<U>) -> Answer<U> {
        match self {
            Self::Known(value) => with(value),
            Self::Unknown(reason) => Answer::Unknown(reason),
        }
    }

    /// Both, or the first reason why not.
    pub fn zip<U>(self, other: Answer<U>) -> Answer<(T, U)> {
        self.and_then(|one| other.map(|two| (one, two)))
    }

    /// Two observations of one fact: the fact when both are known and equal, unknown otherwise.
    pub fn agree(self, other: Self) -> Self
    where
        T: PartialEq,
    {
        self.zip(other).and_then(|(one, two)| {
            if one == two {
                Self::Known(one)
            } else {
                Self::Unknown(Reason::CONTRADICTION)
            }
        })
    }

    /// Whether it is known and passes `test`. The other answer is "no or unknown": never use it as a no.
    pub fn holds(&self, test: impl FnOnce(&T) -> bool) -> bool {
        match self {
            Self::Known(value) => test(value),
            Self::Unknown(_) => false,
        }
    }

    pub fn why_unknown(&self) -> Option<Reason> {
        match self {
            Self::Known(_) => None,
            Self::Unknown(reason) => Some(*reason),
        }
    }

    /// The value for a caller that cannot go on without it (`?`).
    pub fn needed(self) -> Read<T> {
        match self {
            Self::Known(value) => Ok(value),
            Self::Unknown(reason) => Err(ReadFault {
                kind: FaultKind::Undetermined,
                reason,
            }),
        }
    }
}

impl Answer<bool> {
    /// Whether every one is so. One that is certainly not settles it, whatever the others would have said; else one that is
    /// unknown leaves it unknown, with the first reason. Asked about nothing, it says nothing.
    pub fn every(answers: impl IntoIterator<Item = Self>) -> Self {
        let mut so_far = Self::Unknown(Reason::EMPTY);
        let mut unknown = None;
        for answer in answers {
            match answer {
                Self::Known(false) => return answer,
                Self::Known(true) => so_far = answer,
                Self::Unknown(reason) => {
                    unknown.get_or_insert(reason);
                }
            }
        }
        unknown.map_or(so_far, Self::Unknown)
    }
}

/// A failed read as one unknown fact. Its kind is lost: one fact is not read again alone.
impl<T> From<Read<T>> for Answer<T> {
    fn from(read: Read<T>) -> Self {
        match read {
            Ok(value) => Self::Known(value),
            Err(fault) => Self::Unknown(fault.reason),
        }
    }
}

/// Whether a list holds everything that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Coverage {
    /// Everything in the range that was asked for was looked at and could be read. An older part that was not asked for
    /// may be cut off: a long conversation read from its end is whole for what came after a stop. A database read without its
    /// write-ahead log is not whole ([`Reason::SETTLED_ONLY`]).
    Whole,
    Partial(Reason),
}

/// A list and whether it is whole. What is in it is certain; what is not in it is only certain when it is whole.
#[derive(Clone, Debug)]
#[must_use]
pub struct Found<T> {
    pub items: Vec<T>,
    pub coverage: Coverage,
}

impl<T> Found<T> {
    pub fn whole(items: Vec<T>) -> Self {
        Self {
            items,
            coverage: Coverage::Whole,
        }
    }

    pub fn partial(items: Vec<T>, why: &'static str) -> Self {
        Self {
            items,
            coverage: Coverage::Partial(Reason::new(why)),
        }
    }

    /// Whether one passes `test`: one that was seen settles it, none settles it only in a whole list.
    pub fn any(&self, test: impl FnMut(&T) -> bool) -> Answer<bool> {
        match self.coverage {
            _ if self.items.iter().any(test) => Answer::Known(true),
            Coverage::Whole => Answer::Known(false),
            Coverage::Partial(reason) => Answer::Unknown(reason),
        }
    }

    /// The only one that passes `test`, `None` where there is none. Two are ambiguous, and in a list that is not whole a
    /// second one may be missing (Claude's `unique_record`, every product's search for its marker).
    pub fn only(&self, mut test: impl FnMut(&T) -> bool) -> Answer<Option<&T>> {
        let mut passing = self.items.iter().filter(|item| test(item));
        let first = passing.next();
        match self.coverage {
            _ if passing.next().is_some() => Answer::Unknown(Reason::AMBIGUOUS),
            Coverage::Whole => Answer::Known(first),
            Coverage::Partial(reason) => Answer::Unknown(reason),
        }
    }
}
