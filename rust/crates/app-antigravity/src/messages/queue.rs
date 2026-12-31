//! Exactly one pending prompt per conversation is considered; the caller supplies the complete ordered queue.
use super::{
    DAY, Following, Holds, MOVE_AFTER, Occurrence, Trigger, catch_up, following, series,
    words_problem,
};
use crate::resets::RecordState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptState {
    Waiting,
    Ready,
    Held,
    Done,
    Cancelled,
}
impl PromptState {
    fn pending(self) -> bool {
        matches!(self, Self::Waiting | Self::Ready | Self::Held)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Delivered,
    TurnRunning,
    DependencyFailed,
    Expired,
    Missed,
    Unknown,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Prompt<'a> {
    pub id: u64,
    pub position: u64,
    pub state: PromptState,
    pub reason: Option<Reason>,
    pub record: Option<RecordState>,
    pub has_record: bool,
    pub words: Option<&'a str>,
    pub valid_words: Option<bool>,
    pub trigger: Trigger,
    pub depends: Option<bool>,
    pub created_at: Option<f64>,
    pub due_at: Option<f64>,
    pub waiting_since: Option<f64>,
    pub finished_at: Option<f64>,
    pub launching_at: Option<f64>,
    pub sent_at: Option<f64>,
    pub used: u64,
    pub occurrences: u64,
    pub until: Option<f64>,
}

pub fn could_go(prompt: &Prompt<'_>, queue: &[Prompt<'_>]) -> Option<f64> {
    let due = prompt.due_at.filter(|at| at.is_finite())?;
    let earlier = queue
        .iter()
        .filter(|other| other.position < prompt.position)
        .filter_map(|other| other.finished_at);
    let times = earlier.chain(prompt.waiting_since).chain([due]);
    if times.clone().any(|at| !at.is_finite()) {
        return None;
    }
    times.reduce(f64::max)
}

