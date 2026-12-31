//! Seat O3's rows of measure_held.rs's probes, a test-only child of evidence_o3.rs beside the other rows.

use super::*;

// ------------------------------------------------------------------------------------------------ measure_held.rs
#[test]
fn held_rows() {
    rows(
        "m4",
        Measurement::M4,
        r#"{"holders_read": true, "held_before": false, "plugin_stop_hooks": 1, "plugin_stop_hooks_trusted": 1,
            "turn_started": true, "turn_status": "failed", "stop_hook_started": 1, "stop_hook_completed": 1,
            "stop_hook_status": "completed", "hook_noted": true, "history_status_when_hook_ran": "failed",
            "thread_given": true}"#,
        &[
            ("holders_read", Some("false")),
            ("held_before", Some("true")),
            ("plugin_stop_hooks_trusted", Some("0")),
            ("turn_status", Some(r#""completed""#)),
            ("turn_status", Some(r#""none""#)),
            ("hook_noted", Some("false")),
            ("history_status_when_hook_ran", Some(r#""inProgress""#)),
        ],
    );
    rows(
        "mqo",
        Measurement::Mqo,
        r#"{"holders_read": true, "held_before": false, "holders": 0, "add_accepted": true,
            "queued_while_not_held": true, "taken": true, "taken_seconds": "under_60s",
            "client_id_on_user_item": false, "thread_given": true}"#,
        &[
            ("holders_read", Some("false")),
            ("held_before", Some("true")),
            ("add_accepted", Some("false")),
            ("queued_while_not_held", Some("false")),
            ("taken", Some("false")),
            ("taken", None),
        ],
    );
    rows(
        "mqg",
        Measurement::Mqg,
        r#"{"holders_read": true, "held_before": false, "goal_found": true, "goal_set_active": true,
            "add_accepted": true, "queued_while_not_held": true, "taken": true, "turns_after_open": 0,
            "client_id_on_user_item": false, "goal_active_after": false, "thread_given": true}"#,
        &[
            ("held_before", Some("true")),
            ("goal_found", Some("false")),
            ("goal_set_active", Some("false")),
            ("add_accepted", Some("false")),
            ("queued_while_not_held", Some("false")),
            ("taken", Some("false")),
        ],
    );
    // The shipped PASS found one client id elsewhere in the history: only the queues say where an item went.
    rows(
        "mqp",
        Measurement::Mqp,
        r#"{"conversations": 2, "held_before": 0, "accepted": 2, "queued_in_own": 2, "queued_elsewhere": 0,
            "taken": 2, "found_in_own": 2, "found_elsewhere": 1, "thread_given": true}"#,
        &[
            ("conversations", Some("1")),
            ("held_before", Some("1")),
            ("accepted", Some("1")),
            ("queued_in_own", Some("1")),
            ("queued_elsewhere", Some("1")),
            ("taken", Some("1")),
            ("taken", Some("3")),
            ("held_before", None),
        ],
    );
    rows(
        "mc1",
        Measurement::Mc1,
        r#"{"add_accepted": true, "taken": true, "taken_seconds": "under_10s", "turn_started": true,
            "client_id_on_user_item": false, "thread_given": true}"#,
        &[
            ("add_accepted", Some("false")),
            ("taken", Some("false")),
            ("turn_started", Some("false")),
        ],
    );
    // Held by a process core's check does not find to be the app: still the person's to look at.
    rows(
        "mopen",
        Measurement::Mopen,
        r#"{"holders_read": true, "held_before": false, "codex_running": false, "link_opened": true,
            "loaded_by_app": false, "holders": 1, "loaded_seconds": "s10_to_20", "thread_given": true}"#,
        &[
            ("holders_read", Some("false")),
            ("held_before", Some("true")),
            ("link_opened", Some("false")),
            ("holders", Some("0")),
        ],
    );
    for (name, measurement) in [
        ("msteer", Measurement::Msteer),
        ("msteer2", Measurement::Msteer2),
    ] {
        rows(
            name,
            measurement,
            r#"{"history_read": true, "turn_in_progress": true, "steer_calls": 1, "held_by_app": true, "holders": 1,
                "steer_accepted": true, "answer_uncertain": false, "app_refused": false,
                "client_id_on_user_item": false, "latest_turn_unchanged": false, "thread_given": true}"#,
            &[
                ("history_read", Some("false")),
                ("turn_in_progress", Some("false")),
                ("steer_calls", Some("0")),
                ("steer_accepted", Some("false")),
            ],
        );
        // The answer did not come: the person looks whether the line showed.
        rows(
            &format!("{name}-uncertain"),
            measurement,
            r#"{"history_read": true, "turn_in_progress": true, "steer_calls": 1, "steer_accepted": false,
                "answer_uncertain": true, "app_refused": false, "thread_given": true}"#,
            &[("answer_uncertain", Some("false")), ("steer_calls", None)],
        );
    }
    rows(
        "msteer2-refused",
        Measurement::Msteer2,
        r#"{"history_read": true, "turn_in_progress": true, "steer_calls": 1, "steer_accepted": true,
            "answer_uncertain": false, "app_refused": false, "thread_given": true}"#,
        &[("app_refused", Some("true"))],
    );
}
