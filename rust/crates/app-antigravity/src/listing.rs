//! Which conversations a summaries database shows, what they are called, and which are at work
//! (`history.list_conversations`, `history.conversation_is_idle`, and the row rules of `source.py`).
//!
//! The rows here, and the steps of `steps` and `passed`, come from databases that Antigravity is writing to. The caller
//! reads them over an ordinary read-only connection (`mode=ro`, as `history._open_readonly`), never with `immutable`,
//! and never from a copy of the `.db` file alone. The newest rows stand in the write-ahead log beside it, and such a
//! read leaves the log out without an error. No rule here can notice the old picture: a turn that runs now looks idle,
//! and a message the person wrote after the stop is missing, so that a send would go into it.
use crate::{
    cli,
    delivery::{Transcript, parse_iso_epoch},
    folder,
    step_id::{is_uuid, step_turn_id},
    steps::{StepTimes, SummaryFacts, is_idle_status, names_user_step},
    text,
};
use serde_json::Value;

/// How long after a start an idle row without a reason can still be the app about to go on by itself
/// (`source._STARTUP_IDLE_WINDOW_SECONDS`).
pub const STARTUP_IDLE_WINDOW: f64 = 120.0;
/// A turn begun this much before the app's start may still be this run's (`source._STALL_START_SKEW_SECONDS`).
pub const STALL_START_SKEW: f64 = 5.0;
/// How long after a turn Windows must have started to have ended it (`states.BOOT_MARGIN`).
pub const BOOT_MARGIN: f64 = 5.0;

