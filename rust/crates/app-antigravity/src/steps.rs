//! Recorded summary and step facts from `history.py`.
use crate::errors::Reason;
use crate::wire::{Message, decode};
use serde_json::Value;

/// Whether the summary status explicitly represents idle (`history.is_idle_status`).
pub fn is_idle_status(status: &Value) -> Option<bool> {
    if let Some(s) = status.as_str() {
        return match s {
            "IDLE" | "CASCADE_RUN_STATUS_IDLE" => Some(true),
            "RUNNING"
            | "CANCELING"
            | "BUSY"
            | "CASCADE_RUN_STATUS_RUNNING"
            | "CASCADE_RUN_STATUS_CANCELING"
            | "CASCADE_RUN_STATUS_BUSY" => Some(false),
            _ => None,
        };
    }
    match status.as_i64() {
        Some(1) => Some(true),
        Some(2..=4) => Some(false),
        _ => None,
    }
}

/// Summary facts retain absent fields, because absent is not affirmative idle evidence (`_summary_facts`).
#[derive(Debug, Default, PartialEq)]
pub struct SummaryFacts {
    /// Only for the person's list. A hidden conversation still spends quota.
    pub kept_out_of_sight: Option<bool>,
    pub cut_off: bool,
    pub summary_status: Option<u64>,
    pub summary_not_fully_idle: Option<u64>,
    pub termination_reason: Option<u64>,
    pub background_task_count: Option<u64>,
    pub has_running_subagents: Option<u64>,
    pub summary_last_modified_at: Option<f64>,
    pub summary_unreadable: bool,
}

fn timestamp(msg: &Message<'_>, field: u32) -> Option<f64> {
    let ts = msg.child(msg.bytes(field).ok()??).ok()?;
    let sec = ts.integer(1).ok()??;
    let nano = ts.integer(2).ok()?.unwrap_or(0);
    if sec >= 1 << 63 || nano > 999_999_999 {
        return None;
    }
    let value = sec as f64 + nano as f64 / 1e9;
    (946_684_800.0..=4_102_444_800.0)
        .contains(&value)
        .then_some(value)
}

// A broken nested annotation says nothing about visibility or about running work.
fn hidden(message: &Message<'_>) -> Option<bool> {
    fn flag(message: &Message<'_>, path: &[u32], number: u32) -> Option<bool> {
        if let Some((first, rest)) = path.split_first() {
            return match message.bytes(*first).ok()? {
                None => Some(false),
                Some(raw) => flag(&message.child(raw).ok()?, rest, number),
            };
        }
        Some(message.integer(number).ok()?.is_some_and(|n| n != 0))
    }
    Some(
        matches!(message.integer(22).ok()?, Some(22 | 23))
            || flag(message, &[15], 4)?
            || flag(message, &[17, 12], 3)?,
    )
}

/// Decode summary fields, marking unreadable summaries cut off (`history._summary_facts`).
pub fn summary_facts(kind: &str, blob: Option<&[u8]>) -> SummaryFacts {
    fn read(blob: &[u8]) -> Option<SummaryFacts> {
        let msg = decode(blob, 0)?;
        let cut_off = [msg.integer(23).ok()?, msg.integer(25).ok()?]
            .into_iter()
            .flatten()
            .any(|n| n != 0);
        Some(SummaryFacts {
            kept_out_of_sight: hidden(&msg),
            cut_off,
            summary_status: msg.integer(5).ok()?,
            summary_not_fully_idle: msg.integer(21).ok()?,
            termination_reason: msg.integer(28).ok()?,
            background_task_count: msg.integer(29).ok()?,
            has_running_subagents: msg.integer(30).ok()?,
            summary_last_modified_at: timestamp(&msg, 3),
            summary_unreadable: false,
        })
    }
    if kind == "null" {
        return SummaryFacts::default();
    }
    if kind == "blob"
        && let Some(facts) = blob.and_then(read)
    {
        return facts;
    }
    SummaryFacts {
        cut_off: true,
        summary_unreadable: true,
        ..SummaryFacts::default()
    }
}

/// Refuse a conversation whose turn is not fully idle or did not end in error (`history.stop_refusal`).
pub fn stop_refusal(not_fully_idle: bool, summary: &SummaryFacts) -> Option<Reason> {
    if not_fully_idle || summary.summary_not_fully_idle.is_some_and(|n| n != 0) {
        Some(Reason::NotFullyIdle)
    } else if summary.background_task_count.is_some_and(|n| n != 0) {
        Some(Reason::BackgroundTasks)
    } else if summary.termination_reason != Some(1) {
        Some(Reason::TerminationNotError)
    } else {
        None
    }
}

