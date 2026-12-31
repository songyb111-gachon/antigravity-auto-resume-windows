use super::*;
use crate::bridge::Error;
use Read::*;
use car_machine::json;

#[test]
fn lifecycle_initial_settings_retry_is_read_only() {
    for failed in [Describe, Settings] {
        for f5 in [true, false] {
            let mut d = Data::default();
            d.load("overview", "general", 0, 0);
            if failed == Settings {
                d.complete(Describe, golden("describe"), 1);
            }
            d.complete(failed, Err(Error::Lost), 2);
            d.complete(Dashboard, golden("dashboard"), 3);
            assert!(
                d.settings_error.is_some(),
                "the editors are still unavailable"
            );
            d.drain();
            if f5 {
                d.f5()
            } else {
                d.show("settings", 4)
            }
            d.f5();
            let reads = commands(&mut d);
            assert_eq!(reads.iter().filter(|&&r| r == failed).count(), 1);
            if failed == Describe {
                d.complete(Describe, golden("describe"), 5);
                assert_eq!(commands(&mut d), [Settings]);
            }
            d.complete(Settings, golden("settings"), 6);
            assert!(!d.busy.waiting() && d.settings.is_some() && !d.settings_failed);
            d.show("settings", 7);
            d.f5();
            assert!(
                commands(&mut d)
                    .iter()
                    .all(|r| !matches!(r, Describe | Settings))
            );
        }
    }
}
#[test]
fn f5_reads_no_settings_beside_an_action_under_way() {
    let mut d = Data {
        page: "settings".into(),
        settings_failed: true,
        schema: Some(vec![]),
        ..Default::default()
    };
    for settings in [None, Some(Map::new())] {
        d.settings = settings;
        for waits in [true, false] {
            d.busy.change(false, waits);
            d.f5();
            assert_eq!(commands(&mut d).contains(&Settings), !waits);
        }
        d.complete(Settings, Err(Error::Lost), 1);
    }
}
#[test]
fn a_message_saved_while_the_dashboard_was_read_outlives_that_answer_alone() {
    let mut d = Data::default();
    let saved = |d: &Data| d.saved_messages.get("t").map(|(text, _)| text.clone());
    d.ask(Dashboard);
    d.message_saved("t", Some("A".into()));
    d.complete(Dashboard, golden("dashboard"), 1);
    assert_eq!(saved(&d), Some(Some("A".into())), "it was asked for before");
    d.ask(Dashboard);
    d.complete(Dashboard, golden("dashboard"), 2);
    assert_eq!(saved(&d), None);
    // Saved with none on the way, the next one knows it.
    d.message_saved("t", None);
    assert_eq!(saved(&d), Some(None));
    d.ask(Dashboard);
    d.complete(Dashboard, golden("dashboard"), 3);
    assert_eq!(saved(&d), None);
}
#[test]
fn lifecycle_observe_commits_only_the_stamp_it_read() {
    let mut d = Data::new();
    d.settings = Some(Map::new());
    for (stamp, success) in [(1, false), (1, true), (2, true)] {
        d.tick(0, stamp, false);
        d.tick(0, stamp, false);
        assert!(commands(&mut d).contains(&Observe));
        d.complete(
            Observe,
            if success {
                golden("settings")
            } else {
                Err(Error::Lost)
            },
            0,
        );
    }
    d.tick(0, 2, false);
    d.tick(0, 2, false);
    assert!(!commands(&mut d).contains(&Observe));
}

pub(crate) fn good(s: &str) -> Answer {
    Ok(Reply::read(json::from_str(s).unwrap()).unwrap())
}
fn commands(d: &mut Data) -> Vec<Read> {
    d.drain().into_iter().map(|(r, _)| r).collect()
}
pub(crate) fn golden(file: &str) -> Answer {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/golden/bridge")
        .join(format!("{file}.json"));
    let file = json::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .into_object()
        .unwrap();
    let Value::Array(cases) = &file["cases"] else {
        panic!()
    };
    let Value::Object(m) = &cases[0] else {
        panic!()
    };
    Ok(Reply::read(m["reply"].clone()).unwrap())
}

