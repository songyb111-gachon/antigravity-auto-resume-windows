//! `brain/<id>/.system_generated/logs/transcript_full.jsonl`: one line for each step the app shows. It is drawn from the
//! database and may lag behind it.
use super::{Home, allowed, json};
use crate::files::{self, Fault, Stamp, read_growing};
use app_antigravity::delivery::{Transcript, parse_rows};
use app_contract::ids::ConversationId;
use std::fs;
use std::time::UNIX_EPOCH;

/// The most bytes of a transcript (`MAX_TRANSCRIPT_BYTES`). A longer one is a failed read, never a shortened one: what is
/// missing could be the newest message.
pub const MAX_TRANSCRIPT: usize = 32 * 1024 * 1024;

/// A transcript, and the state of the file it was read from.
#[derive(Debug)]
pub struct Text {
    pub parsed: Transcript,
    pub raw_rows: Option<u64>,
    pub readable: bool,
    pub(crate) stable: bool,
    stamp: Stamp,
}

/// Read it whole from one handle. `None` where the conversation has none. It is complete only where the file was the same
/// before and after, and every line could be read; a line that is half written is not.
pub fn read(home: &Home, id: &ConversationId) -> Result<Option<Text>, Fault> {
    read_for(home, id, None)
}

pub(super) fn read_for(
    home: &Home,
    id: &ConversationId,
    marker: Option<&str>,
) -> Result<Option<Text>, Fault> {
    let path = match allowed(&home.transcript(id)) {
        Err(Fault::NotFound) => return Ok(None),
        path => path?,
    };
    let (raw, before, after) = match read_growing(&path, MAX_TRANSCRIPT) {
        Err(Fault::NotFound) => return Ok(None),
        read => read?,
    };
    let stable = before == after && after.length == raw.len() as u64;
    let rows: Vec<_> = raw
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.trim_ascii().is_empty())
        .map(json::parse)
        .collect();
    let parsed = parse_rows(&rows, stable).ok_or(Fault::TooLarge)?;
    Ok(Some(Text {
        raw_rows: marker.and_then(|m| app_antigravity::proof::raw_rows(&raw, m)),
        readable: app_antigravity::proof::readable(&rows),
        parsed,
        stable,
        stamp: after,
    }))
}

/// Whether the file is still as it was when `text` was read from it.
pub fn is_unchanged(home: &Home, id: &ConversationId, text: Option<&Text>) -> bool {
    let now = allowed(&home.transcript(id)).and_then(|path| Stamp::read(&path));
    match (now, text) {
        (Ok(now), Some(text)) => now == text.stamp,
        (Err(Fault::NotFound), None) => true,
        _ => false,
    }
}

/// Whether `transcript_full.jsonl` is present through guarded paths (`_counted_elsewhere`).
/// Any file that cannot be inspected (forbidden, link, permission error) counts as present.
pub fn is_present(home: &Home, id: &ConversationId) -> bool {
    let path = home.transcript(id);
    match allowed(&path) {
        Ok(real) => {
            !fs::symlink_metadata(&real).is_err_and(|error| Fault::of(&error) == Fault::NotFound)
        }
        Err(Fault::NotFound) => files::is_there(&path) != Some(false),
        Err(_) => true,
    }
}

/// Last write epoch of `transcript_full.jsonl` through guarded paths (`source._history_agrees`).
/// `Ok(None)` only when confirmed absent; unreadable, linked or forbidden paths return `Err`.
pub fn mtime(home: &Home, id: &ConversationId) -> Result<Option<f64>, Fault> {
    let path = home.transcript(id);
    let real = match allowed(&path) {
        Ok(real) => real,
        Err(Fault::NotFound) => {
            return if files::is_there(&path) == Some(false) {
                Ok(None)
            } else {
                Err(Fault::NotPlain)
            };
        }
        Err(fault) => return Err(fault),
    };
    let meta = match fs::symlink_metadata(&real) {
        Ok(meta) => meta,
        Err(error) if Fault::of(&error) == Fault::NotFound => return Ok(None),
        Err(error) => return Err(Fault::of(&error)),
    };
    if files::is_link(&meta) || !meta.is_file() {
        return Err(Fault::NotPlain);
    }
    let modified = meta.modified().map_err(Fault::from)?;
    Ok(Some(match modified.duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }))
}
