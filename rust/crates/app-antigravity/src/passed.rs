//! Why a stop is taken up or passed over (`antigravity/passed.py`, and the choices around it in `source.py`).
//!
//! `judge` decides one error step, for detection and for the skipped list alike, so the two cannot disagree. `window`
//! puts the decisions of many conversations together.
pub mod diagnostics;
pub mod window;

use crate::{
    delivery::{Transcript, TurnType},
    errors::{Category, Classification, ErrorRow, Reason, classify_error},
    listing::{Row, projection_agrees},
    step_id::step_turn_id,
    steps::{StepTimes, is_idle_status, names_user_step, occurrence_times, stop_refusal},
};
use serde_json::Value;

/// Why a turn was passed over (`domain.skips`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skip {
    /// It is older than the look back.
    BeforeWindow,
    /// The conversation went on.
    NewerTurn,
    /// It is a subagent's.
    OtherKind,
    /// The summaries do not list its conversation.
    UnknownConversation,
    /// Not a kind that is recovered.
    NotRecovered,
    /// The app takes it up again by itself.
    InterruptedAppResumes,
    ConversationNotIdle,
    NotFullyIdle,
    BackgroundTasks,
    TerminationNotError,
    /// The summary and the transcript do not tell the same yet.
    ProjectionStale,
}
impl Skip {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BeforeWindow => "before_window",
            Self::NewerTurn => "newer_turn",
            Self::OtherKind => "other_kind",
            Self::UnknownConversation => "unknown_conversation",
            Self::NotRecovered => "not_recovered_kind",
            Self::InterruptedAppResumes => "interrupted_app_resumes",
            Self::ConversationNotIdle => "conversation_not_idle",
            Self::NotFullyIdle => "not_fully_idle",
            Self::BackgroundTasks => "background_tasks",
            Self::TerminationNotError => "termination_not_error",
            Self::ProjectionStale => "projection_stale",
        }
    }
}
/// A reason, and the kind word that goes with two of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Why {
    pub skip: Skip,
    pub kind: Option<String>,
}
impl From<Skip> for Why {
    fn from(skip: Skip) -> Self {
        Self { skip, kind: None }
    }
}
/// A kind word that is safe to print (`skips.kind`).
pub fn kind(value: Option<&str>) -> String {
    match value {
        None => "none",
        Some(text) if text.to_lowercase().contains("subagent") => "subagent",
        Some(text)
            if (1..=32).contains(&text.len())
                && text
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')) =>
        {
            text
        }
        Some(_) => "other",
    }
    .to_owned()
}

/// One error step of a conversation's database (`history._error_step`).
#[derive(Debug, Clone, Copy)]
pub struct ErrorStep<'a> {
    pub step_index: u64,
    pub payload: Option<&'a [u8]>,
    pub status: &'a Value,
    pub times: &'a StepTimes,
    /// The newest user step before it, from the same read.
    pub user_index: Option<u64>,
}
/// What surrounds an error step.
#[derive(Debug, Clone, Copy)]
pub struct Around<'a> {
    pub conversation: &'a str,
    /// The conversation's transcript. `None` where it has none.
    pub transcript: Option<&'a Transcript>,
    /// Its row among the summaries. `None` where they do not list it.
    pub summary: Option<&'a Row>,
    /// The newest user, answer or error step of the database, from the same read as the error step. `None` where it
    /// could not be read: something newer may stand there.
    pub latest_turn_step: Option<u64>,
    /// Whether a subagent's stop may be taken up.
    pub allow_subagent: bool,
    pub now: f64,
}

/// A stop that is taken up (`passed._build_record`, `source._decorate_failure`).
#[derive(Debug, PartialEq)]
pub struct Record {
    pub conversation: String,
    pub turn_id: String,
    pub step_index: u64,
    pub started_at: f64,
    /// When the turn stopped, or the time of its message where the step gives none that can be right
    /// (`passed.stop_time`). `Judged::stopped_at` is only ever the step's own.
    pub completed_at: f64,
    /// The time of the person's message, from which the interruption's ID is made.
    pub identity_at: f64,
    /// The turn of that message.
    pub user_turn_id: Option<String>,
    pub classified: Classification,
}
/// What is known of one error step, taken up or not (`passed.evaluate_error_step`).
#[derive(Debug, PartialEq)]
pub struct Judged {
    pub turn_id: String,
    pub step_index: u64,
    pub completed_at: Option<f64>,
    pub stopped_at: Option<f64>,
    pub identity_at: Option<f64>,
    /// Whether the conversation went on after it.
    pub later: bool,
    pub category: Option<Category>,
    /// The code of an error nobody knows, where nothing else kept it back.
    pub unknown_code: Option<String>,
    /// The stop, or why it is passed over.
    pub verdict: Result<Box<Record>, Why>,
}

