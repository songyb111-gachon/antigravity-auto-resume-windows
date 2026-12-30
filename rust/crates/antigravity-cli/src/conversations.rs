//! Whose a conversation is, asked before a message for later is written for it: a chat, a queued prompt, a reset's or a
//! wrap-up's (`cli_sessions.cli_conversation`). None of them can be sent into one of `agy`'s.
use super::*;
use antigravity_io::files::Fault;
use serde_json::{Value, json};

/// Whether the conversation is one of `agy`'s, whose store is beside the desktop's. Where `agy`'s store cannot be read, only
/// one the desktop lists as its own is told to be none. Reads no conversation.
pub fn is_cli_conversation(desktop: &Path, id: &ConversationId) -> bool {
    let Some(cli) = desktop.parent().map(|both| both.join(cli::CLI_DIRECTORY)) else {
        return false;
    };
    let listed = desktop_row(desktop, id);
    store::is_cli_conversation(&store::Listing {
        conversation: id.as_str(),
        cli_store: plain(&cli),
        desktop_row: listed.as_ref(),
        cli_history: history_present(&cli, id),
        cli_row: cli_row(&cli, id),
    })
}
/// What the rule asks of the desktop's own row. A subagent's is not listed.
fn desktop_row(root: &Path, id: &ConversationId) -> Option<Value> {
    let found = Summaries::open(&Home::open(root).ok()?)
        .ok()?
        .one(id)
        .ok()??;
    let row = found.row.filter(|row| !row.is_subagent())?;
    Some(json!({"source": row.column("source")}))
}
fn cli_row(root: &Path, id: &ConversationId) -> Option<bool> {
    if !db_safe(&root.join("conversation_summaries.db")) {
        return None;
    }
    match Home::open(root).and_then(|home| Summaries::open(&home)) {
        Ok(db) => match db.one(id).ok()? {
            None => Some(false),
            Some(found) => found
                .row
                .map(|row| listing::is_shown_for_cli(&row, true) && !row.is_subagent()),
        },
        Err(Fault::NotFound) => Some(false),
        Err(_) => None,
    }
}
