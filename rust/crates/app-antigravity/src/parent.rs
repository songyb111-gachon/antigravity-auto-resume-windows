//! The parent of a subagent's conversation that stopped, and whether it can be told now (the reading half of
//! `engine/subagent.py` of v0.6.26's advanced edition). Nothing is ever sent to a subagent itself.
use crate::{listing::Row, listing::is_running, step_id::is_uuid, turns::summary_is_running};

/// Whose child a conversation is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parent {
    /// It is nobody's.
    Absent,
    /// It is not listed once, or its row does not say clearly.
    Unknown,
    Found {
        id: String,
        telling: Telling,
    },
}
/// Whether a parent can be told now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Telling {
    Now,
    No(Obstacle),
    /// Nobody can say that this does not stand in the way.
    Unknown(Obstacle),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Obstacle {
    NotListed,
    /// It is a subagent's itself, or the app keeps it out of the person's sight.
    NotAPersons,
    AtWork,
    /// A child of it is at work, or the one that stopped went on.
    ChildAtWork,
}

/// The parent of `child`. `rows` are the list's, subagents included and of one moment; `whole` is whether they are all of
/// them, and none was damaged.
pub fn of(child: &str, rows: &[&Row], whole: bool, now: f64) -> Parent {
    let Some(row) = only(rows, child) else {
        return Parent::Unknown;
    };
    match &row.parent {
        None if row.nesting_depth == 0 && !row.column("nesting_depth").is_null() => Parent::Absent,
        Some(id) if row.nesting_depth > 0 && is_uuid(id) && id != child => Parent::Found {
            id: id.clone(),
            telling: telling(id, rows, whole, now),
        },
        // The parent's column and the depth do not tell the same.
        _ => Parent::Unknown,
    }
}
fn only<'a>(rows: &[&'a Row], id: &str) -> Option<&'a Row> {
    let mut found = rows.iter().filter(|row| row.conversation == id);
    found.next().filter(|_| found.next().is_none()).copied()
}

/// What stands in the way for certain comes first, then what may.
fn telling(id: &str, rows: &[&Row], whole: bool, now: f64) -> Telling {
    use Obstacle::*;
    let Some(parent) = only(rows, id) else {
        let absent = whole && !rows.iter().any(|row| row.conversation == id);
        return if absent {
            Telling::No(NotListed)
        } else {
            Telling::Unknown(NotListed)
        };
    };
    let children = || rows.iter().filter(|row| row.parent.as_deref() == Some(id));
    if parent.is_subagent() || parent.summary.kept_out_of_sight == Some(true) {
        Telling::No(NotAPersons)
    } else if children().any(|row| summary_is_running(row)) {
        Telling::No(ChildAtWork)
    } else if summary_is_running(parent) {
        Telling::No(AtWork)
    } else if parent.summary.kept_out_of_sight.is_none() {
        Telling::Unknown(NotAPersons)
    } else if !parent.is_idle() {
        Telling::Unknown(AtWork)
    } else if !whole || !children().all(|row| is_at_rest(row, now)) {
        Telling::Unknown(ChildAtWork)
    } else {
        Telling::Now
    }
}
/// Whether a subagent's conversation is known to be at rest. `is_fully_idle` never says so of one.
fn is_at_rest(row: &Row, now: f64) -> bool {
    // The app goes on by itself with one that a restart cut off, so a start of Windows ends nothing here.
    const NEVER: f64 = 0.0;
    !row.has_unknown_state()
        && row.killed == Some(false)
        && !row.summary.cut_off
        && !is_running(row, now, NEVER)
}
