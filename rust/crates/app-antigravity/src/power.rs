//! Power after selected tasks. A missing fact cannot establish that the tasks are done.
pub use crate::turns::{End, judge};
use crate::{json_input, step_id::is_uuid, switching::is_waiting_state, turns::Interruption};
use serde_json::Value;
use std::collections::BTreeSet;

pub const FORMAT: &str = "antigravity-auto-resume/power-tasks/1";
pub const FILE_LIMIT: usize = 16 * 1024;
pub const MOST: usize = 16;
pub const STEPS: usize = 12;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub thread_id: String,
    pub turn_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub nonce: String,
    pub armed_at: f64,
    pub failed: bool,
    pub interrupted: bool,
    pub tasks: Vec<Task>,
}

pub fn nonce_valid(nonce: &str) -> bool {
    nonce.len() == 16
        && nonce
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

pub fn valid(document: &Document) -> bool {
    nonce_valid(&document.nonce)
        && document.armed_at.is_finite()
        && (1..=MOST).contains(&document.tasks.len())
        && document
            .tasks
            .iter()
            .all(|t| is_uuid(&t.thread_id) && is_uuid(&t.turn_id))
        && document
            .tasks
            .iter()
            .map(|t| t.thread_id.to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
            .len()
            == document.tasks.len()
}

/// Read a bounded document already supplied by the IO layer, with exactly the original schema.
pub fn document(raw: &[u8]) -> Option<Document> {
    if raw.len() > FILE_LIMIT {
        return None;
    }
    let value = json_input::parse_unique(raw, 8)?;
    decode(&value)
}

pub fn decode(value: &Value) -> Option<Document> {
    if value.as_object()?.len() != 6 || value["format"] != FORMAT {
        return None;
    }
    let tasks = value["tasks"].as_array()?;
    if !(1..=MOST).contains(&tasks.len()) {
        return None;
    }
    let tasks: Option<Vec<_>> = tasks
        .iter()
        .map(|t| {
            if t.as_object()?.len() != 2 {
                return None;
            }
            Some(Task {
                thread_id: t["thread_id"].as_str()?.to_owned(),
                turn_id: t["turn_id"].as_str()?.to_owned(),
            })
        })
        .collect();
    let doc = Document {
        nonce: value["nonce"].as_str()?.to_owned(),
        armed_at: value["armed_at"].as_f64()?,
        failed: value["failed"].as_bool()?,
        interrupted: value["interrupted"].as_bool()?,
        tasks: tasks?,
    };
    valid(&doc).then_some(doc)
}

/// The complete, content-free transcript projection for one conversation. `turns::Turns` implements this
/// from the already-validated summary and transcript; the comparison fixtures use invented turn rows.
pub trait TaskTurns {
    fn ordinal(&self, turn: &str) -> Option<u64>;
    fn status(&self, turn: &str) -> End;
    fn error_turns(&self, turn: &str) -> Option<BTreeSet<String>>;
    fn latest(&self) -> Option<(String, u64)>;
    fn pending_failure(&self, turn: &str) -> Option<bool>;
}

/// A different id alone cannot show that the newer step belongs after this selected task.
pub fn newer<'a>(turn: &str, ordinal: u64, latest: Option<&'a (String, u64)>) -> Option<&'a str> {
    latest
        .filter(|(id, n)| *n > ordinal && id != turn && is_uuid(id))
        .map(|(id, _)| id.as_str())
}

