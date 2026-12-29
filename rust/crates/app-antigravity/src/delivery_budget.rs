//! Bounds for retained transcript evidence (`transcript.read_transcript_full`).
use crate::delivery::{ErrorLine, Turn, UserInput, marker_matches, user_marker_content};
use serde_json::Value;

// Account for capacity slack of the vectors and the repeated string/marker copies,
// including the temporary ordered set used to deduplicate markers.
pub(crate) fn retained_cost(row: &Value, inherited_model: Option<&str>) -> Option<usize> {
    let size = |key| row[key].as_str().map_or(0, str::len);
    let shared = size("status").checked_add(size("created_at"))?;
    let kind = row["type"].as_str();
    let user = kind == Some("USER_INPUT");
    let mut cost = 0usize;
    if user || kind == Some("PLANNER_RESPONSE") {
        cost = cost
            .checked_add(2 * std::mem::size_of::<Turn>())?
            .checked_add(shared)?;
    }
    if kind == Some("PLANNER_RESPONSE") {
        cost = cost.checked_add(size("model"))?;
    }
    if user {
        cost = cost
            .checked_add(2 * std::mem::size_of::<UserInput>())?
            .checked_add(shared)?
            .checked_add(size("source"))?;
        // Each actual request marker is retained in both the user entry and the turn.
        if let Some(content) = user_marker_content(row) {
            for marker in marker_matches(content) {
                cost = cost.checked_add(2 * marker_cost(marker))?;
            }
        }
    }
    if row["type"].as_str() == Some("ERROR_MESSAGE") || row["status"].as_str() == Some("ERROR") {
        cost = cost
            .checked_add(2 * std::mem::size_of::<ErrorLine>())?
            .checked_add(shared)?
            .checked_add(size("type"))?
            .checked_add(size("error"))?
            .checked_add(inherited_model.map_or(0, str::len))?;
    }
    Some(cost)
}

// Markers have a fixed bounded grammar. Include String headers and vector capacity slack.
fn marker_cost(marker: &str) -> usize {
    marker.len() + 2 * std::mem::size_of::<String>()
}

// Charge a unique aggregate marker once for its output copy and once for the deduplication set.
pub(crate) fn aggregate_marker_cost(marker: &str) -> usize {
    2 * marker_cost(marker) + 64
}
