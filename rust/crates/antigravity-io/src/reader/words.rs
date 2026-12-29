//! The part's words and the files' faults in the words of the boundary. Nothing is decided here.
use crate::files::Fault;
use app_antigravity::delivery::parse_rows;
use app_antigravity::errors::{Classification, Pool};
use app_antigravity::passed::window::last_turn;
use app_contract::error::{Answer, FaultKind, ReadFault, Reason};
use app_contract::evidence::{Failure, Occurrence, Position, Reset};
use app_contract::ids::{
    CategoryId, ConversationId, EventId, HistoryId, KindId, NativeCode, PoolId, ProductId,
    Sequence, Time, TurnId,
};
use serde_json::json;
use std::time::Duration;

pub(crate) const PRODUCT: ProductId = ProductId::Antigravity;
pub(crate) const PERSONS: KindId = KindId::lit("persons");
pub(crate) const SUBAGENTS: KindId = KindId::lit("subagents");

/// The word for a file that could not be read. No word says which file, or what was in it.
pub(crate) fn word(fault: Fault) -> &'static str {
    match fault {
        Fault::NotFound => "not_there",
        Fault::Busy => "held_by_another",
        Fault::Refused => "windows_refused",
        Fault::NotPlain => "not_a_plain_file",
        Fault::TooLarge => "too_large_to_read",
        Fault::Changed => "changed_while_read",
        Fault::Forbidden => "never_opened",
        Fault::Malformed => "damaged",
        Fault::OtherShape => "unknown_shape",
        Fault::Other => "not_read",
    }
}
pub(crate) fn told(fault: Fault) -> ReadFault {
    let kind = match fault {
        Fault::NotFound => FaultKind::Unavailable,
        Fault::Busy | Fault::Refused | Fault::Other => FaultKind::Io,
        Fault::NotPlain | Fault::Malformed => FaultKind::Malformed,
        Fault::Changed => FaultKind::Changed,
        Fault::OtherShape => FaultKind::UnsupportedVersion,
        Fault::TooLarge | Fault::Forbidden => FaultKind::Undetermined,
    };
    ReadFault::new(kind, word(fault))
}
pub(crate) fn unsaid<T>(fault: Fault) -> Answer<T> {
    Answer::Unknown(Reason::new(word(fault)))
}

pub(crate) fn time(value: Option<f64>) -> Option<Time> {
    value.and_then(Time::new)
}
pub(crate) fn pool(pool: Pool) -> Answer<PoolId> {
    let known = (pool != Pool::Unknown).then(|| PoolId::read(pool.as_str()));
    Answer::of(known.flatten(), "pool_not_known")
}
/// The pool a word of the tables names.
pub(crate) fn pool_named(id: &PoolId) -> Option<Pool> {
    [Pool::Gemini, Pool::ClaudeGpt]
        .into_iter()
        .find(|pool| pool.as_str() == id.as_str())
}

/// The name of a step (`step_id::step_turn_id`). The part gives it to nobody, but names the last turn of any transcript
/// with it, and so of one with a single row.
fn step_name(id: &ConversationId, step: u64) -> Option<String> {
    let row = json!({"step_index": step, "type": "PLANNER_RESPONSE"});
    let one = parse_rows(&[Some(row)], true)?;
    Some(last_turn(id.as_str(), Some(&one))?.turn_id)
}
pub(crate) fn event(id: &ConversationId, step: u64) -> Option<EventId> {
    EventId::read(PRODUCT, &step_name(id, step)?)
}
pub(crate) fn turn(id: &ConversationId, step: u64) -> Option<TurnId> {
    TurnId::read(PRODUCT, &step_name(id, step)?)
}
pub(crate) fn position(id: &ConversationId, step: u64) -> Option<Position> {
    Some(Position {
        history: HistoryId::of(id),
        index: Sequence::new(i64::try_from(step).ok()?)?,
    })
}

/// A classified error as a failure. `None` where the part names no category.
pub(crate) fn failure(
    occurrence: Occurrence,
    said: &Classification,
    started_at: Option<f64>,
) -> Option<Failure> {
    Some(Failure {
        occurrence,
        category: CategoryId::read(said.category?.as_str())?,
        code: said.unknown_code.as_deref().and_then(NativeCode::read),
        retry_after: said.retry_after.map(Duration::from_secs),
        reset: Answer::of(time(said.reset_at).map(Reset::At), "no_reset"),
        // The error names a reset and not which window it is of.
        window: Answer::of(None, "window_not_said"),
        blocked_pool: pool(said.blocked_pool),
        conversation_pool: pool(said.conversation_pool),
        progress: Answer::of(None, "not_in_the_part"),
        uncertain: said.uncertain == Some(true),
        started_at: Answer::of(time(started_at), "not_said"),
        usage_then: Answer::of(None, "not_written_by_the_app"),
    })
}