/// The first pending prompt loses none of its day while a recovery or running turn is known.
pub fn keep(queue: &[Prompt<'_>], now: f64, held: Holds) -> Option<(u64, f64)> {
    let row = queue
        .iter()
        .filter(|row| row.state.pending())
        .min_by_key(|row| row.position)?;
    if matches!(held, Holds::Recovery | Holds::TurnRunning)
        && !matches!(row.trigger, Trigger::Recurring(_) | Trigger::Unknown)
        && matches!(row.state, PromptState::Waiting | PromptState::Ready)
        && row.due_at.is_some_and(|due| now - due >= MOVE_AFTER)
    {
        Some((row.id, now))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    None,
    Unknown,
    Watch,
    Hold(Holds),
    TurnRunningStamp,
    EndConversation,
    CancelWords,
    DependencyWait,
    DependencyFailed,
    SendReady,
    MakeOccurrence { at: f64, used: u64, missed: bool },
    Missed { used: u64 },
    Expire { next: Following, drop_record: bool },
}

/// Decide the edit or record to present. The first pending prompt always blocks the others.
pub fn first(
    queue: &[Prompt<'_>],
    now: f64,
    enabled: Option<bool>,
    longer: Option<bool>,
    held: Holds,
) -> Option<(u64, Action)> {
    let row = queue
        .iter()
        .filter(|row| row.state.pending())
        .min_by_key(|row| row.position)?;
    Some((row.id, decide(row, queue, now, enabled, longer, held)))
}

fn decide(
    row: &Prompt<'_>,
    queue: &[Prompt<'_>],
    now: f64,
    enabled: Option<bool>,
    longer: Option<bool>,
    held: Holds,
) -> Action {
    if row.state == PromptState::Held {
        return Action::None;
    }
    if row.record == Some(RecordState::InFlight) {
        return Action::Watch;
    }
    if row.launching_at.is_some() || row.sent_at.is_some() || !now.is_finite() {
        return Action::Unknown;
    }
    if enabled == Some(false) {
        return Action::EndConversation;
    }
    match words_problem(row.words, row.valid_words, longer) {
        Some(true) => return Action::CancelWords,
        None => return Action::Unknown,
        _ => {}
    }
    if enabled != Some(true) {
        return Action::Unknown;
    }
    if row.state == PromptState::Ready {
        let Some(since) = could_go(row, queue) else {
            return Action::Unknown;
        };
        if now - since >= DAY {
            return expire(row);
        }
        if held != Holds::Clear {
            return hold(row, held);
        }
        return if row.has_record && row.record == Some(RecordState::Waiting) {
            Action::SendReady
        } else {
            Action::Unknown
        };
    }
    if row.depends.is_none() || row.has_record {
        return Action::Unknown;
    }
    if row.depends == Some(true)
        && let Some(last) = queue
            .iter()
            .filter(|p| p.position < row.position)
            .max_by_key(|p| p.position)
    {
        if last.state.pending() {
            return Action::DependencyWait;
        }
        if last.reason != Some(Reason::Delivered) {
            return Action::DependencyFailed;
        }
    }
    let due = row.due_at.unwrap_or(now);
    if !due.is_finite() {
        return Action::Unknown;
    }
    if now < due {
        return Action::None;
    }
    if held != Holds::Clear {
        if held == Holds::Unknown
            && !matches!(row.trigger, Trigger::Recurring(_))
            && now - due >= DAY
        {
            return expire(row);
        }
        return hold(row, held);
    }
    let occurrence = catch_up(
        super::Series {
            due: Some(due),
            ..series(row)
        },
        now,
    );
    match occurrence {
        Occurrence::Due { at, used, missed } => Action::MakeOccurrence { at, used, missed },
        Occurrence::Done { used } => Action::Missed { used },
        Occurrence::Unknown => Action::Unknown,
    }
}

fn hold(row: &Prompt<'_>, held: Holds) -> Action {
    if held == Holds::TurnRunning && row.reason != Some(Reason::TurnRunning) {
        Action::TurnRunningStamp
    } else {
        Action::Hold(held)
    }
}
fn expire(row: &Prompt<'_>) -> Action {
    Action::Expire {
        next: following(series(row), false),
        drop_record: row.has_record,
    }
}

/// Watching should never change rows or claim an occurrence.
pub fn watched_due(
    queue: &[Prompt<'_>],
    now: f64,
    enabled: Option<bool>,
    longer: Option<bool>,
    held: Holds,
) -> Option<(u64, f64)> {
    let row = queue
        .iter()
        .filter(|r| r.state.pending())
        .min_by_key(|r| r.position)?;
    if row.state == PromptState::Held
        || row.record == Some(RecordState::InFlight)
        || row.depends.is_none()
        || row.launching_at.is_some()
        || row.sent_at.is_some()
        || enabled != Some(true)
        || held != Holds::Clear
        || words_problem(row.words, row.valid_words, longer) != Some(false)
    {
        return None;
    }
    if row.depends != Some(false)
        && queue
            .iter()
            .filter(|p| p.position < row.position)
            .max_by_key(|p| p.position)
            .is_some_and(|last| last.state.pending() || last.reason != Some(Reason::Delivered))
    {
        return None;
    }
    let due = row.due_at.unwrap_or(now);
    (now >= due && due.is_finite()).then_some((row.id, due))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GoOn {
    Refused,
    Wait,
    Ready { at: f64, used: u64 },
    Missed { used: u64 },
    Unknown,
}

/// The person's Go on clears the dependency. A held series catches up before claiming, never sending an old slot twice.
pub fn go_on(row: &Prompt<'_>, behind: Option<bool>, now: f64) -> GoOn {
    if row.state != PromptState::Held {
        return GoOn::Refused;
    }
    if behind.is_none() {
        return GoOn::Unknown;
    }
    if row.due_at.is_none_or(|at| at > now) || row.has_record || behind == Some(true) {
        return GoOn::Wait;
    }
    match catch_up(series(row), now) {
        Occurrence::Due { at, used, .. } => GoOn::Ready { at, used },
        Occurrence::Done { used } => GoOn::Missed { used },
        Occurrence::Unknown => GoOn::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueRoom {
    Allowed,
    Full,
    DependencyUnknown,
    Unknown,
}
pub fn queue_room(
    all: Option<usize>,
    conversation: Option<usize>,
    depends: Option<bool>,
    has_predecessor: Option<bool>,
) -> QueueRoom {
    if all.is_some_and(|n| n >= super::PROMPTS_LIMIT)
        || conversation.is_some_and(|n| n >= super::PER_CONVERSATION)
    {
        return QueueRoom::Full;
    }
    if depends == Some(true) && has_predecessor == Some(false) {
        return QueueRoom::DependencyUnknown;
    }
    if all.is_some()
        && conversation.is_some()
        && (depends == Some(false) || (depends == Some(true) && has_predecessor == Some(true)))
    {
        QueueRoom::Allowed
    } else {
        QueueRoom::Unknown
    }
}
