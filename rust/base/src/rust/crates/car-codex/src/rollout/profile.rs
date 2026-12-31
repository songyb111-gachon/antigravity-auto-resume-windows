//! Issue #83: whether a conversation can only run in VS Code, which alone defines the permission profiles its Agents
//! window saves ("vscode-workspace" and its variants): another server then fails to resume it (openai/codex#66569).

use std::io::{BufReader, Seek, SeekFrom};

use car_machine::json::{Map, Value};
use car_machine::pyval;

use super::scan::{contains, readline, session_meta};
use crate::values::{AGENT_HOST, MAX_ITEM_BYTES, json_text};

const PROFILE_KEYS: [&str; 4] = [
    "active_permission_profile",
    "activePermissionProfile",
    "permission_profile",
    "permissionProfile",
];
/// The end of the file is read first, then this many times as much, until a turn's settings are in it.
const FIRST_WINDOW: u64 = 4 * 1024 * 1024;
const WIDER: u64 = 8;

fn vscode_profile(context: &Map) -> bool {
    PROFILE_KEYS.iter().any(|key| {
        let id = match context.get(*key) {
            Some(Value::Object(profile)) => profile.get("id"),
            value => value,
        };
        matches!(id, Some(Value::Str(id)) if id.as_bytes().starts_with(b"vscode-workspace"))
    })
}

/// The settings the last turn was started with, looked for from `start` on. A line too long to be one, a line that is
/// not JSON and a last line still being written - or cut by a crash - are passed over: a picture in a conversation, or
/// a power cut, says nothing of its permissions.
fn last_context(path: &str, start: u64) -> std::io::Result<Option<Map>> {
    let mut stream = BufReader::new(car_machine::pyfile::open(path)?);
    stream.seek(SeekFrom::Start(start))?;
    let mut whole = start == 0;
    let mut last = None;
    loop {
        let line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
        if line.is_empty() {
            return Ok(last);
        }
        let ended = line.ends_with(b"\n");
        // `whole`: this piece starts a line, rather than going on with one too long to read or cut by the window.
        if whole && ended && contains(&line, b"\"turn_context\"") {
            let event = std::str::from_utf8(&line).ok().and_then(json_text);
            if let Some(Value::Object(event)) = &event
                && event
                    .get("type")
                    .is_some_and(|kind| pyval::is(kind, "turn_context"))
                && let Some(Value::Object(context)) = event.get("payload")
            {
                last = Some(context.clone());
            }
        }
        whole = ended;
    }
}

/// Whether the conversation in the file was started in VS Code's Agents window, or its last turn ran with a permission
/// profile only VS Code defines. None where neither can be read: that is no reason to keep back a conversation that
/// could always be recovered. Only the saved settings count, never what a message quotes.
pub fn requires_vscode(path: &str) -> Option<bool> {
    let started = session_meta(path).ok()?;
    if started.as_ref().is_some_and(|meta| {
        meta.get("originator")
            .is_some_and(|origin| pyval::is(origin, AGENT_HOST))
    }) {
        return Some(true);
    }
    let size = std::fs::metadata(path).ok()?.len();
    let mut window = FIRST_WINDOW;
    loop {
        let start = size.saturating_sub(window);
        match last_context(path, start).ok()? {
            Some(context) => return Some(vscode_profile(&context)),
            None if start == 0 => return started.map(|_| false),
            None => window = window.saturating_mul(WIDER),
        }
    }
}
