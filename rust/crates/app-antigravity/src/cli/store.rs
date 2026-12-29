//! Which root a conversation belongs to, and who has it open (`cli_sessions.py`).
use super::CLI_DIRECTORY;
use crate::{
    delivery::Transcript,
    errors::{Category, Classification, Pool},
    step_id::{is_uuid, step_turn_id},
};
use serde_json::Value;

/// Whether a row of `agy`'s summaries is one of `agy`'s own conversations (`CliSource._listed`).
pub fn is_own_row(row: &Value) -> bool {
    row["app_data_dir"].as_str() == Some(CLI_DIRECTORY)
}

/// One file of a conversation's history, as a look without following links found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFile {
    Missing,
    There,
    /// The look failed.
    Unknown,
}
/// Whether a root holds a history of the conversation: its database or its transcript (`history_exists`). A look that
/// failed counts as one, since a second history makes a double send possible.
pub fn history_exists(database: HistoryFile, transcript: HistoryFile) -> bool {
    database != HistoryFile::Missing || transcript != HistoryFile::Missing
}

/// Whether the person went on in the desktop app: its newest message there is later than all of `agy`'s own history
/// (`went_on_in_desktop`). False where either transcript is missing, incomplete or has a time nobody can read.
pub fn went_on_in_desktop(desktop: Option<&Transcript>, cli: Option<&Transcript>) -> bool {
    fn newest(times: impl Iterator<Item = Option<f64>>) -> Option<f64> {
        times
            .collect::<Option<Vec<f64>>>()?
            .into_iter()
            .reduce(f64::max)
    }
    let (Some(desktop), Some(cli)) = (desktop, cli) else {
        return false;
    };
    let there = newest(desktop.users.iter().map(|row| row.created_at_epoch));
    let here = newest(
        cli.users
            .iter()
            .map(|row| row.created_at_epoch)
            .chain(cli.turns.iter().map(|row| row.created_at_epoch))
            .chain(cli.errors.iter().map(|row| row.created_at_epoch)),
    );
    desktop.complete && cli.complete && there.zip(here).is_some_and(|(there, here)| there > here)
}

/// Which engine answers for a conversation. Never both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Desktop,
    Cli,
    /// Both roots hold a history and nobody can say that the person went on in the desktop, or neither holds one.
    Nobody,
}
/// The one owner (`CliSource.collision`, `CliSource.excludes_primary`): `agy`'s run is refused where the desktop
/// holds a history, and the desktop's relay where `agy` holds one that the person has not gone on with there.
pub fn owner(desktop_history: bool, cli_history: bool, went_on: bool) -> Owner {
    match (desktop_history, cli_history) {
        (true, false) => Owner::Desktop,
        (true, true) if went_on => Owner::Desktop,
        (false, true) => Owner::Cli,
        _ => Owner::Nobody,
    }
}

/// What is known of a conversation when a message for later is written for it (`cli_conversation`).
#[derive(Debug, Clone, Copy)]
pub struct Listing<'a> {
    pub conversation: &'a str,
    /// Whether this PC has a store of `agy`'s, reached without a link.
    pub cli_store: bool,
    /// The desktop's own row of it. `None` where it has none, or its summaries could not be read.
    pub desktop_row: Option<&'a Value>,
    /// `history_exists` in `agy`'s store.
    pub cli_history: bool,
    /// Whether `agy`'s summaries list it as its own. `None` where they could not be read.
    pub cli_row: Option<bool>,
}
/// Whether the conversation is one of `agy`'s, which no message written for later can be sent into.
pub fn is_cli_conversation(facts: &Listing<'_>) -> bool {
    if !is_uuid(facts.conversation) || !facts.cli_store {
        return false;
    }
    match facts.desktop_row {
        Some(row) => {
            row["source"].as_str() == Some("CORTEX_TRAJECTORY_SOURCE_CLI") || facts.cli_history
        }
        None => facts.cli_row != Some(false),
    }
}

