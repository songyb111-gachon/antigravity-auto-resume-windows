//! A task follows the person's input, even when a recovery names the error instead.
use crate::{
    delivery::{Transcript, TurnType},
    errors::{Category, Pool, error_shape},
    listing::{Row, projection_agrees},
    passed::{self, Around, ErrorStep, Skip},
    step_id::{is_uuid, step_turn_id},
    steps::is_idle_status,
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    Running,
    Completed,
    Failed,
    Interrupted,
    Unknown,
}
use End::*;

pub fn summary_is_running(row: &Row) -> bool {
    let s = &row.summary;
    is_idle_status(&row.status) == Some(false)
        || matches!(s.summary_status, Some(2..=4))
        || row.not_fully_idle == Some(true)
        || [
            s.summary_not_fully_idle,
            s.background_task_count,
            s.has_running_subagents,
        ]
        .into_iter()
        .flatten()
        .any(|n| n != 0)
}

/// Whether the list says that the conversation's work is over: every state it has is known, and none says otherwise.
pub fn summary_is_over(row: &Row) -> bool {
    let s = &row.summary;
    !summary_is_running(row)
        && is_idle_status(&row.status) == Some(true)
        && matches!(s.summary_status, None | Some(1))
        && !row.has_unknown_state()
        && !s.cut_off
        && !s.summary_unreadable
        && row.killed == Some(false)
}

fn next_user(parsed: &Transcript, index: u64) -> Option<u64> {
    parsed
        .users
        .iter()
        .filter_map(|u| u.step_index)
        .filter(|n| *n > index)
        .min()
}

pub fn turn_status(row: &Row, parsed: &Transcript, index: u64) -> End {
    let s = &row.summary;
    if !parsed.complete
        || s.summary_unreadable
        || parsed.users.last().and_then(|u| u.step_index) != Some(index)
    {
        return Unknown;
    }
    if summary_is_running(row) {
        return Running;
    }
    if !summary_is_over(row) {
        return Unknown;
    }
    let mut errors = parsed
        .errors
        .iter()
        .filter_map(|e| e.step_index)
        .filter(|n| *n >= index);
    let last = parsed
        .turns
        .iter()
        .rev()
        .find(|t| t.step_index.is_some_and(|n| n >= index));
    match s.termination_reason {
        Some(2) => Interrupted,
        Some(1) if errors.next().is_some() => Failed,
        Some(4)
            if last.is_some_and(|t| {
                t.kind == TurnType::PlannerResponse
                    && t.status.as_deref() == Some("DONE")
                    && errors.all(|e| Some(e) < t.step_index)
            }) =>
        {
            Completed
        }
        _ => Unknown,
    }
}

pub fn at_capacity(newest: Option<&ErrorStep<'_>>, ordinal: u64) -> bool {
    newest.is_some_and(|e| {
        e.step_index == ordinal && error_shape(e.payload, true).capacity_reason.is_some()
    })
}

#[derive(Debug)]
pub struct Latest {
    pub turn_id: String,
    pub ordinal: u64,
    pub user_ordinal: Option<u64>,
    pub status: End,
    pub turn_status: End,
    pub category: Option<Category>,
    pub at: Option<f64>,
    pub admissible: bool,
    pub identity_at: Option<f64>,
    pub blocked_pool: Option<Pool>,
    pub retry_after: Option<u64>,
    pub reset_at: Option<f64>,
}

/// Keep the ordinary failure distinct from one only an advanced rule could take up.
pub struct Turns {
    row: Box<Row>,
    parsed: Transcript,
    failure: Option<Latest>,
}

impl Turns {
    pub fn read(
        row: Box<Row>,
        parsed: Transcript,
        error: Option<&ErrorStep<'_>>,
        newest: Option<u64>,
        now: f64,
    ) -> Option<Self> {
        if row.is_subagent()
            || row.summary.summary_unreadable
            || row.has_unknown_state()
            || !projection_agrees(Some(&row), Some(&parsed))
        {
            return None;
        }
        // A newer database turn may still be missing from both other files.
        if newest > parsed.last_step_index
            && (newest != error.map(|e| e.step_index) || row.summary.termination_reason == Some(4))
        {
            return None;
        }
        let mut failure = None;
        if let Some(step) = error {
            let judged = passed::judge(
                step,
                &Around {
                    conversation: &row.conversation,
                    transcript: Some(&parsed),
                    summary: Some(&row),
                    latest_turn_step: newest,
                    allow_subagent: false,
                    now,
                },
            )?;
            if matches!(&judged.verdict, Err(why) if why.skip == Skip::ProjectionStale) {
                return None;
            }
            let admissible = passed::told(&judged, &[], true).is_some();
            if judged.verdict.is_ok() || admissible {
                let classified = judged.verdict.as_ref().ok().map(|r| &r.classified);
                failure = Some(Latest {
                    identity_at: judged.identity_at,
                    blocked_pool: Some(
                        classified.map_or(parsed.conversation_pool, |c| c.blocked_pool),
                    ),
                    retry_after: classified.and_then(|c| c.retry_after),
                    reset_at: classified.and_then(|c| c.reset_at),
                    turn_id: judged.turn_id,
                    ordinal: step.step_index,
                    user_ordinal: step.user_index,
                    status: Failed,
                    turn_status: Failed,
                    category: judged.category,
                    at: judged.completed_at,
                    admissible,
                });
            }
        }
        Some(Self {
            row,
            parsed,
            failure,
        })
    }

    fn id(&self, index: u64) -> Option<String> {
        step_turn_id(&self.row.conversation, index)
    }

