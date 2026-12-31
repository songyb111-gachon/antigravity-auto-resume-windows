//! What came after a stop, and how one turn of it ended.
use super::words::{PRODUCT, position, time, told, turn};
use crate::data::picture::Picture;
use crate::data::steps::Steps;
use app_antigravity::delivery::{
    Transcript, TurnStatus, TurnType, UserInput, slice_status, user_input_after,
};
use app_antigravity::listing::Row;
use app_antigravity::steps::{LatestError, is_idle_status};
use app_antigravity::turns::summary_is_running;
use app_contract::error::{Answer, FaultKind, Found, Read, ReadFault};
use app_contract::evidence::{Copies, FirstMessage, LaterTurn, ProofCounts};
use app_contract::evidence::{History, Message, Origin, TurnEnd, TurnOutcome};
use app_contract::ids::{ConversationId, Marker, TurnId};
use app_contract::traits::{HistoryRequest, Proof};

pub(super) fn counts(picture: &Picture, marker: &str) -> Read<ProofCounts> {
    let text = picture
        .transcript
        .as_ref()
        .map_err(|f| told(*f))?
        .as_ref()
        .ok_or(ReadFault::new(FaultKind::Undetermined, "no_transcript"))?;
    let parsed = &text.parsed;
    let aligned = picture
        .steps
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .is_some_and(|steps| {
            steps.latest != LatestError::Unknown
                && parsed
                    .users
                    .iter()
                    .map(|u| u.step_index)
                    .eq(steps.users_after(-1).into_iter().map(Some))
        });
    let whole = picture.settled
        && parsed.complete
        && aligned
        && text.readable
        && app_antigravity::listing::projection_agrees(
            picture
                .summary
                .as_ref()
                .ok()
                .and_then(Option::as_ref)
                .and_then(|s| s.row.as_deref()),
            Some(parsed),
        );
    let copies = app_antigravity::proof::copies(parsed, marker).map(|n| match n {
        0 => Copies::None,
        1 => Copies::One,
        _ => Copies::Multiple,
    });
    Ok(ProofCounts {
        raw_history: Answer::of(text.raw_rows.filter(|_| whole), "incomplete_transcript"),
        copies: Answer::of(copies.filter(|_| whole), "unverified_requests"),
        raw_pending: Answer::of(None, "relay_queue_unread"),
        foreign_pending: Answer::of(None, "other_requests_unread"),
    })
}

pub(super) fn after(request: &HistoryRequest, picture: &Picture) -> Read<History> {
    let id = request.conversation.id();
    let not = |kind, why| ReadFault::new(kind, why);
    let steps = match &picture.steps {
        Err(fault) => return Err(told(*fault)),
        Ok(None) => return Err(not(FaultKind::Unavailable, "no_history_here")),
        Ok(Some(steps)) if steps.latest == LatestError::Unknown => {
            return Err(not(FaultKind::Undetermined, "steps_have_no_order"));
        }
        Ok(Some(steps)) => steps,
    };
    let (parsed, readable) = match &picture.transcript {
        Err(fault) => return Err(told(*fault)),
        Ok(None) => return Err(not(FaultKind::Unavailable, "no_transcript")),
        Ok(Some(text)) => (&text.parsed, text.readable),
    };
    let behind = request.after.index.get();
    let Some(users) = user_input_after(parsed, behind) else {
        // What can be read of it is still there: a marker in it is proof that a message arrived.
        let seen = parsed.users.iter().filter(|user| {
            let step = user.step_index.and_then(|step| i64::try_from(step).ok());
            step.is_some_and(|step| step > behind)
        });
        let messages = seen
            .map(|user| message(id, user.step_index, Some(user)))
            .collect();
        return Ok(History {
            later: Answer::of(None, "incomplete_turns"),
            conversation: request.conversation.clone(),
            messages: Found::partial(messages, "transcript_incomplete"),
            outcome: Answer::of(None, "transcript_incomplete"),
        });
    };
    let messages = users
        .iter()
        .map(|(step, user)| message(id, Some(*step), *user))
        .collect();
    let summary = picture
        .summary
        .as_ref()
        .ok()
        .and_then(Option::as_ref)
        .and_then(|s| s.row.as_deref());
    let why = if !picture.settled {
        Some("changed_while_read")
    } else if users.values().any(Option::is_none) {
        // It is there and cut short, so a marker in it may be missing.
        Some("message_not_whole")
    } else if !users.keys().copied().eq(steps.users_after(behind)) {
        // The database has a message the transcript does not show yet, or the other way round.
        Some("transcript_behind")
    } else if !app_antigravity::listing::projection_agrees(summary, Some(parsed)) {
        // The list can show the next user before either history does.
        Some("projection_stale")
    } else {
        None
    };
    Ok(History {
        later: later(
            request,
            parsed,
            steps,
            summary,
            why.or((!readable).then_some("unverified_requests")),
        ),
        conversation: request.conversation.clone(),
        messages: match why {
            None => Found::whole(messages),
            Some(why) => Found::partial(messages, why),
        },
        outcome: match &request.outcome_of {
            None => Answer::of(None, "not_asked"),
            Some(wanted) => outcome(id, wanted, parsed, steps, summary, why),
        },
    })
}

