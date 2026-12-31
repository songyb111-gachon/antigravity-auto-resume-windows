//! Many conversations at once: what a scan brings, what it passes over, and what a look back shows
//! (`source.latest_failures`, `passed.passed_over`, `passed.unknown_errors`).
use super::{Judged, Record, Skip, Why};
use crate::{
    delivery::Transcript,
    errors::Category,
    listing::{Row, epoch},
    step_id::step_turn_id,
};
use std::{cmp::Ordering, collections::BTreeSet};

/// Whether a scan for failures reads this conversation at all (`latest_failures`). `answered_elsewhere` is whether the
/// edition's second engine answers for it.
pub fn is_scanned(row: &Row, answered_elsewhere: bool) -> bool {
    row.killed != Some(true) && !answered_elsewhere
}
/// Whether a stop falls into the scan's window (`latest_failures`).
pub fn is_brought(record: &Record, since: Option<f64>) -> bool {
    since.is_none_or(|since| record.completed_at >= since)
}

/// The conversations to look at, newest first, and how many more there are (`passed_over`). One whose time cannot be
/// read is looked at, and stands last. `None` for a window that is none.
pub fn choose(
    rows: &[&Row],
    since: f64,
    before: f64,
    newest: Option<usize>,
) -> Option<(Vec<usize>, usize)> {
    if !epoch(since) || !epoch(before) {
        return None;
    }
    let mut recent: Vec<(Option<f64>, usize)> = rows
        .iter()
        .enumerate()
        .map(|(at, row)| (row.listed_at(), at))
        .filter(|(modified, _)| modified.is_none_or(|at| at >= before))
        .collect();
    let mut more = 0;
    if let Some(limit) = newest {
        recent.sort_by(|a, b| {
            let (a, b) = (a.0.unwrap_or(0.0), b.0.unwrap_or(0.0));
            b.partial_cmp(&a).unwrap_or(Ordering::Equal)
        });
        more = recent.len().saturating_sub(limit);
        recent.truncate(limit);
    }
    Some((recent.into_iter().map(|(_, at)| at).collect(), more))
}

/// How the last turn of a conversation stands (`passed._map_turn_status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Completed,
    Failed,
    /// Also for a word nobody knows: never called done.
    InProgress,
}
impl Status {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::InProgress => "inProgress",
        }
    }
    pub(super) fn read(raw: Option<&str>) -> Self {
        match raw {
            Some("DONE") => Self::Completed,
            Some("ERROR") => Self::Failed,
            _ => Self::InProgress,
        }
    }
}
/// The newest message or answer of a conversation (`passed._latest_non_error_turn`).
#[derive(Debug, Clone, PartialEq)]
pub struct LastTurn {
    pub turn_id: String,
    pub step_index: u64,
    pub status: Status,
    pub completed_at: Option<f64>,
}
/// Find it. `None` for a conversation without a transcript or a turn.
pub fn last_turn(conversation: &str, parsed: Option<&Transcript>) -> Option<LastTurn> {
    let (step_index, turn) = parsed?
        .turns
        .iter()
        .filter_map(|turn| Some((turn.step_index?, turn)))
        // The first of equal ones, as Python's `max`.
        .reduce(|best, next| if next.0 > best.0 { next } else { best })?;
    Some(LastTurn {
        turn_id: step_turn_id(conversation, step_index)?,
        step_index,
        status: Status::read(turn.status.as_deref()),
        completed_at: turn.created_at_epoch,
    })
}

/// One conversation that was looked at. `None` stands for one that could not be read.
#[derive(Debug)]
pub struct Inspected {
    pub conversation: String,
    pub errors: Vec<Judged>,
    pub last_turn: Option<LastTurn>,
}
/// One line of the skipped list, or of a look back.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub conversation: String,
    pub turn_id: String,
    pub status: Status,
    pub category: Option<Category>,
    pub completed_at: Option<f64>,
    /// Why it was passed over. `None` for one that was brought, or did not fail.
    pub why: Option<Why>,
}
/// What `passed_over` answers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passed {
    /// The stops inside the window that are still their conversation's latest.
    pub seen: usize,
    pub lines: Vec<Line>,
    /// Conversations that could not be read, or for which no time was left.
    pub unchecked: usize,
}
/// Where a list of passed turns begins and what it leaves out.
#[derive(Debug, Clone, Copy)]
pub struct Window<'a> {
    pub since: f64,
    /// Before this, nothing is shown at all.
    pub before: f64,
    /// A look back: each conversation's latest turn, whatever became of it.
    pub every_status: bool,
    /// Turns that were told of already.
    pub known: &'a BTreeSet<String>,
}
/// Put the list together (`passed.passed_over`).
pub fn passed_over(all: &[Option<Inspected>], window: &Window<'_>) -> Passed {
    let mut out = Passed::default();
    for one in all {
        let Some(one) = one else {
            out.unchecked += 1;
            continue;
        };
        for error in &one.errors {
            out.add(one, error, window);
        }
        let failed_last = one.errors.iter().any(|error| !error.later);
        if let (true, false, Some(last)) = (window.every_status, failed_last, &one.last_turn) {
            let at = last.completed_at.filter(|at| epoch(*at));
            if at.is_none_or(|at| at >= window.before) && !window.known.contains(&last.turn_id) {
                out.lines.push(Line {
                    conversation: one.conversation.clone(),
                    turn_id: last.turn_id.clone(),
                    status: last.status,
                    category: None,
                    completed_at: at,
                    why: None,
                });
            }
        }
    }
    out
}
impl Passed {
    fn add(&mut self, one: &Inspected, error: &Judged, window: &Window<'_>) {
        let at = error.completed_at.filter(|at| epoch(*at));
        if at.is_some_and(|at| at < window.before) {
            return;
        }
        let inside = at.is_some_and(|at| at >= window.since);
        self.seen += usize::from(inside && !error.later);
        if (window.every_status && error.later) || window.known.contains(&error.turn_id) {
            return;
        }
        let why = if error.later {
            Some(Skip::NewerTurn.into())
        } else if at.is_some() && !inside {
            Some(Skip::BeforeWindow.into())
        } else {
            error.verdict.as_ref().err().cloned()
        };
        if why.is_some() || window.every_status {
            self.lines.push(Line {
                conversation: one.conversation.clone(),
                turn_id: error.turn_id.clone(),
                status: Status::Failed,
                category: error.category,
                completed_at: at,
                why,
            });
        }
    }
}

/// The error codes nobody knows, from the latest turns since `since` (`passed.unknown_errors`), with their times.
/// Subagents and killed conversations are left out, and so is one not changed since then.
pub fn unknown_errors(all: &[(&Row, Option<&Inspected>)], since: f64) -> Vec<(f64, String)> {
    if !epoch(since) {
        return Vec::new();
    }
    all.iter()
        .filter(|(row, _)| {
            row.killed != Some(true)
                && !row.is_subagent()
                && row.listed_at().is_none_or(|at| at >= since)
        })
        .filter_map(|(_, inspected)| *inspected)
        .flat_map(|one| &one.errors)
        .filter(|error| !error.later)
        .filter_map(|error| {
            let at = error.completed_at.filter(|at| epoch(*at) && *at >= since)?;
            Some((at, error.unknown_code.clone()?))
        })
        .collect()
}
