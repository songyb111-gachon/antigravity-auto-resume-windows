//! The checkup looks at one latest error even when a newer turn exists.
//! Rescan has its own vocabulary. Only a later_message could retire a record.
use super::{Around, ErrorStep, judge};
use crate::{
    delivery::Transcript,
    errors::{ErrorRow, classify_error},
    listing::Row,
    step_id::{is_uuid, step_turn_id},
    steps::{is_idle_status, stop_refusal},
};
use serde_json::{Value, json};

/// None is an unreadable turn. A readable conversation with no dated turn
/// has no line (JSON null).
pub fn diagnostic_turn(
    row: &Row,
    text: &Transcript,
    latest: Option<u64>,
    error: Option<ErrorStep<'_>>,
    since: f64,
    now: f64,
) -> Option<Value> {
    let thread = &row.conversation;
    let mut entry = json!({"thread_id":thread, "category":null, "kind":"desktop",
                          "turns_id":null, "reason":null});
    let Some(error) = error else {
        let Some((index, at, turn)) = text
            .turns
            .iter()
            .filter_map(|turn| {
                Some((
                    turn.step_index?,
                    turn.created_at_epoch.filter(|t| t.is_finite())?,
                    turn,
                ))
            })
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
        else {
            return Some(Value::Null);
        };
        entry["turn_id"] = step_turn_id(thread, index)?.into();
        entry["status"] = super::window::Status::read(turn.status.as_deref())
            .as_str()
            .into();
        entry["completed_at"] = at.into();
        return Some(entry);
    };
    let judged = judge(
        &error,
        &Around {
            conversation: thread,
            transcript: Some(text),
            summary: Some(row),
            latest_turn_step: latest,
            allow_subagent: false,
            now,
        },
    )?;
    let at = judged.completed_at?;
    let refusal = stop_refusal(row.not_fully_idle == Some(true), &row.summary);
    let classified = classify_error(
        Some(&ErrorRow {
            payload: error.payload,
            step_index: &Value::from(error.step_index),
            step_status: error.status,
            summary_cut_off: row.summary.cut_off || row.killed == Some(true),
            summary_refusal: refusal.map(|reason| reason.as_str()),
        }),
        text.conversation_model.as_deref(),
        true,
    );
    entry["turn_id"] = judged.turn_id.into();
    entry["status"] = "failed".into();
    entry["completed_at"] = at.into();
    entry["category"] = classified
        .category
        .map_or(Value::Null, |c| c.as_str().into());
    if !classified.recoverable {
        entry["reason"] = classified.reason.as_str().into();
    } else if let Ok(record) = judged.verdict {
        entry["ordinal"] = record.step_index.into();
        entry["started_at"] = record.started_at.into();
        entry["identity_at"] = record.identity_at.into();
        let detail = &record.classified;
        entry["conversation_model"] = json!(detail.conversation_model);
        entry["conversation_pool"] = detail.conversation_pool.as_str().into();
        entry["blocked_pool"] = detail.blocked_pool.as_str().into();
        entry["step_index"] = record.step_index.into();
        entry["limit_type"] = detail
            .limit_type
            .map(|limit| limit.as_str())
            .or_else(|| detail.category.map(|category| category.as_str()))
            .unwrap_or("unknown")
            .into();
        entry["reset_at"] = json!(detail.reset_at);
        entry["uncertain"] = detail.uncertain.unwrap_or(false).into();
        entry["retry_after"] = json!(detail.retry_after);
        if let Some(turn) = record.user_turn_id {
            entry["user_turn_id"] = turn.into();
        }
        if at < since {
            entry["reason"] = "before_window".into();
        }
    } else {
        entry["reason"] = if is_idle_status(&row.status) == Some(true) {
            "projection_stale"
        } else {
            "conversation_not_idle"
        }
        .into();
    }
    Some(entry)
}

/// A stopped step may have no line in the transcript. Ask the failure
/// scan first. A later turn alone cannot prove that a person wrote it.
pub fn evidence<'a>(
    turn: &str,
    around: &Around<'_>,
    newest: Option<ErrorStep<'_>>,
    errors: impl Iterator<Item = ErrorStep<'a>>,
) -> &'static str {
    let thread = around.conversation;
    let Some(text) = around.transcript else {
        return "unreadable";
    };
    if !is_uuid(thread) || !is_uuid(turn) {
        return "unreadable";
    }
    let matches = |i| step_turn_id(thread, i).as_deref() == Some(turn);
    if let Some(step) = newest
        && matches(step.step_index)
        && judge(&step, around).is_some_and(|found| found.verdict.is_ok())
    {
        return "still_latest";
    }
    let latest = around.latest_turn_step;
    let row = around.summary;
    let later = |i| {
        text.turns
            .iter()
            .any(|t| t.step_index.is_some_and(|n| n > i))
    };
    for step in errors {
        let i = step.step_index;
        if !matches(i) {
            continue;
        }
        let classified = classify_error(
            Some(&ErrorRow {
                payload: step.payload,
                step_index: &Value::from(i),
                step_status: step.status,
                summary_cut_off: false,
                summary_refusal: None,
            }),
            None,
            false,
        );
        if classified.recoverable
            && (later(i)
                || latest.is_some_and(|last| last > i)
                || row
                    .and_then(|r| r.last_user_step.as_u64())
                    .is_some_and(|last| last > i))
        {
            return "superseded";
        }
        break;
    }
    let mut steps = text
        .turns
        .iter()
        .filter_map(|t| t.step_index)
        .chain(text.errors.iter().filter_map(|t| t.step_index));
    match steps.find(|i| matches(*i)) {
        Some(i) if later(i) => "superseded",
        Some(_) => "still_latest",
        None => "unreadable",
    }
}