/// Match the newest user step, including the app's measured -1 sentinel for step zero (`history.names_user_step`).
pub fn names_user_step(last: &Value, user: &Value) -> Option<bool> {
    let last = last.as_i64()?;
    let user = user.as_i64()?;
    Some(last == user || last == -1 && user == 0)
}

/// Timestamps from CortexStepMetadata (`history._step_times`).
#[derive(Debug, Default, PartialEq)]
pub struct StepTimes {
    pub created_at: Option<f64>,
    pub started_at: Option<f64>,
    pub completed_at: Option<f64>,
}
impl StepTimes {
    /// Time the error step ended; Check 4's instant steps carried only created_at (`history._error_step`).
    pub fn stop_epoch(&self) -> Option<f64> {
        self.completed_at.or(self.created_at)
    }
}

/// Prefer the metadata column, falling back to the embedded metadata only when unreadable (`history._step_times`).
pub fn step_times(metadata: Option<&[u8]>, payload: Option<&[u8]>) -> StepTimes {
    let meta = metadata.and_then(|m| decode(m, 0)).or_else(|| {
        let step = decode(payload?, 0)?;
        step.child(step.bytes(5).ok()??).ok()
    });
    let Some(meta) = meta else {
        return StepTimes::default();
    };
    StepTimes {
        created_at: timestamp(&meta, 1),
        started_at: timestamp(&meta, 32),
        completed_at: timestamp(&meta, 8),
    }
}

/// A recorded step index and native type (`history.read_error_steps_with_latest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub index: u64,
    pub step_type: u64,
}
/// Error step and its initiating user step, with the newest turn index (`history.read_error_steps_with_latest`).
#[derive(Debug, PartialEq, Eq)]
pub struct StepOccurrence {
    pub error_index: u64,
    pub user_index: Option<u64>,
    pub latest_turn_index: Option<u64>,
}
/// Whether a complete step snapshot names an error, no error, or cannot establish chronology.
#[derive(Debug, PartialEq, Eq)]
pub enum LatestError {
    Found(StepOccurrence),
    NoError,
    Unknown,
}

/// Select the latest error from a complete snapshot; duplicate indices leave chronology unknown (`read_error_steps_with_latest`).
pub fn latest_error(rows: &[Step]) -> LatestError {
    if rows.len() > 1_000_000 {
        return LatestError::Unknown;
    }
    let mut seen = std::collections::BTreeSet::new();
    if !rows.iter().all(|r| seen.insert(r.index)) {
        return LatestError::Unknown;
    }
    let Some(error_index) = rows
        .iter()
        .filter(|r| r.step_type == 17)
        .map(|r| r.index)
        .max()
    else {
        return LatestError::NoError;
    };
    let user_index = rows
        .iter()
        .filter(|r| r.step_type == 14 && r.index < error_index)
        .map(|r| r.index)
        .max();
    let latest_turn_index = rows
        .iter()
        .filter(|r| matches!(r.step_type, 14 | 15 | 17))
        .map(|r| r.index)
        .max();
    LatestError::Found(StepOccurrence {
        error_index,
        user_index,
        latest_turn_index,
    })
}

/// Identity time belongs to the initiating user message; stop time belongs to the failed step (`domain.errors.identify`).
#[derive(Debug, PartialEq)]
pub struct OccurrenceTimes {
    pub identity_at: Option<f64>,
    pub stopped_at: Option<f64>,
}

/// Keep the stable user timestamp and independently observed error completion separate
/// (`domain.errors.identify`, `passed.stop_time`). Missing or impossible completion is unknown.
pub fn occurrence_times(user_at: Option<f64>, error: &StepTimes, now: f64) -> OccurrenceTimes {
    let identity_at = user_at.filter(|t| (946_684_800.0..=4_102_444_800.0).contains(t));
    let stopped_at = identity_at.and_then(|user| {
        error.stop_epoch().filter(|stop| {
            now.is_finite()
                && (946_684_800.0..=4_102_444_800.0).contains(stop)
                && user <= *stop
                && *stop <= now + 300.0
        })
    });
    OccurrenceTimes {
        identity_at,
        stopped_at,
    }
}