/// A turn record's time: 2000 to 2100 (`domain.errors.epoch`).
pub(crate) fn epoch(value: f64) -> bool {
    (946_684_800.0..=4_102_444_800.0).contains(&value)
}
/// A time the store keeps: 1970 to 9999 (`states.EPOCH_STORE`).
fn stored_epoch(value: f64) -> bool {
    (0.0..=253_402_300_799.0).contains(&value)
}
/// Whether Windows started after something began, so that it cannot be going on (`states.ended_by_boot`).
pub fn ended_by_boot(started: f64, booted: f64) -> bool {
    stored_epoch(started) && stored_epoch(booted) && booted > started + BOOT_MARGIN
}
/// `bool(value)` of a database column.
fn truth(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The same where a column without a value is not known.
fn flag(value: &Value) -> Option<bool> {
    (!value.is_null()).then(|| truth(value))
}

/// One conversation of the summaries database (`history.list_conversations`).
#[derive(Debug)]
pub struct Row {
    pub conversation: String,
    pub parent: Option<String>,
    pub nesting_depth: i64,
    pub status: Value,
    pub step_count: Option<i64>,
    /// The newest user step the app knows of; -1 is step 0 (`steps::names_user_step`).
    pub last_user_step: Value,
    /// `None` for a column without a value: the reference's list reads that as no, and its idle look as not idle.
    /// Nobody knows it, so nothing is built on it (`has_unknown_state`).
    pub not_fully_idle: Option<bool>,
    pub killed: Option<bool>,
    pub summary: SummaryFacts,
    columns: Value,
}
/// What the rows of a database came to.
#[derive(Debug)]
pub enum Read {
    Row(Box<Row>),
    /// Its ID is none, or it is a subagent's and those were not asked for.
    LeftOut,
    /// Its nesting depth is no number. The reference then reads none of the rows.
    Damaged,
}
impl Row {
    /// Read one row: its columns by name, and what `steps::summary_facts` made of `raw_summary`.
    pub fn read(columns: Value, summary: SummaryFacts, include_subagents: bool) -> Read {
        let Some(conversation) = columns["conversation_id"].as_str().filter(|id| is_uuid(id))
        else {
            return Read::LeftOut;
        };
        let depth = &columns["nesting_depth"];
        let nesting_depth = match depth {
            Value::Null => 0,
            Value::Number(n) => match n.as_i64() {
                Some(n) => n,
                None => return Read::Damaged,
            },
            _ => return Read::Damaged,
        };
        let parent = &columns["parent_conversation_id"];
        if !include_subagents && (truth(parent) || nesting_depth != 0) {
            return Read::LeftOut;
        }
        Read::Row(Box::new(Self {
            conversation: conversation.to_owned(),
            // A parent that is no text still makes it a subagent.
            parent: truth(parent).then(|| parent.as_str().unwrap_or_default().to_owned()),
            nesting_depth,
            status: columns["status"].clone(),
            step_count: columns["step_count"].as_i64(),
            last_user_step: columns["last_user_input_step_index"].clone(),
            not_fully_idle: flag(&columns["not_fully_idle"]),
            killed: flag(&columns["killed"]),
            summary,
            columns,
        }))
    }
    /// A column that is only shown or passed on: `title`, `workspace_uris`, `source`, `app_data_dir` and the like.
    pub fn column(&self, name: &str) -> &Value {
        &self.columns[name]
    }
    /// Whether a column that decides about a send has no value. `is_fully_idle` calls such a row not idle, so a stop in
    /// it is not taken up either, and is looked at again.
    pub fn has_unknown_state(&self) -> bool {
        self.not_fully_idle.is_none()
            || self.killed.is_none()
            || self.column("nesting_depth").is_null()
    }
    /// Whether it is a subagent's (`passed._is_subagent`).
    pub fn is_subagent(&self) -> bool {
        self.parent.is_some() || self.nesting_depth != 0
    }
    /// Whether it is fully idle now, by this row alone ([`is_fully_idle`]).
    pub fn is_idle(&self) -> bool {
        is_fully_idle(&[(&self.columns, &self.summary)])
    }
    /// `last_modified_time` alone, by which the window of a look back is cut (`passed._modified_epoch`).
    pub fn listed_at(&self) -> Option<f64> {
        parse_iso_epoch(self.column("last_modified_time"))
    }
    /// The latest time the row gives for its own last change (`source._row_modified_epoch`).
    pub fn modified_at(&self) -> Option<f64> {
        [self.listed_at(), self.summary.summary_last_modified_at]
            .into_iter()
            .flatten()
            .filter(|at| epoch(*at))
            .reduce(f64::max)
    }
}

/// Whether a conversation is fully idle now (`history.conversation_is_idle`). `rows` are the database's rows of exactly
/// this ID, two at most, with their summaries.
pub fn is_fully_idle(rows: &[(&Value, &SummaryFacts)]) -> bool {
    let [(row, summary)] = rows else {
        return false;
    };
    let zero = |name: &str| matches!(&row[name], Value::Number(n) if n.as_f64() == Some(0.0));
    let parent = &row["parent_conversation_id"];
    row["conversation_id"].as_str().is_some_and(is_uuid)
        && row["status"].is_string()
        && is_idle_status(&row["status"]) == Some(true)
        && zero("not_fully_idle")
        && zero("killed")
        && zero("nesting_depth")
        && (parent.is_null() || parent.as_str() == Some(""))
        && !summary.cut_off
        && summary.summary_not_fully_idle.unwrap_or(0) == 0
        && summary.background_task_count.unwrap_or(0) == 0
}

/// What a conversation is called. Shown on this PC only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    pub name: Option<String>,
    pub project: Option<String>,
}
/// The labels of a desktop conversation (`AntigravitySource._labels`). One that is not listed has none.
pub fn labels(row: Option<&Row>) -> Labels {
    let Some(row) = row else {
        return Labels::default();
    };
    let project = folder::first(row.column("workspace_uris")).and_then(|path| {
        // `Path(".")` has no name.
        let path = Some(folder::tidy(&path)).filter(|path| path != ".")?;
        let after_drive = path
            .get(2..)
            .filter(|_| path.as_bytes().get(1) == Some(&b':'));
        let name = after_drive.unwrap_or(&path).rsplit('\\').next()?;
        text::label(&Value::from(name))
    });
    Labels {
        name: text::label(row.column("title")),
        project,
    }
}
/// The labels of a conversation of `agy`, which has a title only seldom (`CliSource._labels`).
pub fn cli_labels(row: Option<&Row>) -> Labels {
    let mut found = labels(row);
    if found.name.is_none() {
        found.name = row.map(|row| {
            found
                .project
                .clone()
                .unwrap_or_else(|| row.conversation.clone())
        });
    }
    found
}
/// Whether a desktop summary is of a conversation that `agy`'s engine answers for (`_counted_elsewhere`). The desktop
/// lists each of them, without a history until it is opened there. `there` is whether the desktop has its transcript.
pub fn is_counted_elsewhere(row: &Row, cli_engine: bool, there: bool) -> bool {
    cli_engine && !there && row.column("source").as_str() == Some("CORTEX_TRAJECTORY_SOURCE_CLI")
}
/// Whether a row of `agy`'s own database is shown (`CliSource.conversations`). `whole` is whether its database and its
/// transcript are both there, reached without a link.
pub fn is_shown_for_cli(row: &Row, whole: bool) -> bool {
    whole && cli::store::is_own_row(&row.columns)
}

/// Whether the summary and the transcript tell of the same user message (`_projection_agrees`). A summary that is ahead
/// can hide a later message just as one behind can.
pub fn projection_agrees(row: Option<&Row>, parsed: Option<&Transcript>) -> bool {
    let (Some(row), Some(parsed)) = (row, parsed.filter(|p| p.complete)) else {
        return false;
    };
    let user = match parsed.users.last() {
        Some(user) => user
            .step_index
            .and_then(|step| names_user_step(&row.last_user_step, &Value::from(step))),
        None => row.last_user_step.as_i64().map(|n| n == -1 || n == 0),
    };
    user == Some(true)
        && row
            .step_count
            .and_then(|n| usize::try_from(n).ok())
            .is_some_and(|n| n >= parsed.turns.len())
}