/// The user step an error answers, where the transcript names it once and none is newer (`passed.user_step_index`).
fn user_step(parsed: &Transcript, step: &ErrorStep<'_>) -> Option<u64> {
    let mut users: Vec<u64> = parsed
        .users
        .iter()
        .filter_map(|user| user.step_index)
        .filter(|index| *index < step.step_index)
        .collect();
    users.sort_unstable();
    let newest = users.pop()?;
    (parsed.complete && Some(newest) == step.user_index && users.last() != Some(&newest))
        .then_some(newest)
}
/// When the turn of an error step began: the time of the newest message up to it (`passed._started_at`).
fn started_at(parsed: &Transcript, step_index: u64) -> Option<f64> {
    parsed
        .turns
        .iter()
        .filter(|turn| turn.kind == TurnType::UserInput)
        .filter_map(|turn| {
            turn.step_index
                .filter(|index| *index <= step_index)
                .zip(turn.created_at_epoch)
        })
        // Python's `max` keeps the first of equal ones, and Rust's the last.
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
        .map(|(_, at)| at)
}

/// Whether an error step is left over from turns that an edited or retried message replaced
/// (`passed._of_replaced_turns`): the new turns take their step numbers again, so it would stand under a message sent
/// after it, with a reset time of the past.
fn of_replaced_turns(
    parsed: Option<&Transcript>,
    step: &ErrorStep<'_>,
    user_at: Option<f64>,
) -> bool {
    parsed.is_some_and(|p| p.rewound)
        && step
            .times
            .stop_epoch()
            .zip(user_at)
            .is_some_and(|(stopped, sent)| stopped < sent)
}

/// Decide one error step (`passed.evaluate_error_step` with the classifier of `errors.py`), in the reference's order.
/// `None` for a conversation whose ID is none.
///
/// Three doubts are `ProjectionStale` here and no obstacle to the reference: a newest step that was not read, a summary
/// that `projection_agrees` refuses for its number of steps, and a flag without a value. The last look before a send
/// refuses the last two, so such a stop would be taken up and refused until its tries were used up. Passed over, it is
/// looked at again and costs no try.
pub fn judge(step: &ErrorStep<'_>, around: &Around<'_>) -> Option<Judged> {
    let index = step.step_index;
    let turn_id = step_turn_id(around.conversation, index)?;
    let parsed = around.transcript;
    let user_index = step.user_index.filter(|user| *user < index);
    let mut users = parsed
        .iter()
        .flat_map(|p| &p.users)
        .filter(|user| user_index.is_some() && user.step_index == user_index);
    let user_at = match (users.next(), users.next()) {
        (Some(user), None) => user.created_at_epoch,
        _ => None,
    };
    let times = occurrence_times(user_at, step.times, around.now);
    let completed_at = times.stopped_at.or(times.identity_at);
    let later = around.latest_turn_step.is_some_and(|last| last > index)
        || parsed.is_some_and(|p| {
            p.last_step_index.is_some_and(|last| last > index)
                || p.turns
                    .iter()
                    .any(|turn| turn.step_index.is_some_and(|at| at > index))
        })
        || around.summary.is_some_and(|row| {
            row.last_user_step
                .as_i64()
                .is_some_and(|last| i128::from(last) > i128::from(index))
        });
    let number = Value::from(index);
    let classified = classify_error(
        Some(&ErrorRow {
            payload: step.payload,
            step_index: &number,
            step_status: step.status,
            summary_cut_off: false,
            summary_refusal: None,
        }),
        parsed.and_then(|p| p.conversation_model.as_deref()),
        true,
    )
    .of_the_stop();
    let mut judged = Judged {
        turn_id: turn_id.clone(),
        step_index: index,
        completed_at,
        stopped_at: times.stopped_at,
        identity_at: times.identity_at,
        later,
        category: classified.category,
        unknown_code: None,
        verdict: Err(Skip::ProjectionStale.into()),
    };
    if let Some(why) = kept_back(around, later) {
        judged.verdict = Err(why);
        return Some(judged);
    }
    let agrees = user_index
        .zip(around.summary)
        .and_then(|(user, row)| names_user_step(&row.last_user_step, &Value::from(user)))
        == Some(true)
        && around.latest_turn_step == Some(index)
        && projection_agrees(around.summary, parsed)
        && !around.summary.is_some_and(Row::has_unknown_state)
        && !of_replaced_turns(parsed, step, times.identity_at);
    let (Some(parsed), true, Some(identity_at), Some(completed_at)) = (
        parsed.filter(|p| p.complete),
        agrees,
        times.identity_at,
        completed_at,
    ) else {
        return Some(judged);
    };
    if classified.category == Some(Category::Unknown) {
        judged.unknown_code.clone_from(&classified.unknown_code);
    }
    judged.verdict = if classified.recoverable {
        Ok(Box::new(Record {
            conversation: around.conversation.to_owned(),
            turn_id,
            step_index: index,
            started_at: started_at(parsed, index).unwrap_or(identity_at),
            completed_at,
            identity_at,
            user_turn_id: user_step(parsed, step)
                .and_then(|user| step_turn_id(around.conversation, user)),
            classified,
        }))
    } else {
        Err(not_recovered(&classified))
    };
    Some(judged)
}
/// What keeps every stop of the conversation back, whatever its error is.
fn kept_back(around: &Around<'_>, later: bool) -> Option<Why> {
    if later {
        return Some(Skip::NewerTurn.into());
    }
    let Some(row) = around.summary else {
        return Some(Skip::UnknownConversation.into());
    };
    if !around.allow_subagent && row.is_subagent() {
        return Some(Why {
            skip: Skip::OtherKind,
            kind: Some("subagent".to_owned()),
        });
    }
    if row.killed == Some(true) || row.summary.cut_off {
        return Some(Skip::InterruptedAppResumes.into());
    }
    if !row.status.is_string() || is_idle_status(&row.status) != Some(true) {
        return Some(Skip::ConversationNotIdle.into());
    }
    stop_refusal(row.not_fully_idle == Some(true), &row.summary)
        .and_then(refusal)
        .map(Why::from)
}
fn refusal(reason: Reason) -> Option<Skip> {
    match reason {
        Reason::NotFullyIdle => Some(Skip::NotFullyIdle),
        Reason::BackgroundTasks => Some(Skip::BackgroundTasks),
        Reason::TerminationNotError => Some(Skip::TerminationNotError),
        Reason::InterruptedAppResumes => Some(Skip::InterruptedAppResumes),
        _ => None,
    }
}
/// The reason for an error that is not recovered (`passed._unrecoverable_why`).
fn not_recovered(classified: &Classification) -> Why {
    refusal(classified.reason).map_or_else(
        || Why {
            skip: Skip::NotRecovered,
            kind: Some(kind(Some(
                classified
                    .category
                    .map_or(classified.reason.as_str(), Category::as_str),
            ))),
        },
        Why::from,
    )
}

