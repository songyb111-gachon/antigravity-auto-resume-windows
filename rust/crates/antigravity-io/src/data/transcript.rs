//! `brain/<id>/.system_generated/logs/transcript_full.jsonl`: one line for each step the app shows. It is drawn from the
//! database and may lag behind it.
use super::{Home, allowed, json};
use crate::files::{Fault, Stamp, read_growing};
use app_antigravity::delivery::{Transcript, parse_rows};
use app_contract::ids::ConversationId;

/// The most bytes of a transcript (`MAX_TRANSCRIPT_BYTES`). A longer one is a failed read, never a shortened one: what is
/// missing could be the newest message.
pub const MAX_TRANSCRIPT: usize = 32 * 1024 * 1024;

/// A transcript, and the state of the file it was read from.
#[derive(Debug)]
pub struct Text {
    pub parsed: Transcript,
    pub raw_rows: Option<u64>,
    pub readable: bool,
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
