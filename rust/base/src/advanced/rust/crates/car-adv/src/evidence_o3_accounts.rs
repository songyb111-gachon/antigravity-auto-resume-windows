//! Seat O3's rows of measure_accounts.rs's probes, a test-only child of evidence_o3.rs beside the other rows.

use super::*;

// ------------------------------------------------------------------------------------------------ measure_accounts.rs
#[test]
fn accounts_rows() {
    rows(
        "mal",
        Measurement::Mal,
        r#"{"account_read": true, "signed_in_before": true, "plan_before": "plus", "signed_out_seen": true,
            "signed_in_again_seen": true, "plan_after": "plus", "fresh_session_each_read": true, "reads": 34,
            "reads_failed": 1, "thread_given": false}"#,
        &[
            ("account_read", Some("false")),
            ("signed_in_before", Some("false")),
            ("signed_out_seen", Some("false")),
            ("signed_in_again_seen", Some("false")),
        ],
    );
    rows(
        "malr",
        Measurement::Malr,
        r#"{"account_read": true, "signed_in_before": true, "plan_before": "plus", "signed_out_seen": true,
            "signed_in_again_seen": true, "plan_after": "plus", "fresh_session_each_read": true, "reads": 15,
            "reads_failed": 0, "busy_turn_running": false, "busy_queued": false, "busy_unknown": false,
            "restart_outcome": "restarted_signed_out", "codex_ended_by": "ended", "signed_in_after_restart": false,
            "plan_after_restart": null, "thread_given": false}"#,
        &[
            ("signed_in_again_seen", Some("false")),
            ("busy_turn_running", Some("true")),
            ("busy_queued", Some("true")),
            ("busy_unknown", Some("true")),
            ("busy_unknown", Some("null")),
            ("restart_outcome", Some(r#""not_running""#)),
            ("restart_outcome", Some("null")),
            ("signed_out_seen", None),
        ],
    );
    rows(
        "mprofile",
        Measurement::Mprofile,
        r#"{"profile_given": true, "added_by_login": null, "account_read": true, "own_account": true,
            "usage_read": true, "real_file_unchanged": null, "app_unchanged": true, "real_still_signed_in": null,
            "store_word": null, "thread_given": false}"#,
        &[
            ("store_word", Some(r#""not_file""#)),
            ("profile_given", Some("null")),
            ("app_unchanged", Some("null")),
            ("real_file_unchanged", Some("false")),
            ("real_still_signed_in", Some("false")),
            ("account_read", Some("false")),
            ("own_account", Some("false")),
            ("usage_read", Some("null")),
        ],
    );
    rows(
        "mauto",
        Measurement::Mauto,
        r#"{"official": null, "engine_accepted": true, "schema_answered": true, "experimental_taken": true,
            "schema_written": true, "schema_whole": true, "features_answered": true, "scratch_home_files": 3,
            "thread_given": false}"#,
        &[
            ("engine_accepted", Some("null")),
            ("experimental_taken", Some("false")),
            ("schema_whole", Some("false")),
            ("features_answered", Some("false")),
        ],
    );
    rows(
        "mswap",
        Measurement::Mswap,
        r#"{"profiles_given": true, "app_was_running": true, "swapped": true, "signed_in_as_target": true,
            "swapped_back": true, "signed_in_as_first": true, "first_usage_read": true, "target_usage_read": true,
            "other_engine_alive": false, "other_engine_alive_open": false, "looked": true, "store_word": "usable",
            "thread_given": false}"#,
        &[
            ("store_word", Some(r#""unreadable""#)),
            ("profiles_given", Some("false")),
            ("swapped", Some("null")),
            ("signed_in_as_target", Some("false")),
            ("signed_in_as_first", Some("false")),
            ("first_usage_read", Some("false")),
            ("swapped_back", Some("false")),
            ("swapped_back", Some("null")),
            ("looked", Some("null")),
        ],
    );
    // Where neither sign-in could be told, the person is still asked: no switch back is wanted of the probe.
    rows(
        "mswap-untold",
        Measurement::Mswap,
        r#"{"profiles_given": true, "app_was_running": true, "swapped": true, "signed_in_as_target": null,
            "swapped_back": null, "signed_in_as_first": null, "first_usage_read": null, "target_usage_read": null,
            "other_engine_alive": null, "other_engine_alive_open": null, "looked": true, "store_word": null,
            "thread_given": false}"#,
        &[
            ("looked", Some("false")),
            ("signed_in_as_target", Some("false")),
        ],
    );
}
