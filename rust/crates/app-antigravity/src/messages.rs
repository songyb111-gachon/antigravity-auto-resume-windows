//! Queue and Chat admission and ordering. Actual words, claims and delivery remain core's.
use crate::resets::RecordState;

pub mod advanced;
mod queue;
mod series;
pub use queue::*;
pub use series::*;

pub const PROMPTS_LIMIT: usize = 50;
pub const PER_CONVERSATION: usize = 20;
pub const CHAT_PER_CONVERSATION: usize = 30;
pub const CHAT_PER_DAY: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    Clear,
    Recovery,
    TurnRunning,
    Unknown,
}

pub fn holds(recovering: Option<bool>, running: Option<bool>) -> Holds {
    match (recovering, running) {
        (Some(true), _) => Holds::Recovery,
        (_, Some(true)) => Holds::TurnRunning,
        (Some(false), Some(false)) => Holds::Clear,
        _ => Holds::Unknown,
    }
}

/// The shared prompt validator supplies `valid` (product text, marker, controls and command-line fit).
pub fn words_problem(
    words: Option<&str>,
    valid: Option<bool>,
    longer: Option<bool>,
) -> Option<bool> {
    let Some(words) = words else {
        return Some(true);
    };
    if crate::text::strip(words).is_empty() || valid == Some(false) {
        return Some(true);
    }
    if words.chars().count() > 2000 && longer != Some(true) {
        return Some(true);
    }
    valid.map(|_| false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatState {
    Waiting,
    InFlight,
    Finished,
    Cancelled,
}

pub struct ChatMessage<'a> {
    pub id: &'a str,
    pub state: ChatState,
    pub record: Option<RecordState>,
    pub words: Option<&'a str>,
    pub sent_at: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatDecision {
    None,
    Wait(Holds),
    ConversationOff,
    Watch { sent_at: Option<f64> },
    Send,
}

/// Oldest pending chat of one conversation, including a watch after the capability is disarmed.
pub fn chat_message(message: &ChatMessage<'_>, enabled: Option<bool>, held: Holds) -> ChatDecision {
    match message.state {
        ChatState::InFlight => ChatDecision::Watch {
            sent_at: message.sent_at,
        },
        ChatState::Waiting if enabled == Some(false) => ChatDecision::ConversationOff,
        ChatState::Waiting
            if enabled != Some(true)
                || message.record != Some(RecordState::Waiting)
                || message.sent_at.is_some() =>
        {
            ChatDecision::Wait(Holds::Unknown)
        }
        ChatState::Waiting if held != Holds::Clear => ChatDecision::Wait(held),
        ChatState::Waiting
            if message
                .words
                .is_some_and(|w| !crate::text::strip(w).is_empty()) =>
        {
            ChatDecision::Send
        }
        _ => ChatDecision::None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    Clear,
    Held,
    Unknown,
}

/// Only the ledger's submission-safe hold extends the day of a waiting occurrence.
pub fn paced(gate: Option<&str>, reason: Option<&str>) -> Pace {
    match (gate, reason) {
        (Some("submission_safe"), Some("held")) => Pace::Held,
        (Some(_), Some(_)) | (None, None) => Pace::Clear,
        _ => Pace::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Recovery,
    WrapUp,
    Reset,
    Queue,
    Chat,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    pub id: &'a str,
    pub thread: &'a str,
    pub source: Source,
    pub waiting: bool,
    pub written: Option<f64>,
    pub pace: Pace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    First,
    Later,
    Unknown,
}

/// Pairwise chat/queue ordering, scoped to one conversation. A pace-only queue hold lets chat go.
pub fn written_order(chat: Candidate<'_>, queue: Candidate<'_>) -> (Order, Order) {
    if chat.thread != queue.thread
        || !chat.waiting
        || !queue.waiting
        || chat.source != Source::Chat
        || queue.source != Source::Queue
    {
        return (Order::First, Order::First);
    }
    if queue.pace == Pace::Held {
        return (Order::First, Order::Later);
    }
    let (Some(c), Some(q)) = (
        chat.written.filter(|v| v.is_finite()),
        queue.written.filter(|v| v.is_finite()),
    ) else {
        return (Order::Unknown, Order::Unknown);
    };
    if queue.pace == Pace::Unknown {
        return (Order::Unknown, Order::Unknown);
    }
    if q <= c {
        (Order::Later, Order::First)
    } else {
        (Order::First, Order::Later)
    }
}

pub fn written(prompt: &Prompt<'_>) -> Option<f64> {
    let at = prompt.created_at.filter(|at| at.is_finite())?;
    if prompt.trigger == Trigger::AfterTurn {
        Some(at)
    } else {
        prompt
            .due_at
            .filter(|at| at.is_finite())
            .map(|due| at.max(due))
    }
}

/// Filter candidates by the chat/queue decision. The generic core's order of in-flight and capability records follows.
pub fn in_written_order<'a>(candidates: &[Candidate<'a>]) -> Vec<Candidate<'a>> {
    candidates
        .iter()
        .copied()
        .filter(|candidate| {
            candidates
                .iter()
                .all(|other| match (candidate.source, other.source) {
                    (Source::Chat, Source::Queue) => {
                        written_order(*candidate, *other).0 == Order::First
                    }
                    (Source::Queue, Source::Chat) => {
                        written_order(*other, *candidate).1 == Order::First
                    }
                    _ => true,
                })
        })
        .collect()
}

/// One known pending recovery or wrap-up for this conversation must finish before its own ordinary messages.
/// Reset/recovery arbitration is the reset-specific gate, not this queue priority.
pub fn send_priority(source: Source, recovery: Option<bool>, wrapup: Option<bool>) -> Order {
    if !matches!(source, Source::Chat | Source::Queue) {
        return Order::First;
    }
    match (recovery, wrapup) {
        (Some(true), _) | (_, Some(true)) => Order::Later,
        (Some(false), Some(false)) => Order::First,
        _ => Order::Unknown,
    }
}
