//! What one conversation gives a scan.
use super::words::{event, failure, position, time, told, turn, word};
use crate::data::picture::Picture;
use crate::data::steps::{self as data, Steps};
use crate::files::Fault;
use app_antigravity::delivery::Transcript;
use app_antigravity::errors::Category;
use app_antigravity::listing::{self, Desktop, Row};
use app_antigravity::passed::window::is_brought;
use app_antigravity::passed::{self as rules, Around, ErrorStep, Judged, Record, Skip, judge};
use app_antigravity::steps::{LatestError, StepOccurrence};
use app_contract::error::{Answer, FaultKind, ReadFault, Reason};
use app_contract::evidence::{Conversation, Failure, Look, Occurrence, PassedOver, Running};
use app_contract::ids::{CategoryId, ConversationId, NativeCode, Time};

const NEEDS_PERSON: [Category; 5] = [
    Category::TerminalPermission,
    Category::TerminalPolicy,
    Category::TerminalInvalid,
    Category::TerminalAuth,
    Category::TerminalFailure,
];
/// How a step stands while its turn goes on: RUNNING, GENERATING and WAITING of the app's step statuses.
const GOES_ON: [u64; 3] = [2, 8, 9];

fn unread(kind: FaultKind, why: &'static str) -> Option<Look> {
    Some(Look::Unread(ReadFault::new(kind, why)))
}

fn judged(
    id: &ConversationId,
    steps: &Steps,
    found: &StepOccurrence,
    step: &data::ErrorStep,
    transcript: Option<&Transcript>,
    summary: Option<&Row>,
    now: Time,
) -> Option<Judged> {
    judge(
        &ErrorStep {
            step_index: step.index,
            payload: step.payload.as_deref(),
            status: &step.status,
            times: &step.times,
            user_index: found.user_index,
        },
        &Around {
            conversation: id.as_str(),
            transcript,
            summary,
            latest_turn_step: steps.latest_turn(),
            // Every kind is told; which one is watched is the core's to say.
            allow_subagent: true,
            now: now.seconds(),
        },
    )
}

/// The stop the conversation stands at, where it is one that is recovered.
pub(super) fn standing(id: &ConversationId, picture: &Picture, now: Time) -> Option<Record> {
    newest(id, picture, now)?.verdict.ok().map(|record| *record)
}

/// The conversation's newest error, whatever it is.
pub(super) fn newest(id: &ConversationId, picture: &Picture, now: Time) -> Option<Judged> {
    let steps = picture.steps.as_ref().ok()?.as_ref()?;
    let LatestError::Found(found) = &steps.latest else {
        return None;
    };
    let text = picture.transcript.as_ref().ok()?.as_ref();
    let row = picture.summary.as_ref().ok()?.as_ref();
    judged(
        id,
        steps,
        found,
        steps.error.as_ref()?,
        text.map(|text| &text.parsed),
        row.and_then(|one| one.row.as_deref()),
        now,
    )
}

/// `None` where nothing is wrong with the conversation. Of `agy`'s conversations only the stops that are recovered are
/// told, and none is said to stand still (`CliSource`).
pub fn look(
    conversation: &Conversation,
    picture: &Picture,
    since: Time,
    now: Time,
) -> Option<Look> {
    seen(conversation, picture, since, now, None)
}

/// The same for the app's own, with what a person has to see to. `desktop` is asked only where a turn goes on.
pub(super) fn seen(
    conversation: &Conversation,
    picture: &Picture,
    since: Time,
    now: Time,
    desktop: Option<&dyn Fn() -> Desktop>,
) -> Option<Look> {
    let id = conversation.id();
    let steps = match &picture.steps {
        Err(fault) => return Some(Look::Unread(told(*fault))),
        // Listed and never opened here: there is no turn that could have stopped.
        Ok(None) => return None,
        Ok(Some(steps)) => steps,
    };
    let found = match &steps.latest {
        LatestError::Unknown => {
            return unread(FaultKind::Undetermined, "steps_have_no_order");
        }
        LatestError::NoError => return running(id, steps, picture, desktop),
        LatestError::Found(found) => found,
    };
    let transcript = match &picture.transcript {
        Err(fault) => return Some(Look::Unread(told(*fault))),
        Ok(text) => text.as_ref().map(|text| &text.parsed),
    };
    let summary = match &picture.summary {
        Err(fault) => return Some(Look::Unread(told(*fault))),
        Ok(summary) => summary.as_ref().and_then(|one| one.row.as_deref()),
    };
    let Some(step) = &steps.error else {
        return unread(FaultKind::Malformed, word(Fault::Malformed));
    };
    let judged = judged(id, steps, found, step, transcript, summary, now);
    let Some(judged) = judged else {
        return unread(FaultKind::Undetermined, "no_such_conversation");
    };
    if judged.later {
        // It went on after an error, and may be going on now.
        return running(id, steps, picture, desktop)
            .or_else(|| passed(id, &judged, Skip::NewerTurn.as_str()));
    }
    if !picture.settled {
        return Some(Look::Unread(told(Fault::Changed)));
    }
    match &judged.verdict {
        Ok(record) if !is_brought(record, Some(since.seconds())) => {
            passed(id, &judged, Skip::BeforeWindow.as_str())
        }
        Ok(record) => {
            let user = found.user_index.filter(|_| record.user_turn_id.is_some());
            let progress = transcript.and_then(|parsed| {
                app_antigravity::task::failed_turn_progress(
                    parsed,
                    record.step_index,
                    found.user_index,
                )
            });
            match stopped(conversation, record, user, progress) {
                Some(failure) => Some(Look::Failure(Box::new(failure))),
                // It is a stop, and one of its names or times is none the boundary takes.
                None => unread(FaultKind::Undetermined, "stop_not_named"),
            }
        }
        // Two files that do not tell the same yet are no answer about the stop, and neither is one that is missing.
        Err(why) if why.skip == Skip::ProjectionStale => match transcript {
            None => unread(FaultKind::Unavailable, "no_transcript"),
            Some(one) if !one.complete => unread(FaultKind::Undetermined, "transcript_incomplete"),
            Some(_) => unread(FaultKind::Undetermined, why.skip.as_str()),
        },
        // Never sent for: the core tells a person of the kinds they asked for, and passes over the others.
        Err(why) => match desktop.and_then(|_| told_of(conversation, &judged)) {
            Some(failure) => Some(Look::Failure(Box::new(failure))),
            None => passed(id, &judged, why.skip.as_str()),
        },
    }
}