    pub fn latest(&self) -> Option<Latest> {
        let n = self.parsed.users.last()?.step_index?;
        let status = turn_status(&self.row, &self.parsed, n);
        Some(Latest {
            turn_id: self.id(n)?,
            ordinal: n,
            user_ordinal: Some(n),
            status,
            turn_status: status,
            category: None,
            at: self.parsed.users.last()?.created_at_epoch,
            admissible: false,
            identity_at: None,
            blocked_pool: None,
            retry_after: None,
            reset_at: None,
        })
    }

    pub fn model(&self) -> Option<&str> {
        self.parsed.conversation_model.as_deref()
    }

    pub fn latest_taken_up(&self) -> Option<Latest> {
        if self.row.killed != Some(false) {
            return None;
        }
        if let Some(f) = &self.failure {
            return Some(Latest {
                turn_id: f.turn_id.clone(),
                ..*f
            });
        }
        let last = self.parsed.turns.last()?;
        let n = last.step_index?;
        let user = self.parsed.users.last().and_then(|u| u.step_index);
        Some(Latest {
            turn_id: self.id(n)?,
            ordinal: n,
            user_ordinal: user.or(Some(n)),
            status: match last.status.as_deref() {
                Some("DONE") => Completed,
                Some("ERROR") => Failed,
                _ => Running,
            },
            turn_status: user.map_or(Unknown, |u| turn_status(&self.row, &self.parsed, u)),
            category: None,
            at: last.created_at_epoch,
            admissible: false,
            identity_at: None,
            blocked_pool: None,
            retry_after: None,
            reset_at: None,
        })
    }

    fn index(&self, turn: &str) -> Option<u64> {
        self.parsed
            .users
            .iter()
            .filter_map(|u| u.step_index)
            .find(|n| self.id(*n).as_deref() == Some(turn))
    }

    pub fn status(&self, turn: &str) -> End {
        self.index(turn)
            .map_or(Unknown, |n| turn_status(&self.row, &self.parsed, n))
    }

    pub fn error_turns(&self, turn: &str) -> Option<BTreeSet<String>> {
        let index = self.index(turn)?;
        let next = next_user(&self.parsed, index);
        self.parsed
            .errors
            .iter()
            .filter_map(|e| e.step_index)
            .filter(|n| *n >= index && next.is_none_or(|end| *n < end))
            .map(|n| self.id(n))
            .collect()
    }

    pub fn pending_failure(&self, turn: &str) -> bool {
        self.failure.as_ref().is_some_and(|f| {
            !f.admissible
                && f.category.is_some()
                && f.user_ordinal.and_then(|n| self.id(n)).as_deref() == Some(turn)
        })
    }

    /// Only records of this conversation may supply a continuation.
    pub fn end_of(&self, first: &str, records: &[Interruption<'_>]) -> End {
        let mut turn = first;
        let mut parent = None;
        let mut seen = BTreeSet::new();
        let latest = self.latest();
        for _ in 0..12 {
            let Some(aliases) = self.error_turns(turn) else {
                return Unknown;
            };
            let newer = latest
                .as_ref()
                .map(|t| t.turn_id.as_str())
                .filter(|id| *id != turn && is_uuid(id));
            let own = records.iter().filter(|r| r.thread == self.row.conversation);
            let earliest = |a: &&Interruption<'_>, b: &&Interruption<'_>| {
                a.detected_at.total_cmp(&b.detected_at).then(a.id.cmp(b.id))
            };
            let record = own
                .clone()
                .filter(|r| r.turn == turn || aliases.contains(r.turn))
                .min_by(earliest)
                .or_else(|| {
                    own.filter(|r| parent.is_some() && r.parent == parent)
                        .min_by(earliest)
                });
            if let Some(r) = record {
                if !seen.insert(r.id) {
                    return Unknown;
                }
                match r.state {
                    "submission_unknown" | "outcome_unverified" => return Unknown,
                    "recovered" | "resumed" | "handed_over" | "recovery_turn_failed"
                        if matches!(r.state, "recovered" | "resumed")
                            || r.recovery.is_some_and(|id| !id.is_empty()) =>
                    {
                        let Some(next) = r.recovery.filter(|id| is_uuid(id)) else {
                            return Running;
                        };
                        turn = next;
                        parent = Some(r.id);
                        continue;
                    }
                    "superseded" | "superseded_by_user" => {
                        if let Some(next) = newer {
                            turn = next;
                            parent = Some(r.id);
                            continue;
                        }
                    }
                    "cancelled"
                    | "failed"
                    | "terminal_failure"
                    | "retry_budget_exhausted"
                    | "no_progress_exhausted"
                    | "completed_no_progress"
                    | "handed_over"
                    | "recovery_turn_failed"
                    | "stopped_by_user" => {}
                    _ => return Running,
                }
            }
            match self.status(turn) {
                Unknown => {
                    let Some(next) = newer else { return Unknown };
                    turn = next;
                    parent = None;
                }
                Completed if record.is_some() => return Failed,
                Failed if record.is_none() && self.pending_failure(turn) => return Running,
                end => return end,
            }
        }
        Unknown
    }
}

pub struct Interruption<'a> {
    pub thread: &'a str,
    pub turn: &'a str,
    pub parent: Option<&'a str>,
    pub detected_at: f64,
    pub id: &'a str,
    pub state: &'a str,
    pub recovery: Option<&'a str>,
}

pub fn judge(ends: &[End], failed: bool, interrupted: bool) -> &'static str {
    if ends.is_empty() || ends.contains(&Unknown) {
        "unknown"
    } else if ends.contains(&Running) {
        "running"
    } else if ends
        .iter()
        .all(|e| *e == Completed || (failed && *e == Failed) || (interrupted && *e == Interrupted))
    {
        "met"
    } else {
        "not_met"
    }
}