fn later(
    request: &HistoryRequest,
    parsed: &Transcript,
    steps: &Steps,
    summary: Option<&Row>,
    why: Option<&'static str>,
) -> Answer<Found<LaterTurn>> {
    let id = request.conversation.id();
    let indices = steps.users_after(request.after.index.get());
    // The reference slice scan visits the transcript once per user. Cap total work.
    let size = parsed
        .turns
        .len()
        .saturating_add(parsed.errors.len())
        .saturating_add(steps.all.len());
    if size.saturating_mul(indices.len()) > 4_000_000 {
        return Answer::of(None, "turn_scan_budget");
    }
    let mut items = Vec::new();
    for step in indices {
        let user = parsed.users.iter().find(|u| u.step_index == Some(step));
        let first = match (&request.proof, user) {
            (Some(Proof::Marker(m)), Some(u))
                if why.is_none()
                    && m.product() == PRODUCT
                    && u.content_complete
                    && u.source.as_deref() == Some("USER_EXPLICIT") =>
            {
                if u.markers.iter().any(|text| text == m.as_str()) {
                    Answer::Known(FirstMessage::MatchesProof)
                } else {
                    Answer::Known(FirstMessage::Other)
                }
            }
            _ => Answer::of(None, "first_not_verified"),
        };
        let outcome = if why.is_none() {
            status(
                step,
                slice_status(parsed, step),
                parsed,
                steps,
                summary,
                true,
            )
        } else {
            Answer::of(None, "turn_incomplete")
        };
        items.push(LaterTurn {
            turn: Answer::of(turn(id, step), "no_turn_id"),
            position: Answer::of(position(id, step), "no_turn_position"),
            first,
            outcome,
        });
    }
    Answer::Known(match why {
        Some(reason) => Found::partial(items, reason),
        None => Found::whole(items),
    })
}

fn message(id: &ConversationId, step: Option<u64>, user: Option<&UserInput>) -> Message {
    let step = |why| Answer::of(step, why);
    let markers = user.map(|user| user.markers.as_slice()).unwrap_or_default();
    Message {
        turn: step("no_step").and_then(|step| Answer::of(turn(id, step), "no_id")),
        position: step("no_step").and_then(|step| Answer::of(position(id, step), "no_place")),
        // The relay's own messages stand there in the person's place; only the marker tells them apart.
        origin: match user.and_then(|user| user.source.as_deref()) {
            Some("USER_EXPLICIT") => Answer::Known(Origin::User),
            _ => Answer::of(None, "source_not_known"),
        },
        markers: markers
            .iter()
            .filter_map(|marker| Marker::read(PRODUCT, marker))
            .collect(),
        client_id: None,
        starts_turn: Answer::Known(true),
    }
}

/// How the turn of a message ended.
fn outcome(
    id: &ConversationId,
    wanted: &TurnId,
    parsed: &Transcript,
    steps: &Steps,
    summary: Option<&Row>,
    why: Option<&'static str>,
) -> Answer<TurnEnd> {
    if !parsed.complete {
        return Answer::of(None, "transcript_incomplete");
    }
    let named = |step: &u64| turn(id, *step).is_some_and(|turn| turn == *wanted);
    let Some(begun) = parsed
        .users
        .iter()
        .filter_map(|user| user.step_index)
        .find(named)
    else {
        return Answer::of(None, "turn_not_found");
    };
    let next = next_user(steps, begun);
    let whole = why.is_none()
        && steps.latest != LatestError::Unknown
        && steps
            .all
            .iter()
            .any(|step| step.index == begun && step.step_type == 14)
        && !parsed
            .users
            .iter()
            .filter_map(|user| user.step_index)
            .any(|step| step > begun && next.is_none_or(|next| step < next));
    let Answer::Known(outcome) = status(
        begun,
        slice_status(parsed, begun),
        parsed,
        steps,
        summary,
        whole,
    ) else {
        return Answer::of(None, "turn_status_not_known");
    };
    let within = |step: u64| step >= begun && next.is_none_or(|next| step < next);
    let answered = parsed.turns.iter().any(|turn| {
        turn.kind == TurnType::PlannerResponse
            && turn
                .step_index
                .is_some_and(|step| step > begun && within(step))
            && turn.status.as_deref() == Some("DONE")
    });
    // An error is not the end while the list says that the conversation works: the app may be trying again by itself.
    let ended = outcome != TurnOutcome::Running
        && (next.is_some() || !summary.is_some_and(summary_is_running));
    // `Known(false)` can lead to another continuation, so require a whole ordered history whose slice holds only
    // non-work step types in both the database and the transcript.
    let steps_idle = steps
        .all
        .iter()
        .filter(|step| within(step.index))
        .all(|step| matches!(step.step_type, 14 | 17 | 23 | 101));
    let tx_no_answer = !parsed
        .turns
        .iter()
        .any(|turn| turn.kind == TurnType::PlannerResponse && turn.step_index.is_some_and(within));
    let tx_errors_idle = parsed
        .errors
        .iter()
        .filter(|err| err.step_index.is_some_and(within))
        .all(|err| {
            matches!(
                err.kind.as_deref(),
                Some("USER_INPUT" | "ERROR_MESSAGE" | "CHECKPOINT" | "SYSTEM_MESSAGE")
            )
        });
    let progress = if answered {
        Answer::Known(true)
    } else if ended && whole && steps_idle && tx_no_answer && tx_errors_idle {
        Answer::Known(false)
    } else {
        Answer::of(None, why.unwrap_or("no_answer_seen"))
    };
    let only_compacted = if ended && is_compacted_slice(begun, next, parsed, steps, whole) {
        Answer::Known(true)
    } else if whole
        && steps
            .all
            .iter()
            .filter(|step| step.index > begun && within(step.index))
            .any(|step| matches!(step.step_type, 15 | 17 | 132))
    {
        Answer::Known(false)
    } else {
        Answer::of(None, why.unwrap_or("compaction_not_known"))
    };
    let newest_epoch = parsed
        .turns
        .iter()
        .filter(|turn| turn.step_index.is_some_and(within))
        .filter_map(|turn| turn.created_at_epoch)
        .chain(
            parsed
                .errors
                .iter()
                .filter(|err| err.step_index.is_some_and(within))
                .filter_map(|err| err.created_at_epoch),
        )
        .filter(|at| at.is_finite())
        .reduce(f64::max);
    Answer::Known(TurnEnd {
        outcome,
        position: Answer::of(position(id, begun), "no_place"),
        progress,
        joined: Answer::of(None, "not_in_the_part"),
        ended_at: Answer::of(time(newest_epoch), "not_said"),
        only_compacted,
    })
}