/// A failure a person may have to see to (`source._decorate_failure`): signing in again, a rule, a permission, or an error
/// this version does not know, with its code. One of their own making is none.
fn told_of(conversation: &Conversation, judged: &Judged) -> Option<Failure> {
    let category = judged.category?;
    rules::told(judged, &NEEDS_PERSON, true)?;
    let id = conversation.id();
    let occurrence = Occurrence::new(
        conversation.clone(),
        event(id, judged.step_index)?,
        Answer::of(None, "not_read"),
        position(id, judged.step_index)?,
        time(judged.identity_at)?,
        Answer::of(time(judged.completed_at), "not_said"),
    )?;
    let said = |why| Answer::of(None, why);
    Some(Failure {
        occurrence,
        category: CategoryId::read(category.as_str())?,
        code: judged.unknown_code.as_deref().and_then(NativeCode::read),
        retry_after: None,
        reset: Answer::of(None, "no_reset"),
        window: Answer::of(None, "window_not_said"),
        blocked_pool: said("not_read"),
        conversation_pool: said("not_read"),
        progress: Answer::of(None, "progress_unknown"),
        uncertain: false,
        started_at: Answer::of(None, "not_said"),
        usage_then: Answer::of(None, "not_written_by_the_app"),
    })
}

fn stopped(
    conversation: &Conversation,
    record: &Record,
    user: Option<u64>,
    progress: Option<bool>,
) -> Option<Failure> {
    let id = conversation.id();
    let occurrence = Occurrence::new(
        conversation.clone(),
        event(id, record.step_index)?,
        Answer::of(user.and_then(|user| turn(id, user)), "message_not_named"),
        position(id, record.step_index)?,
        time(Some(record.identity_at))?,
        // The time of its message where the step says none that can be right (`passed.stop_time`): the core takes up no stop
        // without one.
        Answer::of(time(Some(record.completed_at)), "not_said"),
    )?;
    failure(
        occurrence,
        &record.classified,
        Some(record.started_at),
        progress,
    )
}

fn passed(id: &ConversationId, judged: &Judged, why: &'static str) -> Option<Look> {
    let category = judged.category.map(Category::as_str);
    Some(Look::PassedOver(Box::new(PassedOver {
        reason: Reason::new(why),
        event: Answer::of(event(id, judged.step_index), "not_said"),
        at: Answer::of(time(judged.completed_at), "not_said"),
        category: Answer::of(category.and_then(CategoryId::read), "not_classified"),
    })))
}

/// The turn that goes on, by the newest step's own word.
fn running(
    id: &ConversationId,
    steps: &Steps,
    picture: &Picture,
    desktop: Option<&dyn Fn() -> Desktop>,
) -> Option<Look> {
    let newest = steps.newest.as_ref()?;
    if !newest
        .status
        .is_some_and(|status| GOES_ON.contains(&status))
    {
        return None;
    }
    let Some(turn) = (newest.user_index.or(newest.index)).and_then(|user| turn(id, user)) else {
        return unread(FaultKind::Undetermined, word(Fault::Malformed));
    };
    let row = picture.summary.as_ref().ok().and_then(Option::as_ref);
    // The core tells a turn that has not moved for so long. Counted from the app's start at the earliest: before it had
    // been open for as long, nothing could have moved (`source.stalled_turns`).
    let still = row.and_then(|one| one.row.as_deref()).and_then(|row| {
        let desktop = desktop?();
        let turn = listing::halfway(row, Some(newest), desktop)?;
        Some(turn.moved_at.max(desktop.started_at?))
    });
    Some(Look::Running(Box::new(Running {
        turn,
        // The turn began with its message, whose own time only the transcript has.
        started_at: Answer::of(None, "not_read"),
        moved_at: Answer::of(time(still), "nobody_waits_for_it"),
    })))
}
