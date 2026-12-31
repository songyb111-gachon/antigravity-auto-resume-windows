use super::*;
use car_machine::json::{from_str, to_string};
use car_policy::classify::selfcheck::all_wait_view;

fn tick(
    note: &mut Map,
    cause: &str,
    count: i64,
    now: i64,
    version: &str,
    success: f64,
    enabled: bool,
) -> bool {
    let pending = update(
        note,
        Sample {
            cause,
            count,
            success,
            proof: proven(cause),
        },
        now,
        version,
        enabled,
    );
    if let Some(key) = pending {
        accepted(note, key);
        true
    } else {
        false
    }
}

fn restart(note: &Map) -> Map {
    let s = to_string(&Value::Object(note.clone()), &Default::default()).unwrap();
    assert!(s.len() < 3200);
    let Ok(m) = from_str(&s).unwrap().into_object() else {
        panic!()
    };
    m
}

#[test]
fn all_wait_sleep_does_not_supply_a_missing_check() {
    let note = &mut Map::new();
    let c = "history_unreadable";
    assert!(!tick(note, c, 0, 1, "1", 0., true));
    assert!(!tick(note, c, 0, 3601, "1", 0., true));
    assert!(tick(note, c, 0, 3610, "1", 0., true));
}

#[test]
fn all_wait_clock_follows_cause_across_restarts_and_changes_of_membership() {
    let n = &mut Map::new();
    let c = "app_server_unmatched";
    assert!(!tick(n, c, 2, 10, "1", 0., true));
    assert!(!tick(n, c, 1, 1809, "1", 0., true));
    assert_eq!(all_wait_view(n), Value::Null);
    *n = restart(n);
    assert!(tick(n, c, 3, 1810, "1", 0., true));
    let expected = from_str(r#"{"cause":"app_server_unmatched","since":10,"count":3}"#).unwrap();
    assert_eq!(all_wait_view(n), expected);
    *n = restart(n);
    assert!(!tick(n, c, 4, 1811, "1", 0., true));
    assert!(tick(n, c, 4, 1812, "2", 0., true));
    assert!(!tick(n, "offline", 1, 1813, "2", 0., true));
    assert_eq!(all_wait_view(n), Value::Null);
    assert!(tick(n, "offline", 1, 3613, "2", 0., true));
    *n = restart(n);
    assert!(!tick(n, c, 2, 3614, "1", 0., true));
    assert!(!tick(n, c, 2, 5414, "1", 0., true));
    assert!(!tick(n, c, 2, 5415, "1", 5415., true));
    assert_eq!(all_wait_view(n), Value::Null);
    assert!(tick(n, c, 1, 7215, "1", 5415., true));
}

#[test]
fn all_wait_three_checks_including_no_records_and_no_muted_consumption() {
    for c in [
        "engine_missing",
        "history_unreadable",
        "engine_incompatible",
        "projection_table_missing",
        "usage_probe_broken_answer",
        "usage_probe_broken_request",
        "locks_unread",
        "stale_database",
        "held_elsewhere",
    ] {
        let n = &mut Map::new();
        let k = if matches!(c, "engine_missing" | "history_unreadable") {
            0
        } else {
            1
        };
        for now in [10, 20] {
            assert!(!tick(n, c, k, now, "1", 0., true));
            assert_eq!(all_wait_view(n), Value::Null);
        }
        assert!(!tick(n, c, k, 30, "1", 0., false));
        assert_ne!(all_wait_view(n), Value::Null, "{c}");
        assert!(tick(n, c, k, 40, "1", 0., true));
        *n = restart(n);
        assert!(!tick(n, c, k, 50, "1", 0., true));
    }
}

#[test]
fn all_wait_notice_memory_is_bounded_and_does_not_evict_into_repeats() {
    let n = &mut Map::new();
    let c = "offline";
    tick(n, c, 1, 1, "1", 0., true);
    assert!(tick(n, c, 1, 1801, "1", 0., true));
    for i in 2..100 {
        tick(n, c, 1, 1800 + i, &i.to_string(), 0., true);
    }
    *n = restart(n);
    assert!(!tick(n, c, 1, 2000, "1", 0., true));
}

#[test]
fn all_wait_both_editions_exclude_intentional_waits_and_reject_mixed_or_unknown_causes() {
    for extra in [false, true] {
        let mut d = Due::default();
        for excluded in [
            "quiet_hours",
            "paused",
            "observe_only",
            "waiting_reset",
            "held",
            "thread_disabled",
            "desktop_app_unavailable",
            "postponed",
            "cancel_requested",
            "usage_unavailable",
            "not_due",
        ] {
            d.add(excluded);
        }
        assert_eq!(d.cause(None, None, None), ("", 0));
        d.add("app_server_unmatched");
        if extra {
            d.handed(
                "",
                &Map::from([("thread".into(), "app_server_unmatched".into())]),
            );
        }
        assert_eq!(
            d.cause(None, None, None),
            ("app_server_unmatched", if extra { 2 } else { 1 })
        );
        d.add("offline");
        assert_eq!(d.cause(None, None, None), ("", 0));
        let mut u = Due::default();
        u.add("offline");
        u.add("some_raw_detail");
        assert_eq!(u.cause(None, None, None), ("", 0));
    }
}

#[test]
fn all_wait_only_existing_evidence_can_explain_an_empty_queue() {
    let d = Due::default();
    assert_eq!(d.cause(None, None, None), ("", 0));
    assert_eq!(
        d.cause(None, Some("app_server_unmatched"), None),
        ("app_server_unmatched", 0)
    );
    assert_eq!(
        d.cause(Some("history_unreadable"), None, None),
        ("history_unreadable", 0)
    );
    let mut due = Due::default();
    due.add("notLoaded");
    assert_eq!(
        due.cause(None, None, Some("locks_unread")),
        ("locks_unread", 1)
    );
    assert_eq!(
        due.cause(None, None, Some("held_elsewhere")),
        ("notLoaded", 1)
    );
}

#[test]
fn all_wait_disabled_quiet_paused_and_power_suppress_the_common_state() {
    for flags in [
        (false, false, false, false),
        (true, true, false, false),
        (true, false, true, false),
        (true, false, false, true),
    ] {
        assert!(suppressed(flags.0, flags.1, flags.2, flags.3));
    }
    assert!(!suppressed(true, false, false, false));
    for settings in [
        r#"{}"#,
        r#"{"notify_needs_you":false,"notifications":true}"#,
    ] {
        assert!(
            car_policy::settings::notification_enabled(
                &from_str(settings).unwrap(),
                crate::notices::governing("all_wait")
            )
            .unwrap()
        );
    }
    assert!(
        !car_policy::settings::notification_enabled(
            &from_str(r#"{"notifications":false}"#).unwrap(),
            crate::notices::governing("all_wait")
        )
        .unwrap()
    );
}

#[test]
fn a_proven_idle_history_explains_a_projection_wait() {
    let mut due = Due::default();
    due.add("projection_stale");
    assert_eq!(
        due.cause(None, None, Some("stale_database")),
        ("stale_database", 1)
    );
    assert_eq!(due.cause(None, None, None), ("projection_stale", 1));
}

#[test]
fn continuous_wait_follows_the_wait_not_the_latest_explanation() {
    let n = &mut Map::new();
    for minute in 0..=30 {
        let cause = if minute % 2 == 0 {
            "offline"
        } else {
            "notLoaded"
        };
        assert_eq!(
            tick(n, cause, 1, 100 + 60 * minute, "1", 0., true),
            minute == 30
        );
    }
    let view = all_wait_view(n).into_object().unwrap();
    assert_eq!(view["since"], Value::from(100));
    assert_eq!(view["cause"], Value::from("offline"));
    assert!(!tick(n, "notLoaded", 1, 1960, "1", 1950., true));
    assert_eq!(all_wait_view(n), Value::Null);
}

#[test]
fn continuous_wait_counts_actual_proofs_across_changes_and_flat_minutes() {
    let n = &mut Map::new();
    for (i, cause) in [
        "stale_database",
        "projection_stale",
        "locks_unread",
        "notLoaded",
        "stale_database",
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            tick(n, cause, 1, 100 + 60 * i as i64, "1", 0., true),
            i == 4
        );
    }
    assert_eq!(
        all_wait_view(n).into_object().unwrap()["since"],
        Value::from(100)
    );
}

#[test]
fn a_refused_third_proof_retries_with_the_current_cause_after_a_flat_minute() {
    let note = &mut Map::new();
    for now in [60, 120, 180] {
        let pending = update(
            note,
            Sample {
                cause: "stale_database",
                count: 1,
                proof: true,
                success: 0.,
            },
            now,
            "1",
            true,
        );
        assert_eq!(pending.is_some(), now == 180);
        // No admission, so no receipt.
    }
    assert!(tick(note, "projection_stale", 1, 240, "1", 0., true));
    let view = all_wait_view(note).into_object().unwrap();
    assert_eq!(view["cause"], Value::from("projection_stale"));
    assert_eq!(view["since"], Value::from(60));
}