#[test]
fn opening_orders_and_lazy_settings() {
    for (page, reads) in [
        ("overview", vec![Dashboard]),
        ("pending", vec![Dashboard]),
        ("history", vec![Dashboard]),
        ("statistics", vec![Statistics, Dashboard]),
        (
            "diagnostics",
            vec![Plugin, Access, Host, Compatibility, Dashboard],
        ),
        ("settings", vec![]),
    ] {
        let mut d = Data::new();
        assert_eq!(commands(&mut d), [Strings]);
        d.complete(Strings, golden("strings"), 0);
        assert!(d.words.is_some());
        d.load(page, "general", 1, 0);
        assert_eq!(commands(&mut d), [vec![Describe], reads].concat());
        assert!(d.busy.waiting());
        d.complete(Describe, golden("describe"), 1);
        assert_eq!(commands(&mut d), [Settings]);
        d.complete(Settings, golden("settings"), 2);
        assert!(!d.settings_failed && !d.busy.waiting());
        if page == "settings" {
            d.building_on_screen();
            assert_eq!(commands(&mut d), [Status]);
        }
        d.editors_ready();
        if page == "settings" {
            assert_eq!(commands(&mut d), [Power, Status]);
            assert!(d.busy.reading_card() && !d.busy.waiting());
            d.select_section("advanced");
            assert_eq!(commands(&mut d), [Homes]);
        } else {
            assert_eq!(commands(&mut d), [Status])
        }
    }
}

#[test]
fn age_tick_f5_and_settings_file() {
    let mut d = Data::new();
    d.complete(Dashboard, golden("dashboard"), 10);
    assert!(d.snapshot.is_some());
    d.drain();
    d.show("history", 2009);
    assert!(d.drain().is_empty());
    d.show("statistics", 2010);
    let out = d.drain();
    assert_eq!(out[0].1.argument, r#"{"days":7}"#);
    assert_eq!(out[1].0, Dashboard);
    d.complete(Statistics, golden("statistics"), 2020);
    d.complete(Dashboard, golden("dashboard"), 2021);
    for t in 1..=5 {
        d.tick(t * 1000, 0, false)
    }
    assert_eq!(commands(&mut d), [Dashboard, Statistics]);
    d.complete(Dashboard, golden("dashboard"), 5500);
    d.show("settings", 6000);
    d.settings = Some(Map::new());
    for t in 6..=10 {
        d.tick(t * 1000, 1, false)
    }
    assert_eq!(commands(&mut d), [Observe, Failure]);
    d.f5();
    assert_eq!(commands(&mut d), [Dashboard]);
}

#[test]
fn one_follow_up_drops_stale_results() {
    let mut d = Data::new();
    d.show("statistics", 0);
    d.drain();
    d.after_change();
    d.after_change();
    d.period(Some(30));
    d.period(None);
    d.f5();
    assert!(d.drain().is_empty());
    d.complete(Dashboard, golden("dashboard"), 1);
    d.complete(Statistics, golden("statistics"), 1);
    assert!(d.snapshot.is_none() && !d.results.contains_key(&Statistics));
    let out = d.drain();
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].0, Dashboard);
    assert_eq!(out[1].1.argument, "{}");
}