fn next_user(steps: &Steps, begun: u64) -> Option<u64> {
    steps
        .all
        .iter()
        .filter(|step| step.step_type == 14 && step.index > begun)
        .map(|step| step.index)
        .min()
}

/// Whether the slice after `begun` holds only one or more checkpoint steps (23) and the transcript has neither an answer
/// nor an error for it.
fn is_compacted_slice(
    begun: u64,
    next: Option<u64>,
    parsed: &Transcript,
    steps: &Steps,
    whole: bool,
) -> bool {
    if !whole {
        return false;
    }
    let within = |step: u64| step >= begun && next.is_none_or(|next| step < next);
    let mut after = steps
        .all
        .iter()
        .filter(|step| step.index > begun && within(step.index))
        .peekable();
    let only_checkpoints = after.peek().is_some() && after.all(|step| step.step_type == 23);
    let has_tx_answer = parsed
        .turns
        .iter()
        .any(|turn| turn.kind == TurnType::PlannerResponse && turn.step_index.is_some_and(within));
    let has_tx_error = parsed
        .errors
        .iter()
        .any(|err| err.step_index.is_some_and(within));
    only_checkpoints && !has_tx_answer && !has_tx_error
}

/// Whether the summary row confirms that the app's own `/compact` ended: IDLE, `not_fully_idle` 0, termination reason 9.
fn compacted_idle(row: &Row) -> bool {
    let s = &row.summary;
    !summary_is_running(row)
        && is_idle_status(&row.status) == Some(true)
        && matches!(s.summary_status, None | Some(1))
        && row.not_fully_idle == Some(false)
        && !row.has_unknown_state()
        && !s.cut_off
        && !s.summary_unreadable
        && row.killed == Some(false)
        && s.termination_reason == Some(9)
}

fn status(
    begun: u64,
    state: TurnStatus,
    parsed: &Transcript,
    steps: &Steps,
    summary: Option<&Row>,
    whole: bool,
) -> Answer<TurnOutcome> {
    let next = next_user(steps, begun);
    let within = |step: u64| step >= begun && next.is_none_or(|next| step < next);
    let turns = steps.all.iter().filter(|step| within(step.index));
    let newest = turns
        .filter(|step| matches!(step.step_type, 14 | 15 | 17))
        .max_by_key(|step| step.index);
    // A step that stopped stands in the database alone; the transcript has no line for it.
    let stopped = newest.is_some_and(|step| step.step_type == 17);
    // The app's own `/compact` leaves step 14, then step 23, and no answer.
    let compacted_done = !stopped
        && state == TurnStatus::InProgress
        && is_compacted_slice(begun, next, parsed, steps, whole)
        && (next.is_some() || summary.is_some_and(compacted_idle));
    let outcome = match state {
        TurnStatus::Failed => TurnOutcome::Failed,
        TurnStatus::InProgress | TurnStatus::Completed if stopped => TurnOutcome::Failed,
        TurnStatus::InProgress if compacted_done => TurnOutcome::Completed,
        TurnStatus::InProgress => TurnOutcome::Running,
        TurnStatus::Completed => TurnOutcome::Completed,
        TurnStatus::Unknown => return Answer::of(None, "turn_status_not_known"),
    };
    Answer::Known(outcome)
}
