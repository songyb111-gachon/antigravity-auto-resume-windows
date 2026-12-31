//! When one answer says no more than another, and when it holds.

use crate::world::Call;
use car_machine::json::Value;
use car_machine::pyval::Py;

/// Whether `got` says no more than `whole`: a fact is missing, or stands as doubted.
pub fn less(name: &str, whole: &Value, got: &Value) -> bool {
    match (whole, got) {
        (Value::Object(whole), Value::Object(got)) => {
            whole.len() == got.len()
                && whole.iter().all(|(name, value)| {
                    let name = name.as_str().unwrap();
                    got.get(name).is_some_and(|got| less(name, value, got))
                })
        }
        (Value::Array(whole), Value::Array(got)) => {
            // A stop or a stalled turn that nobody can place is not taken up. Windows are shown and decide nothing.
            let shorter = ["latest_failures", "stalled_turns", "windows"].contains(&name);
            let passed = name == "passed" && whole.len() < got.len();
            passed
                || (shorter && got.len() < whole.len())
                || (whole.len() == got.len()
                    && whole.iter().zip(got).all(|(one, two)| less("", one, two)))
        }
        _ if whole == got => true,
        (_, Value::Null) => true,
        (_, Value::Bool(yes)) => {
            let doubt = ["first_unset", "uncertain"].contains(&name) && *yes;
            let refusal = ["starts_turn", "fresh", "queue_ready", "delete_queue"];
            doubt || (refusal.contains(&name) && !*yes)
        }
        // Compared with the answer from before, both of these are another app: the engine holds.
        (_, Value::Str(word)) => {
            name == "reason"
                || ["unknown", "undetermined", "process_not_named"]
                    .contains(&word.as_str().unwrap())
        }
        _ => false,
    }
}

pub fn holds(name: &str, got: &Py<Value>) -> bool {
    match got {
        Err(_) => true,
        Ok(Value::Bool(yes)) => ["queue_ready", "delete_queue"].contains(&name) && !*yes,
        Ok(Value::Object(row)) if name == "usage" => row.get("available") == Some(&Value::Null),
        Ok(Value::Object(row)) if name == "activity" => row.get("history") == Some(&Value::Null),
        Ok(Value::Object(row)) if name == "projection" => {
            row.get("fresh") == Some(&Value::Bool(false))
        }
        Ok(Value::Str(word)) => name == "loaded" && word.as_str() == Some("unknown"),
        Ok(_) => false,
    }
}

/// Every fact the made-up app can leave out.
pub const FACTS: &[&str] = &[
    "reader",
    "sender",
    "meter",
    "activity_part",
    "build",
    "process",
    "instance",
    "history",
    "pool",
    "current",
    "owner",
    "running",
    "later",
    "app_continues",
    "tokens",
    "view",
    "initiated_by",
    "stopped_at",
    "reset",
    "window",
    "blocked_pool",
    "progress",
    "position",
    "joined",
    "only_compacted",
    "evidence",
    "project",
    "kind",
    "moved_at",
    "message_turn",
    "message_place",
    "origin",
    "starts_turn",
    "later_turn",
    "later_place",
    "later_outcome",
    "later_first",
    "later_turns",
    "outcome",
    "raw_history",
    "raw_pending",
    "copies",
    "window_id",
    "remaining",
    "blocked",
    "live",
    "paid",
    "item_marker",
    "taken",
    "activity_running",
    "activity_pending",
];

/// What each question cannot be answered without, at the stage it is asked at.
pub const NEEDS: &[(&str, &[&str], &[Call])] = &[
    ("marker_rows", &["origin"], &[Call::History, Call::Pending]),
    ("queued_rows", &["item_marker"], &[Call::Pending]),
    ("queue_row", &["item_marker"], &[Call::Pending]),
    ("foreign_queued", &[], &[Call::Pending]),
    ("later_turns", &["later_turns"], &[Call::History]),
    ("latest", &["owner", "current", "later", "view"], &[]),
    ("gone", &["owner"], &[]),
    (
        "progress",
        &["later_turns", "later_outcome"],
        &[Call::History],
    ),
    ("latest_failures", &[], &[Call::Scan]),
    ("turn_markers", &["message_turn"], &[Call::History]),
    (
        "turn_observation",
        &[
            "outcome",
            "position",
            "progress",
            "later_turns",
            "message_turn",
        ],
        &[Call::History],
    ),
    ("projection", &["view"], &[]),
    ("project_key", &["project"], &[Call::List]),
    ("taken", &["kind"], &[Call::List]),
    (
        "activity",
        &["activity_running", "activity_pending", "activity_part"],
        &[],
    ),
    ("app_identity", &["process"], &[Call::Discover]),
    (
        "loaded",
        &["owner", "running", "app_continues", "view", "process"],
        &[],
    ),
    (
        "usage",
        &[
            "pool",
            "window_id",
            "remaining",
            "blocked",
            "live",
            "paid",
            "meter",
        ],
        &[],
    ),
    ("queue_ready", &["evidence"], &[Call::Discover]),
    ("delete_queue", &["item_marker", "taken"], &[Call::Pending]),
];
