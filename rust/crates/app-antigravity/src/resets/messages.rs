//! Reset message order and the recovery it replaces (`resetsend`, `poolresets`).
use super::{Counted, Rule, RuleState, TOL, due, next_due};
use crate::errors::Pool;

pub const HOLD_FOR: f64 = 1800.0;
pub const MOVE_AFTER: f64 = 3600.0;
pub const KEEP_FOR: f64 = 8.0 * 86400.0;
pub const DUE_FOR: f64 = 86400.0;
pub const MESSAGES_LIMIT: usize = 50;
pub const RECORDS_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordState {
    Waiting,
    InFlight,
    Finished,
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
pub struct Message<'a> {
    pub rule: Rule,
    pub record: Option<RecordState>,
    pub words: Option<&'a str>,
    pub due_at: Option<f64>,
    pub waiting_since: Option<f64>,
    pub launching_at: Option<f64>,
    pub sent_at: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MessageDecision {
    Wait,
    Unknown,
    HandWaiting { became_due: bool },
    Watch { sent_at: Option<f64> },
    ConversationOff,
    Expired,
    LongOff,
}

/// Determine a message's own record answer. A launch, even without a sent move, must only be watched.
pub fn message(
    message: Message<'_>,
    row: Option<Counted>,
    now: f64,
    enabled: Option<bool>,
    longer: Option<bool>,
) -> MessageDecision {
    use MessageDecision::*;
    if message.record == Some(RecordState::InFlight) {
        return Watch {
            sent_at: if message.words.is_some() {
                message.launching_at.or(message.sent_at)
            } else {
                message.sent_at
            },
        };
    }
    if matches!(message.rule.state, RuleState::Done | RuleState::Cancelled) {
        return Wait;
    }
    if message.record != Some(RecordState::Waiting)
        || message.launching_at.is_some()
        || message.sent_at.is_some()
        || !now.is_finite()
        || !message.rule.created_at.is_finite()
    {
        return Unknown;
    }
    if enabled == Some(false) {
        return ConversationOff;
    }
    if now - message.rule.created_at >= KEEP_FOR
        || message
            .due_at
            .is_some_and(|at| now - at.max(message.waiting_since.unwrap_or(0.0)) >= DUE_FOR)
    {
        return Expired;
    }
    if message
        .words
        .is_some_and(|words| words.chars().count() > 2000)
        && longer != Some(true)
    {
        return LongOff;
    }
    if enabled != Some(true) {
        return Unknown;
    }
    if message.words.is_none_or(str::is_empty) {
        return Wait;
    }
    if message.rule.state == RuleState::Ready {
        return HandWaiting { became_due: false };
    }
    match due(message.rule, row) {
        Some(true) => HandWaiting { became_due: true },
        Some(false) => Wait,
        None => Unknown,
    }
}

/// Keep a due message's day from expiring while its conversation's quota is still exhausted.
pub fn move_due(
    message: Message<'_>,
    now: f64,
    latest_stop_reset: Option<f64>,
    usage_unavailable: bool,
) -> Option<f64> {
    let at = message.due_at?;
    (message.rule.state == RuleState::Ready
        && message.record == Some(RecordState::Waiting)
        && now - at >= MOVE_AFTER
        && (latest_stop_reset.is_some_and(|r| r > at) || usage_unavailable))
        .then_some(now)
}

/// Older rule ids are supplied first. In-flight records always precede a rotating sequence of waiting records.
pub fn order<T: Copy>(in_flight: &[T], waiting: &[T], turn: usize) -> (Vec<T>, usize) {
    let mut found = in_flight.to_vec();
    if waiting.is_empty() {
        return (found, turn);
    }
    // The mathematical product modulo n, without overflowing the turn counter.
    let start = ((turn as u128 * RECORDS_LIMIT as u128) % waiting.len() as u128) as usize;
    found.extend(
        waiting
            .iter()
            .cycle()
            .skip(start)
            .take(waiting.len())
            .copied(),
    );
    (found, turn.wrapping_add(1))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    pub pool: Pool,
    pub reset: f64,
    pub at: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Recovery {
    pub usage_limit: Option<bool>,
    pub reset: Option<f64>,
    pub blocked_pool: Pool,
    pub sending_pool: Option<Pool>,
    pub completed_at: Option<f64>,
    pub confirmed_early: bool,
    pub send_now: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Since {
    Time(f64),
    Lifted(Lift),
    Unrelated,
    Unknown,
}

/// The conversation's known early lift, if any, is input and a new lift is returned for storage and counting.
pub fn goes_since(record: Recovery, known: Option<Lift>, now: f64) -> Since {
    if record.usage_limit == Some(false) {
        return Since::Unrelated;
    }
    if record.usage_limit.is_none() || !now.is_finite() {
        return Since::Unknown;
    }
    let Some(reset) = record.reset.filter(|r| r.is_finite()) else {
        return Since::Unknown;
    };
    if reset <= now {
        return Since::Time(reset);
    }
    if !record.confirmed_early
        || record
            .sending_pool
            .is_some_and(|p| p != record.blocked_pool)
    {
        return Since::Unrelated;
    }
    let Some(stopped) = record.completed_at.filter(|t| t.is_finite() && *t <= now) else {
        return Since::Unknown;
    };
    if record.blocked_pool == Pool::Unknown {
        return Since::Unknown;
    }
    if let Some(lift) = known
        && lift.pool == record.blocked_pool
        && lift.at > stopped
        && lift.at <= now
    {
        return Since::Time(lift.at);
    }
    Since::Lifted(Lift {
        pool: record.blocked_pool,
        reset,
        at: now,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryGate {
    Defer,
    Hold,
    Unknown,
}

/// A due message holds its conversation; a counting message holds only the pool of the send's reset.
pub fn recovery_gate(
    record: Recovery,
    since: Since,
    rules: Option<&[(Message<'_>, Option<Counted>)]>,
    now: f64,
) -> RecoveryGate {
    if record.send_now == Some(true) {
        return RecoveryGate::Defer;
    }
    let Some(rules) = rules else {
        return RecoveryGate::Unknown;
    };
    if rules.is_empty() {
        return RecoveryGate::Defer;
    }
    if record.send_now.is_none() || !now.is_finite() {
        return RecoveryGate::Unknown;
    }
    let pool = record.sending_pool.unwrap_or(record.blocked_pool);
    let since = match since {
        Since::Time(at) => at,
        Since::Lifted(lift) => lift.at,
        Since::Unrelated => 0.0,
        Since::Unknown => return RecoveryGate::Unknown,
    };
    if !since.is_finite() {
        return RecoveryGate::Unknown;
    }
    for (message, row) in rules {
        if message.rule.state == RuleState::Ready || message.record == Some(RecordState::InFlight) {
            if let Some(at) = message.due_at.filter(|at| at.is_finite()) {
                if (0.0..HOLD_FOR).contains(&(now - at.max(since))) {
                    return RecoveryGate::Hold;
                }
            } else {
                return RecoveryGate::Unknown;
            }
        } else if record.usage_limit == Some(true)
            && pool == Pool::Unknown
            && message.rule.state == RuleState::Counting
        {
            return RecoveryGate::Unknown;
        } else if message.rule.family.pool == pool
            && next_due(message.rule, *row).is_some()
            && record.usage_limit == Some(true)
            && let (Some(reset), Some(opened)) = (record.reset, row.and_then(|r| r.open_reset_at))
            && (reset - opened).abs() <= TOL
            && now < opened + HOLD_FOR
        {
            return RecoveryGate::Hold;
        }
    }
    RecoveryGate::Defer
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddMessage {
    Allowed,
    OccasionInvalid,
    MessageRefused,
    Full,
    AlreadyScheduled,
    Unknown,
}

/// The transaction still has to repeat these checks under its write lock.
pub fn add_message(
    ordinal: Option<u64>,
    words: Option<&str>,
    repeat: Option<bool>,
    limit: usize,
    pending: Option<usize>,
    already: Option<bool>,
) -> AddMessage {
    if !ordinal.is_some_and(|n| (1..=9).contains(&n)) {
        return AddMessage::OccasionInvalid;
    }
    if !words.is_some_and(|w| (1..=limit).contains(&w.chars().count())) || repeat != Some(false) {
        return AddMessage::MessageRefused;
    }
    if pending.is_some_and(|n| n >= MESSAGES_LIMIT) {
        return AddMessage::Full;
    }
    match (pending, already) {
        (_, Some(true)) => AddMessage::AlreadyScheduled,
        (Some(_), Some(false)) => AddMessage::Allowed,
        _ => AddMessage::Unknown,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancel {
    UnknownRule,
    BeingSent,
    Withdraw,
    Cancel,
}

pub fn cancel(message: Option<Message<'_>>) -> Cancel {
    let Some(m) = message.filter(|m| {
        matches!(
            m.rule.state,
            RuleState::Counting | RuleState::Ready | RuleState::Held
        )
    }) else {
        return Cancel::UnknownRule;
    };
    if m.record == Some(RecordState::InFlight) && m.sent_at.is_some() {
        Cancel::Withdraw
    } else if m.launching_at.is_some()
        || m.record != Some(RecordState::Waiting)
        || m.sent_at.is_some()
    {
        Cancel::BeingSent
    } else {
        Cancel::Cancel
    }
}

pub fn release_unlaunched(m: Message<'_>, claimed: Option<f64>, now: f64) -> bool {
    m.rule.state == RuleState::Ready
        && m.record == Some(RecordState::InFlight)
        && m.launching_at.is_none()
        && m.sent_at.is_none()
        && m.words.is_some()
        && claimed.is_some_and(|at| now - at >= 600.0)
}

/// A recovery may carry the message only under the same atomic claim as its own launch.
pub fn can_carry(m: Message<'_>) -> bool {
    m.rule.state == RuleState::Ready
        && m.record == Some(RecordState::Waiting)
        && m.launching_at.is_none()
        && m.sent_at.is_none()
        && m.words.is_some_and(|w| !w.is_empty())
}