/// How a stop that is not recovered may still be told of (`source._decorate_failure`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// A person has to do something. Never sent for.
    NeedsYou,
    /// The advanced edition may take it up under its own rules (`failures.ADMISSIBLE`).
    Admissible,
}
/// Whether a stop passed over for its kind alone is told of. `needs_you` are the kinds a person asked to be told of;
/// a stop of their own making and one of an unknown kind are never among them.
pub fn told(judged: &Judged, needs_you: &[Category], admissible: bool) -> Option<Told> {
    let Err(why) = &judged.verdict else {
        return None;
    };
    let category = judged.category?;
    judged.completed_at?;
    if why.skip != Skip::NotRecovered {
        None
    } else if admissible
        && matches!(
            category,
            Category::Unknown
                | Category::TerminalAuth
                | Category::TerminalFailure
                | Category::TerminalInvalid
        )
    {
        Some(Told::Admissible)
    } else if needs_you.contains(&category)
        && matches!(
            category,
            Category::TerminalPermission
                | Category::TerminalPolicy
                | Category::TerminalInvalid
                | Category::TerminalAuth
                | Category::TerminalFailure
        )
    {
        Some(Told::NeedsYou)
    } else {
        None
    }
}

/// The durable row of a recovery, as far as the transcript has to agree with it.
#[derive(Debug, Clone, Copy)]
pub struct ClaimedStop<'a> {
    pub interruption_id: &'a str,
    pub marker: &'a str,
    pub turn_id: &'a str,
    pub step_index: u64,
    /// The pool, where the row names one.
    pub blocked_pool: Option<crate::errors::Pool>,
}
/// Whether the conversation still stands at that very stop, with no trace of this send (`source.failure_matches`).
/// `interruption_id` is the ID the core makes of `found` for the claim's home.
pub fn is_still_at(
    claim: &ClaimedStop<'_>,
    row: Option<&Row>,
    parsed: Option<&Transcript>,
    found: Option<&Record>,
    interruption_id: Option<&str>,
) -> bool {
    projection_agrees(row, parsed)
        && parsed.is_some_and(|p| !p.markers.iter().any(|m| m == claim.marker))
        && found.is_some_and(|found| {
            found.turn_id == claim.turn_id
                && found.step_index == claim.step_index
                && claim
                    .blocked_pool
                    .is_none_or(|pool| found.classified.blocked_pool == pool)
        })
        && interruption_id == Some(claim.interruption_id)
}