/// Whether one row shows work that may still go on (`_conversation_is_running`), subagents included. A state nobody
/// knows counts as work: this answer lets the PC be shut down.
pub fn is_running(row: &Row, now: f64, booted: f64) -> bool {
    let modified = row.modified_at();
    if modified.is_some_and(|at| ended_by_boot(at, booted)) {
        return false;
    }
    let facts = &row.summary;
    let set = |value: Option<u64>| value.is_some_and(|n| n != 0);
    is_idle_status(&row.status) != Some(true)
        || !matches!(facts.summary_status, None | Some(1))
        || row.not_fully_idle != Some(false)
        || set(facts.summary_not_fully_idle)
        || set(facts.background_task_count)
        || set(facts.has_running_subagents)
        || (!set(facts.termination_reason)
            && modified.is_some_and(|at| at >= now - STARTUP_IDLE_WINDOW))
}

/// Whether the desktop app runs, and since when (`AntigravitySource._desktop_state`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Desktop {
    pub running: Option<bool>,
    pub started_at: Option<f64>,
}
impl Desktop {
    /// `processes` are the start times of the app's processes, in Windows' 100 ns since 1601, `None` for one that
    /// could not be read; the outer `None` is a list that could not be read. `relay_started_at` is a fresh
    /// heartbeat's.
    pub fn read(processes: Option<&[Option<u64>]>, relay_started_at: Option<f64>) -> Self {
        match processes {
            Some(all) if !all.is_empty() => {
                let oldest = all
                    .iter()
                    .flatten()
                    .filter_map(|at| at.checked_sub(116_444_736_000_000_000))
                    .map(|at| at as f64 / 1e7)
                    .filter(|at| epoch(*at))
                    .reduce(f64::min);
                Self {
                    running: Some(true),
                    started_at: oldest.or(relay_started_at),
                }
            }
            _ if relay_started_at.is_some() => Self {
                running: Some(true),
                started_at: relay_started_at,
            },
            all => Self {
                running: all.map(|_| false),
                started_at: None,
            },
        }
    }
}

/// The newest step of a conversation (`history.read_latest_step`).
#[derive(Debug, PartialEq)]
pub struct LatestStep {
    pub index: Option<u64>,
    pub status: Option<u64>,
    pub times: StepTimes,
    /// The user step it answers.
    pub user_index: Option<u64>,
}
/// How long nothing may have moved, over which time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StallWindow {
    pub since: f64,
    pub quiet_seconds: f64,
    pub now: f64,
}
impl StallWindow {
    /// `None` for times that are none.
    pub fn new(since: f64, quiet_seconds: f64, now: f64) -> Option<Self> {
        (stored_epoch(since)
            && stored_epoch(now)
            && quiet_seconds.is_finite()
            && quiet_seconds > 0.0)
            .then_some(Self {
                since,
                quiet_seconds,
                now,
            })
    }
    /// Whether the app has run long enough for a stall to be told at all.
    pub fn tells(&self, desktop: Desktop) -> bool {
        desktop.running == Some(true)
            && desktop
                .started_at
                .is_some_and(|at| self.now - at >= self.quiet_seconds)
    }
}
/// A turn that stands still.
#[derive(Debug, Clone, PartialEq)]
pub struct Stalled {
    pub turn_id: String,
    pub moved_at: f64,
}
/// Whether a listed conversation stands still in the middle of a turn (`AntigravitySource.stalled_turns`).
pub fn stalled(
    row: &Row,
    step: Option<&LatestStep>,
    desktop: Desktop,
    window: StallWindow,
) -> Option<Stalled> {
    halfway(row, step, desktop).filter(|turn| {
        window.tells(desktop)
            && turn.moved_at >= window.since
            && window.now - turn.moved_at >= window.quiet_seconds
    })
}
/// The turn a listed conversation is in the middle of, and when it moved last, for a caller that judges how long that is.
/// One that the app itself takes up again after a start is none, and with the app closed there is none.
pub fn halfway(row: &Row, step: Option<&LatestStep>, desktop: Desktop) -> Option<Stalled> {
    let app_started = desktop.started_at?;
    let facts = &row.summary;
    if desktop.running != Some(true)
        || row.killed != Some(false)
        || facts.cut_off
        || facts.summary_unreadable
        || facts.background_task_count.is_some_and(|n| n != 0)
    {
        return None;
    }
    // RUNNING, GENERATING and WAITING.
    let step = step.filter(|step| matches!(step.status, Some(2 | 8 | 9)))?;
    if step.times.completed_at.is_some() {
        return None;
    }
    let stepped = [step.times.created_at, step.times.started_at]
        .into_iter()
        .flatten()
        .reduce(f64::max)?;
    let moved = row.modified_at().map_or(stepped, |at| at.max(stepped));
    if moved < app_started - STALL_START_SKEW {
        return None;
    }
    let turn = step.user_index.or(step.index)?;
    Some(Stalled {
        turn_id: step_turn_id(&row.conversation, turn)?,
        moved_at: moved,
    })
}