/// The existing `Turns::end_of` entry point calls this same chain walker. Only rows of the selected conversation count.
pub fn end_of(
    thread: &str,
    first: &str,
    records: &[Interruption<'_>],
    turns: &dyn TaskTurns,
) -> End {
    use End::*;
    if !is_uuid(thread) || !is_uuid(first) {
        return Unknown;
    }
    let mut turn = first;
    let mut parent = None;
    let mut seen = BTreeSet::new();
    let latest = turns.latest();
    for _ in 0..STEPS {
        let Some(ordinal) = turns.ordinal(turn) else {
            return Unknown;
        };
        let Some(aliases) = turns.error_turns(turn) else {
            return Unknown;
        };
        let following = newer(turn, ordinal, latest.as_ref());
        let own = records.iter().filter(|r| r.thread == thread);
        let earliest = |a: &&Interruption<'_>, b: &&Interruption<'_>| {
            a.detected_at.total_cmp(&b.detected_at).then(a.id.cmp(b.id))
        };
        let direct = own
            .clone()
            .filter(|r| r.turn == turn || aliases.contains(r.turn));
        if direct
            .clone()
            .any(|r| !r.detected_at.is_finite() || r.id.is_empty())
        {
            return Unknown;
        }
        let record = if let Some(r) = direct.min_by(earliest) {
            Some(r)
        } else {
            let children = own.filter(|r| parent.is_some() && r.parent == parent);
            if children
                .clone()
                .any(|r| !r.detected_at.is_finite() || r.id.is_empty())
            {
                return Unknown;
            }
            children.min_by(earliest)
        };
        if let Some(r) = record {
            if !r.detected_at.is_finite() || r.id.is_empty() || !seen.insert(r.id) {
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
                    if !turns.ordinal(next).is_some_and(|n| n > ordinal) {
                        return Unknown;
                    }
                    turn = next;
                    parent = Some(r.id);
                    continue;
                }
                "superseded" | "superseded_by_user" => {
                    if let Some(next) = following {
                        turn = next;
                        parent = Some(r.id);
                        continue;
                    }
                    return Unknown;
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
                state
                    if is_waiting_state(state)
                        || matches!(
                            state,
                            "submitting"
                                | "queued"
                                | "withdrawn_unconfirmed"
                                | "turn_started"
                                | "turn_completed"
                        ) =>
                {
                    return Running;
                }
                _ => return Unknown,
            }
        }
        match turns.status(turn) {
            Unknown => {
                let Some(next) = following else {
                    return Unknown;
                };
                turn = next;
                parent = None;
            }
            Completed if record.is_some() => return Failed,
            Failed if record.is_none() => {
                return match turns.pending_failure(turn) {
                    Some(true) => Running,
                    Some(false) => Failed,
                    None => Unknown,
                };
            }
            end => return end,
        }
    }
    Unknown
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Work {
    Reset {
        ready: Option<bool>,
    },
    WrapUp {
        has_record: Option<bool>,
    },
    Chat,
    Queue {
        held: Option<bool>,
        due_at: Option<f64>,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Pending<'a> {
    pub thread: &'a str,
    pub armed: Option<bool>,
    pub work: Work,
}

/// A due pending message has more work to do. A future queued message does not hold power.
pub fn queued(pending: Option<&[Pending<'_>]>, thread: Option<&str>, now: f64) -> Option<bool> {
    let mut unknown = false;
    for p in pending?
        .iter()
        .filter(|p| thread.is_none_or(|thread| thread == p.thread))
    {
        if p.armed == Some(false) {
            continue;
        }
        let due = match p.work {
            Work::Reset { ready } => ready,
            Work::WrapUp { has_record } => has_record,
            Work::Chat => Some(true),
            Work::Queue {
                held: Some(true), ..
            } => Some(false),
            Work::Queue {
                due_at: Some(at), ..
            } if at.is_finite() && now.is_finite() && at > now => Some(false),
            Work::Queue {
                held: Some(false),
                due_at,
            } => match due_at {
                None => Some(true),
                Some(at) if at.is_finite() && now.is_finite() => Some(at <= now),
                _ => None,
            },
            Work::Queue { held: None, .. } => None,
        };
        match (p.armed, due) {
            (Some(true), Some(true)) => return Some(true),
            (_, Some(false)) => {}
            _ => unknown = true,
        }
    }
    if unknown { None } else { Some(false) }
}

pub struct TaskView<'a> {
    pub thread: &'a str,
    pub turns: Option<&'a dyn TaskTurns>,
}

/// A fault in one conversation leaves that one unknown, while the others are still judged.
pub fn stand(
    doc: &Document,
    records: Option<&[Interruption<'_>]>,
    views: &[TaskView<'_>],
    pending: Option<&[Pending<'_>]>,
    now: f64,
) -> Vec<End> {
    doc.tasks
        .iter()
        .map(|task| {
            let Some(records) = records else {
                return End::Unknown;
            };
            match queued(pending, Some(&task.thread_id), now) {
                Some(true) => return End::Running,
                None => return End::Unknown,
                Some(false) => {}
            }
            let mut matching = views.iter().filter(|v| v.thread == task.thread_id);
            let Some(turns) = matching.next().and_then(|v| v.turns) else {
                return End::Unknown;
            };
            if matching.next().is_some() {
                return End::Unknown;
            }
            end_of(&task.thread_id, &task.turn_id, records, turns)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Power<'a> {
    pub tasks: &'static str,
    pub threads: Vec<&'a str>,
}

/// The exact current arming's nonce must match. Even when all selected tasks are met, other due messages hold power.
pub fn power<'a>(
    nonce: Option<&str>,
    doc: Option<&'a Document>,
    records: Option<&[Interruption<'_>]>,
    views: &[TaskView<'_>],
    pending: Option<&[Pending<'_>]>,
    now: f64,
) -> Power<'a> {
    let Some(doc) = doc.filter(|doc| valid(doc) && nonce == Some(doc.nonce.as_str())) else {
        return Power {
            tasks: "unknown",
            threads: vec![],
        };
    };
    if !now.is_finite() {
        return Power {
            tasks: "unknown",
            threads: doc
                .tasks
                .iter()
                .map(|task| task.thread_id.as_str())
                .collect(),
        };
    }
    let mut tasks = judge(
        &stand(doc, records, views, pending, now),
        doc.failed,
        doc.interrupted,
    );
    if tasks == "met" {
        tasks = match queued(pending, None, now) {
            Some(true) => "running",
            Some(false) => "met",
            None => "unknown",
        };
    }
    Power {
        tasks,
        threads: doc
            .tasks
            .iter()
            .map(|task| task.thread_id.as_str())
            .collect(),
    }
}