/// The empty file that a running `agy` keeps open for the conversation it works in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockFile {
    Missing,
    /// It is reached through a link, or could not be looked at.
    Unsafe,
    /// It is there. `held` is whether any process has it open: the file stays behind when `agy` ends.
    There {
        held: Option<bool>,
    },
}
/// Who has a conversation open (`CliBackend.holder`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// A running `agy`: a person's session, or a run.
    Session,
    Nobody,
    Unknown,
}
impl Holder {
    /// The reference's word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Nobody => "none",
            Self::Unknown => "unknown",
        }
    }
}
/// Read the lock (`CliBackend.holder`). A conversation without the file says nothing: `agy` always leaves one.
pub fn holder(conversation: &str, lock: LockFile) -> Holder {
    match lock {
        LockFile::There { held: Some(held) } if is_uuid(conversation) => {
            if held {
                Holder::Session
            } else {
                Holder::Nobody
            }
        }
        _ => Holder::Unknown,
    }
}

/// One conversation in a walk to its parents.
#[derive(Debug, Clone, Copy)]
pub struct Member<'a> {
    pub conversation: &'a str,
    pub parent: Option<&'a str>,
    pub lock: LockFile,
}
/// Whether an `agy` has the conversation or one above it open (`CliSource._open`): a subagent works inside its
/// parent's. `None` where a lock on the way could not be looked at, or where a named parent is missing from `all`.
/// A ring of parents ends.
pub fn is_open(conversation: &str, all: &[Member<'_>]) -> Option<bool> {
    let mut next = Some(conversation);
    // One step for each row at most: a longer walk has gone round a ring.
    for _ in 0..=all.len() {
        let Some(id) = next else {
            return Some(false);
        };
        let Some(member) = all.iter().find(|row| row.conversation == id) else {
            return None;
        };
        match member.lock {
            LockFile::Missing | LockFile::There { held: Some(false) } => {}
            LockFile::There { held: Some(true) } => return Some(true),
            LockFile::Unsafe | LockFile::There { held: None } => return None,
        }
        next = member.parent;
    }
    Some(false)
}

/// Whether a stop that is not seen now may be taken as one the conversation went on after (`CliSource.latest`). A
/// store without its summaries, or a conversation listed without its files, is no proof: its recovery waits.
pub fn absence_is_proof(
    summaries_there: bool,
    listed: bool,
    killed: bool,
    files_there: bool,
) -> bool {
    summaries_there && (!listed || killed || files_there)
}

/// What the desktop's rules made of a stop, to be confirmed for `agy` (`CliSource._failure_record_for`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    pub step_index: u64,
    pub category: Category,
    pub blocked_pool: Pool,
    pub reset_at: Option<f64>,
}
/// The model `agy` was blocked on, where the newest step of all is that very quota stop, read again. Only usage limits
/// are taken up for `agy`. The inner `None` is a stop that names no model, which no run can be started for.
pub fn confirm_stop(
    stop: &Stop,
    newest_step: Option<u64>,
    error_step: Option<u64>,
    again: &Classification,
) -> Option<Option<String>> {
    (stop.category == Category::UsageLimit
        && newest_step == Some(stop.step_index)
        && error_step == newest_step
        && again.category == Some(Category::UsageLimit)
        && again.blocked_pool == stop.blocked_pool
        && again.reset_at == stop.reset_at)
        .then(|| {
            let model = again.blocked_model.as_ref();
            model.and_then(Value::as_str).map(str::to_owned)
        })
}

/// One error step of the database: the user step it answers, and when it stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ErrorStep {
    pub user_step: Option<u64>,
    pub stopped_at: Option<f64>,
}
/// Whether a turn that the transcript shows ended in an error the database alone records, and when
/// (`CliSource.turn_observation`). Quota errors of `agy` are often only there.
pub fn failed_turn(conversation: &str, turn: &str, errors: &[ErrorStep]) -> Option<ErrorStep> {
    errors.iter().copied().find(|error| {
        error
            .user_step
            .and_then(|step| step_turn_id(conversation, step))
            .is_some_and(|id| id == turn)
    })
}