#[test]
fn independent_parts_and_a_whole_failure() {
    let mut d = Data::new();
    d.complete(Dashboard,good(r#"{"ok":true,"status":{"enabled":true,"upgrade_pending":true,"managed":["DisableUpdateCheck"]},"history_error":"x","week_error":"y","pending":[{"code":"waiting_usage","eligible_at":42.5},{"code":"scheduled","eligible_at":2},{"code":"other"}]}"#),1);
    assert_eq!(d.unreadable(), "diag.upgrade_pending");
    assert_eq!(
        d.counts(),
        Some(Counts {
            waiting: 2,
            running: 0,
            next: Some(2.)
        })
    );
    assert!(!d.busy.update());
    d.complete(
        Dashboard,
        good(r#"{"ok":true,"status_error":"x","pending_error":"y","history":[],"week":{}}"#),
        2,
    );
    assert_eq!(d.enabled, Some(true));
    assert_eq!(d.counts(), None);
    assert!(matches!(d.snapshot.as_ref().unwrap().history, Part::Got(_)));
    d.complete(Statistics, golden("statistics"), 2);
    assert!(d.results.contains_key(&Statistics));
    d.complete(Power, good(r#"{"ok":true,"result":{"x":1}}"#), 2);
    d.complete(Power, Err(Error::Lost), 3);
    d.complete(Dashboard, Err(Error::Timeout), 3);
    assert!(d.enabled.is_none() && d.snapshot.is_none() && !d.snapshot_wait);
    assert!(!d.results.contains_key(&Statistics));
    assert!(d.results.contains_key(&Power));
    d.complete(Describe, Err(Error::Lost), 4);
    assert!(d.settings_failed && !d.loading(Settings));
}

#[test]
fn preview_and_live_compatibility_expire_independently() {
    let mut d = Data::new();
    d.drain();
    d.schedule_preview(0, "a".into());
    d.schedule_preview(50, "b".into());
    d.preview_due(399);
    assert!(d.drain().is_empty());
    d.preview_due(400);
    assert_eq!(d.drain()[0].1.argument, "b");
    d.schedule_preview(410, "c".into());
    d.preview_due(760);
    d.complete(Preview(1), good(r#"{"ok":true,"result":{}}"#), 770);
    assert!(!d.results.contains_key(&Preview(0)));
    d.live_compatibility = Some((0, Map::new()));
    d.complete(Compatibility, Err(Error::Lost), 4_499_999);
    assert!(d.live_compatibility.is_some());
    d.complete(Compatibility, Err(Error::Lost), 4_500_000);
    assert!(d.live_compatibility.is_none());
}

#[test]
fn busy_is_counted_and_acknowledgment_is_throttled() {
    let mut d = Data::new();
    d.drain();
    d.busy.change(false, true);
    d.busy.change(false, true);
    d.busy.change(false, false);
    assert!(!d.busy.start());
    d.busy.change(false, false);
    d.busy.change(false, false);
    assert!(d.busy.start());
    d.unseen = (true, false);
    d.failure_through = 100.;
    d.tick(0, 0, false);
    assert!(d.drain().is_empty());
    d.active = true;
    d.tick(1, 0, false);
    assert_eq!(commands(&mut d), [Seen]);
    d.complete(Seen, Err(Error::Lost), 1);
    d.tick(10000, 0, false);
    assert_eq!(commands(&mut d), [Failure]);
    d.tick(10001, 0, false);
    assert_eq!(commands(&mut d), [Seen]);
}

#[test]
fn only_the_next_status_releases_the_settings_error() {
    use crate::hero::{Hero, word};
    let mut d = Data::new();
    d.complete(Dashboard, golden("dashboard"), 1);
    d.complete(
        Describe,
        good(r#"{"ok":false,"error":"busy","error_code":"busy"}"#),
        2,
    );
    let h = Hero::read("en", &d, 1.);
    assert_eq!(h.headline, word("en", "settings.load_failed"));
    assert_eq!(h.detail, "busy");
    d.complete(Failure, golden("status"), 3);
    assert_eq!(Hero::read("en", &d, 1.), h);
    d.complete(Status, golden("status"), 4);
    assert_ne!(Hero::read("en", &d, 1.).headline, h.headline);
    assert!(d.separate_status);
    d.complete(Dashboard, golden("dashboard"), 5);
    assert!(!d.separate_status);
    assert!(d.settings_failed);
    let mut d = Data::new();
    d.complete(Status, Err(Error::Lost), 0);
    assert_eq!(
        Hero::read("en", &d, 0.).headline,
        word("en", "status.unavailable")
    );
}

#[test]
fn mend_sleep_ends_at_the_last_preview_deadline() {
    use std::time::Duration;
    let ms = Duration::from_millis;
    let mut d = Data::new();
    d.schedule_preview(10, "old".into());
    d.schedule_preview(40, "new".into());
    assert_eq!(d.wait(ms(1000), ms(90)), ms(300));
    assert_eq!(d.wait(ms(100), ms(90)), ms(10));
    assert!(d.wait(ms(1000), ms(400)).is_zero());
    d.preview_due(400);
    assert_eq!(d.wait(ms(1000), ms(400)), ms(600));
}

#[test]
fn first_hour_failed_strings_retry_until_loaded() {
    let mut d = Data::new();
    d.drain();
    d.complete(Strings, Err(Error::Lost), 1);
    for n in 1..=10 {
        d.tick(n * 1000, 0, false);
    }
    assert_eq!(
        commands(&mut d).iter().filter(|&&r| r == Strings).count(),
        1
    );
    d.complete(Strings, golden("strings"), 11000);
    for n in 12..=21 {
        d.tick(n * 1000, 0, false);
    }
    assert!(!commands(&mut d).contains(&Strings));
}

#[test]
fn first_hour_partial_read_preserves_tray_request() {
    let mut d = Data::new();
    d.page = "pending".into();
    d.queued_row = Some("requested".into());
    d.complete(
        Dashboard,
        good(r#"{"ok":true,"status_error":"x","pending_error":"y","history":[],"week":{}}"#),
        1,
    );
    assert!(d.snapshot.is_some() && d.row_request.is_none());
    d.complete(Dashboard, golden("dashboard"), 2);
    assert_eq!(d.row_request.as_deref(), Some("requested"));
    assert_eq!(d.row_generation, 1);
}

#[test]
fn first_hour_edit_invalidates_preview_before_debounce() {
    let mut d = Data::default();
    d.schedule_preview(0, "a".into());
    d.preview_due(350);
    let first = d.drain()[0].0;
    d.schedule_preview(355, "b".into());
    d.complete(first, good(r#"{"ok":true,"result":{}}"#), 360);
    assert!(!d.results.contains_key(&Preview(0)));
}

#[test]
fn editor_reads_request_real_settings_even_on_retry() {
    let mut d = Data::new();
    for read in [Dashboard, Status, Failure] {
        d.ask(read);
        let (_, call) = d.drain().into_iter().find(|(r, _)| *r == read).unwrap();
        assert_eq!(call.argument, r#"{"editing":true}"#);
    }
    d.settings = Some(Map::new());
    d.ask(Settings);
    for read in [Settings, Observe, Observe] {
        if read == Observe {
            d.tick(0, 1, false);
            d.tick(0, 1, false);
        }
        let (_, call) = d.drain().into_iter().find(|(r, _)| *r == read).unwrap();
        assert_eq!(call.argument, r#"{"editing":true}"#);
        d.complete(read, Err(Error::Lost), 0);
    }
}

#[test]
fn seen_is_bounded_before_the_request_waits_in_the_queue() {
    let mut d = Data::new();
    d.active = true;
    d.complete(Dashboard,good(r#"{"ok":true,"status":{"failure_unseen":true,"failure_through":201.5},"pending":[],"history":[],"week":{}}"#),1);
    d.active = false;
    d.complete(
        Failure,
        good(r#"{"ok":true,"status":{"unconfirmed_unseen":true,"failure_through":202}}"#),
        2,
    );
    let (_, call) = d.drain().into_iter().find(|(r, _)| *r == Seen).unwrap();
    assert_eq!(call.argument, r#"{"through":201.5}"#);
    d.complete(Seen, good(r#"{"ok":true}"#), 3);
    d.complete(
        Failure,
        good(r#"{"ok":true,"status":{"failure_unseen":true}}"#),
        4,
    );
    d.active = true;
    d.tick(12000, 0, false);
    assert!(d.unseen.0 && !commands(&mut d).contains(&Seen));
}
