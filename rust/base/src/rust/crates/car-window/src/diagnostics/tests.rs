use super::*;
use crate::{
    bridge::{Error, Mode},
    data::tests::golden,
    hero::word,
    page::{Book, Fact},
    pages::{
        STANDARD,
        statistics::audit::{check, matrix, matrix_one, mount, update},
    },
};
use car_machine::json;
use car_surface::wire::Reply;
use car_ui::{controls::Control, tree::Widget};

fn start() -> Data {
    let mut d = Data::new();
    d.drain();
    d.still_shift = Some(0.);
    d.now = 1800000000.;
    d.show("diagnostics", 0);
    d
}
fn deliver(d: &mut Data, r: Read, body: &str) {
    d.complete(
        r,
        Ok(Reply::read(json::from_str(body).unwrap()).unwrap()),
        0,
    );
}
const CHANGED: &str = r#"{"ok":true,"status":{"version":"0.6.29-beta.3","enabled":false,"watcher_running":false,"startup_enabled":true,"upgrade_pending":true,"managed":["DisableAutoResume","DisableUpdateCheck"],"watcher":{"memory_peak":1,"memory_now":1048577,"ended":"memory_guard","ended_at":1799999880,"engine_state":"unknown","self_check":{"blocked":"recovery_blocked:held_elsewhere","unknown_error":{"code":"responseStreamConnectionFailedOnRetry","count":999999},"unknown_label":{"text":"Example label"},"layout_untested":"123456.123456.123456-beta.999","updated_from":"123456.123456.123456-beta.999"}}},"week":{},"history":[],"pending":[]}"#;
fn full(d: &mut Data) {
    deliver(d, Read::Dashboard, CHANGED);
    deliver(
        d,
        Read::Access,
        r#"{"ok":true,"result":{"access":"shared"}}"#,
    );
    deliver(
        d,
        Read::Plugin,
        r#"{"ok":true,"result":{"matches":false,"copy":"standard"}}"#,
    );
    deliver(
        d,
        Read::Host,
        r#"{"ok":true,"result":{"bridge":{"state":"inside","app":"Example B"},"watcher":{"state":"inside","app":"Example A"}}}"#,
    );
}
#[test]
fn four_reads_in_order_no_live_check_and_no_pile_up() {
    let mut d = start();
    let reads = [
        Read::Plugin,
        Read::Access,
        Read::Host,
        Read::Compatibility,
        Read::Dashboard,
    ];
    for (r, c) in d.drain() {
        assert_eq!(c, crate::bridge::Call::read(r.command()))
    }
    d.f5();
    assert!(d.drain().is_empty());
    for r in reads {
        d.complete(r, golden(r.command()), 0)
    }
    assert!(!d.busy.waiting());
    d.show("diagnostics", 1);
    assert_eq!(
        d.drain().iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        &reads[..4]
    );
    for r in reads {
        d.complete(r, Err(Error::Lost), 1)
    }
    d.f5();
    assert_eq!(
        d.drain().iter().map(|(r, _)| *r).collect::<Vec<_>>(),
        [
            Read::Dashboard,
            Read::Plugin,
            Read::Access,
            Read::Host,
            Read::Compatibility
        ]
    );
}
#[test]
fn health_words_preserve_only_reported_facts() {
    let mut d = start();
    full(&mut d);
    let mut h = Health::default();
    let read = |h: &mut Health, d: &Data| {
        h.read(
            &Words {
                locale: "en",
                data: d,
            },
            None,
            &Default::default(),
        )
    };
    read(&mut h, &d);
    assert_eq!(h.values[0], "v0.6.29-beta.3");
    assert_eq!(h.values[7..9], ["2 MB", "2 MB"]);
    assert!(h.values[1].contains("07:58"));
    assert!(h.values[4].ends_with("(DisableAutoResume, DisableUpdateCheck)"));
    assert_eq!(h.values[6], word("en", "diag.update_managed"));
    assert!(h.notes.iter().all(|s| !s.is_empty()));
    assert_eq!(h.notes[4].lines().count(), 5);
    assert!(h.notes[4].contains("Example label"));
    assert_eq!(
        h.values[11],
        "the watcher runs inside Example A\r\nthis window runs inside Example B"
    );
    assert!(h.notes[3].contains("Example A"));
    deliver(
        &mut d,
        Read::Dashboard,
        r#"{"ok":true,"status_error":"x","pending":[],"history":[],"week":{}}"#,
    );
    let prior = h.clone();
    read(&mut h, &d);
    assert_eq!(h, prior);
    d.complete(Read::Dashboard, Err(Error::Lost), 2);
    read(&mut h, &d);
    assert_eq!(h.values[1], word("en", "diag.unknown"));
    assert_eq!(h.values[5], "-");
    assert_eq!(h.values[7..9], ["-", ""]);
    assert_eq!(h.values[10], "-");
    for r in READS {
        d.complete(r, golden(r.command()), 3)
    }
    d.complete(Read::Dashboard, golden("dashboard"), 3);
    read(&mut h, &d);
    assert!(h.values[8].is_empty());
    assert_eq!(h.values[11], word("en", "diag.no"));
    assert!(h.notes[1..4].iter().all(String::is_empty));
}
#[test]
fn hunt_compatibility_can_refresh_again_after_a_busy_flush() {
    let mut d = start();
    d.drain();
    let mut book = Book::default();
    book.page(STANDARD[4]);
    book.deliver("diagnostics", Message::Press("diag.compat_refresh"), &d);
    d.busy.change(false, true);
    book.flush(&mut d, 0);
    d.drain();
    d.busy.change(false, false);
    book.deliver("diagnostics", Message::Press("diag.compat_refresh"), &d);
    book.flush(&mut d, 1);
    assert!(d.drain().iter().any(|(_, c)| c.command == "compat-refresh"));
}

#[test]
fn start_uses_the_header_status_once_and_tools_keep_their_own_questions() {
    let mut d = start();
    d.drain();
    full(&mut d);
    let mut book = Book::default();
    assert_eq!(
        crate::hero::Hero::read("en", &d, d.now).light.name(),
        "idle"
    );
    book.page(STANDARD[4]);
    for key in [
        "action.pick_version",
        "action.stop_watcher",
        "action.stop_watcher",
    ] {
        book.deliver("diagnostics", Message::Press(key), &d);
        book.flush(&mut d, 0);
    }
    let mut calls = d.drain();
    assert_eq!(calls.len(), 1);
    let (Read::Page(id), call) = calls.pop().unwrap() else {
        panic!()
    };
    assert_eq!(call.command, "start-watcher");
    let hero = crate::hero::Hero::read("en", &d, d.now);
    assert_eq!(hero.light.name(), "checking");
    assert_eq!(hero.headline, "Starting the watcher...");
    assert_eq!(call.mode, Mode::Once);
    book.reply(id, golden("start-watcher"), &mut d);
    book.flush(&mut d, 1);
    assert_eq!(d.drain()[0].0, Read::Status);
    d.complete(Read::Status, golden("status"), 2);
    assert!(!stopped(&d));
    let mut out = vec![];
    for i in [5, 6, 7, 8, 9] {
        book.page(STANDARD[4])
            .receive(Message::Press(BUTTONS[i]), &d, &mut out)
    }
    assert!(matches!(
        &out[..],
        [
            Effect::Tool("logs", _),
            Effect::Tool("demo", _),
            Effect::Tool("detection-check", _),
            Effect::Tool("own-report", _)
        ]
    ));
}
#[test]
fn the_host_and_state_folder_facts_explain_only_a_reported_problem() {
    let mut d = start();
    let mut h = Health::default();
    for (ws, bs, key, note) in [
        ("outside", "outside", "diag.no", false),
        ("not_running", "outside", "diag.no", false),
        ("outside", "unknown", "diag.unknown", false),
        ("inside", "unknown", "diag.host_app.watcher", true),
        ("outside", "inside", "diag.host_app.window", true),
        ("inside", "inside", "diag.host_app.both", true),
    ] {
        deliver(
            &mut d,
            Read::Host,
            &format!(
                r#"{{"ok":true,"result":{{"bridge":{{"state":"{bs}","app":"Example"}},"watcher":{{"state":"{ws}","app":"Example"}}}}}}"#
            ),
        );
        for access in [
            "codex_sandbox",
            "owner_only",
            "shared",
            "unknown",
            "other",
            "",
            "null",
        ] {
            let value = if access == "null" {
                "null".to_owned()
            } else {
                format!(r#""{access}""#)
            };
            deliver(
                &mut d,
                Read::Access,
                &format!(r#"{{"ok":true,"result":{{"access":{value}}}}}"#),
            );
            let w = Words {
                locale: "en",
                data: &d,
            };
            h.read(&w, Some("test"), &Default::default());
            assert_eq!(h.values[11], w.field(key, "app", "Example"));
            let expected = if note {
                w.field("diag.host_app_note", "app", "Example")
            } else {
                String::new()
            };
            assert_eq!(h.notes[3], expected);
            let access = if matches!(access, "other" | "" | "null") {
                "unknown"
            } else {
                access
            };
            assert_eq!(h.values[9], w.s(&format!("diag.state_access.{access}")));
            assert_eq!(
                h.notes[2],
                if access == "shared" {
                    w.s("diag.state_shared_note")
                } else {
                    String::new()
                }
            );
            assert_eq!(h.values[6], "test")
        }
    }
}
#[test]
fn diagnostics_audit_all_catalogs_lights_designs_scales_and_changes() {
    matrix(|l, skin, _| {
        let mut d = start();
        let (mut s, mut b) = mount(l, &d);
        let id = s.nodes.id("diag.watcher").unwrap();
        let wait = s.tree.get::<Fact>(id).unwrap().wait.clone();
        assert!(wait.borrow().waiting());
        check(&s, l, skin);
        full(&mut d);
        update(&mut s, &mut b, l, &d);
        check(&s, l, skin);
        assert!(!wait.borrow().waiting());
        let button = |key| {
            s.tree
                .get::<Spoken<Button>>(s.nodes.id(key).unwrap())
                .unwrap()
        };
        assert_eq!(button(BUTTONS[4]).name(), word(l.locale, "action.start"));
        assert!(!button(BUTTONS[2]).0.touch().is_ready());
        assert!(!button(BUTTONS[7]).0.touch().is_ready());
        assert!(s.tree.page(s.page).unwrap().extents().overflows());
        assert!(s.tree.pixels(s.nodes.id("diag.memory_now").unwrap()).h > 0);
    });
}

#[test]
fn mend_demo_visits_both_lists_and_retires() {
    crate::actions::tests::matrix(false, |layout, _, _| {
        use crate::actions::tests::{list, mount};
        let mut d = start();
        d.drain();
        full(&mut d);
        d.drain();
        let mut book = Book::default();
        let _ = mount(layout, &d, &mut book);
        book.send(Message::Press("action.demo"), &d);
        book.flush(&mut d, 0);
        let (Read::Page(id), c) = d.drain().pop().expect("demo call") else {
            panic!()
        };
        assert_eq!(c.command, "demo");
        book.reply(id, golden("demo"), &mut d);
        book.flush(&mut d, 0);
        let rows = r#"[{"interruption_id":"a","thread_id":"t1","code":"scheduled","name":"First"},
                        {"interruption_id":"b","thread_id":"t2","code":"scheduled","name":"Second"}]"#;
        let body = CHANGED
            .replace(r#""pending":[]"#, &format!(r#""pending":{rows}"#))
            .replace(r#""history":[]"#, &format!(r#""history":{rows}"#));
        deliver(&mut d, Read::Dashboard, &body);
        for (page, seconds) in [("pending", 0), ("history", 60), ("history", 60)] {
            if seconds > 0 {
                d.now += 60.;
                book.send(Message::Tick, &d);
                book.flush(&mut d, 0);
            }
            assert_eq!(d.page, page);
            let s = mount(layout, &d, &mut book);
            if d.now >= 1800000120. {
                assert_eq!(
                    list(&s)
                        .rows()
                        .iter()
                        .map(|r| r.key.as_str())
                        .collect::<Vec<_>>(),
                    ["a", "b"]
                );
                continue;
            }
            let items = list(&s).rows();
            assert_eq!(items.len(), 3);
            let sample = if page == "pending" { 2 } else { 0 };
            assert_eq!(items[sample].switch, None);
            assert_eq!(items[sample].key, list(&s).selected().unwrap().key);
            let start = usize::from(page == "history");
            assert_eq!(
                [items[start].key.as_str(), items[start + 1].key.as_str()],
                ["a", "b"]
            );
            assert_eq!(
                list(&s).selected().unwrap().cells[0],
                d.word("en", "demo.conversation")
            );
            if page == "pending" {
                let note = s
                    .tree
                    .get::<car_ui::tree::Label>(s.nodes.id("pending.note").unwrap())
                    .unwrap();
                assert!(note.name().contains(&d.word("en", "demo.no_card")));
                book.send(Message::Press("pending.cancel_recovery"), &d);
                book.flush(&mut d, 0);
                assert!(book.dialogs.is_empty());
            }
        }
    })
}

/// QuietEditionTests.test_the_window_names_no_standard_edition: beside the version, and on the pill.
#[test]
fn only_an_advanced_edition_is_named() {
    use crate::hero::Hero;
    use crate::page::Label;
    for locale in ["en", "ko"] {
        for (edition, named) in [
            ("", None),
            ("standard", None),
            ("advanced", Some("edition.advanced")),
            ("advanced_not_loaded", Some("edition.advanced_not_loaded")),
        ] {
            let mut d = start();
            let body = CHANGED.replace(
                r#""enabled":false"#,
                &format!(r#""edition":"{edition}","enabled":false"#),
            );
            deliver(&mut d, Read::Dashboard, &body);
            let word = named.map(|key| word(locale, key));
            let mut h = Health::default();
            let w = Words { locale, data: &d };
            h.read(&w, None, &Default::default());
            assert_eq!(h.values[0], "v0.6.29-beta.3");
            assert_eq!(h.edition, word, "{locale} {edition}");
            assert_eq!(Hero::read(locale, &d, d.now).edition, word);
            matrix_one(locale, |l, _, _| {
                let (s, _) = mount(l, &d);
                let fact = s.tree.get::<Fact>(s.nodes.id("diag.version").unwrap());
                let label: &Label = &fact.unwrap().label;
                let runs = word.as_deref().map(|w| ("v0.6.29-beta.3", w));
                assert_eq!(label.runs(), runs);
                let whole = runs.map_or("v0.6.29-beta.3".into(), |(v, e)| format!("{v} {e}"));
                assert_eq!(fact.unwrap().name(), whole, "a screen reader hears both");
            });
        }
    }
}

/// tests/test_gui_diagnostics_watcher_button.py.
#[test]
fn the_watcher_button_offers_the_other_state_and_waits_while_something_is_in_flight() {
    for locale in ["en", "ko"] {
        matrix_one(locale, |l, _, _| {
            let mut d = start();
            let (mut s, mut b) = mount(l, &d);
            let button = |s: &crate::header::Shell| {
                let id = s.nodes.id(BUTTONS[4]).unwrap();
                let face = s.tree.get::<Spoken<Button>>(id).unwrap();
                (face.name().to_owned(), face.0.touch().is_ready())
            };
            for running in [true, false, true, false] {
                deliver(
                    &mut d,
                    Read::Dashboard,
                    &CHANGED.replace(
                        r#""watcher_running":false"#,
                        &format!(r#""watcher_running":{running}"#),
                    ),
                );
                let offered = word(
                    locale,
                    if running {
                        "action.stop_watcher"
                    } else {
                        "action.start"
                    },
                );
                update(&mut s, &mut b, l, &d);
                assert_eq!(button(&s), (offered.clone(), true));
                d.busy.change(false, true);
                assert!(d.busy.waiting());
                let mut light = Data::new();
                let answer = format!(
                    r#"{{"ok":true,"status":{{"watcher_running":{running},"enabled":true}},"pending":[],"week":{{}},"history":[]}}"#
                );
                deliver(&mut light, Read::Dashboard, &answer);
                for busy in [false, true, false] {
                    light.busy.change(false, busy);
                    let hero = crate::hero::Hero::read(locale, &light, 0.);
                    let expected = match (running, busy) {
                        (false, _) => "idle",
                        (true, true) => "checking",
                        (true, false) => "monitoring",
                    };
                    assert_eq!(hero.light.name(), expected);
                }
                update(&mut s, &mut b, l, &d);
                assert_eq!(
                    button(&s),
                    (offered.clone(), false),
                    "an action is in flight"
                );
                d.busy.change(false, false);
                update(&mut s, &mut b, l, &d);
                assert_eq!(button(&s), (offered.clone(), true));
                d.busy.starting = true;
                update(&mut s, &mut b, l, &d);
                assert_eq!(button(&s), (offered.clone(), false), "it is starting");
                d.busy.starting = false;
                update(&mut s, &mut b, l, &d);
                assert_eq!(button(&s), (offered, true));
            }
        });
    }
}

#[test]
fn current_memory_disappears_and_never_exceeds_the_displayed_peak() {
    let mut d = start();
    let mut h = Health::default();
    for (reply, expected) in [
        (None, ["-", ""]),
        (Some(CHANGED.to_owned()), ["2 MB", "2 MB"]),
        (Some(CHANGED.replace("1048577", "0")), ["1 MB", ""]),
        (
            Some(CHANGED.replace("1048577", "1048576")),
            ["1 MB", "1 MB"],
        ),
        (
            Some(CHANGED.replace(r#","memory_now":1048577"#, "")),
            ["1 MB", ""],
        ),
    ] {
        if let Some(body) = reply {
            deliver(&mut d, Read::Dashboard, &body);
        }
        let w = Words {
            locale: "en",
            data: &d,
        };
        h.read(&w, None, &Default::default());
        assert_eq!(&h.values[7..=8], expected);
    }
}

#[test]
fn changed_header_and_diagnostic_words_fit_and_reject_a_four_hundred_letter_word() {
    use car_ui::tree::Label;

    matrix(|layout, skin, _| {
        let mut d = start();
        let status = CHANGED
            .replace(r#""upgrade_pending":true"#, r#""upgrade_pending":false"#)
            .replace(r#""watcher_running":false"#, r#""watcher_running":true"#);
        deliver(&mut d, Read::Dashboard, &status);
        let (mut shell, _) = mount(layout, &d);
        check(&shell, layout, skin);
        let header = shell.labels[1];
        let note = shell.nodes.id("diag.codex_note").unwrap();
        let cause = word(layout.locale, "overlay.codex_changed");
        let detail = shell.tree.get::<Label>(header).unwrap().name();
        assert!(detail.starts_with(&cause), "{detail:?} {cause:?}");
        let text = shell.tree.get::<Label>(note).unwrap().name();
        assert!(text.contains(&word(layout.locale, "selfcheck.held_elsewhere")));
        assert!(text.contains("Example label"));
        assert!(text.contains("responseStreamConnectionFailedOnRetry"));
        assert_eq!(text.matches("123456.123456.123456-beta.999").count(), 2);
        for id in [header, note] {
            let available = shell.tree.pixels(id).w;
            assert!(available > 0);
            for canary in [false, true] {
                if canary {
                    shell
                        .tree
                        .change::<Label>(id, |l| l.set_text(&"W".repeat(400)));
                }
                let label = shell.tree.get::<Label>(id).unwrap();
                let widths = label.widths(&layout.measure);
                let need = layout.measure.up(if id == header {
                    widths.ideal
                } else {
                    widths.least
                });
                assert_eq!(
                    need > available,
                    canary,
                    "{} {} {need}/{available} {}",
                    layout.locale,
                    layout.room.scale,
                    label.name()
                );
            }
        }
    });
}

#[test]
fn only_diagnostics_dates_the_stop_and_the_tools_follow_the_watcher() {
    assert_eq!(
        &BUTTONS[4..9],
        &[
            "action.stop_watcher",
            "action.search_logs",
            "action.demo",
            "action.pick_version",
            "action.detection_check"
        ]
    );
    for (why, key) in [
        ("unexpected", "stopped_unexpectedly"),
        ("memory_guard", "stopped_memory_guard"),
    ] {
        let mut d = start();
        let status = format!(
            r#"{{"ok":true,"status":{{"watcher_running":false,"watcher":{{"ended":"{why}","ended_at":1799827200}}}},"week":{{}},"history":[],"pending":[]}}"#
        );
        deliver(&mut d, Read::Dashboard, &status);
        let w = Words {
            locale: "en",
            data: &d,
        };
        let mut h = Health::default();
        h.read(&w, Some("test"), &Default::default());
        assert_eq!(
            h.values[1],
            word("en", &format!("diag.{key}")).replace("{time}", "2027-01-13 08:00")
        );
    }
}

#[test]
fn while_waiting_speaks_the_whole_usage_line_only_while_available() {
    let mut d = start();
    let mut h = Health::default();
    let mut read = |d: &Data| {
        h.read(
            &Words {
                locale: "en",
                data: d,
            },
            None,
            &Default::default(),
        );
        h.values[10].clone()
    };
    let reply = r#"{"ok":true,"status":{"watcher_running":true,"watcher":{"awake_since":1799999900,"usage":{"read_at":1799999993,"windows":[{"window_minutes":300,"used_percent":99.9,"reset_at":1800000400}]}}},"pending":[],"history":[],"week":{}}"#;
    deliver(&mut d, Read::Dashboard, reply);
    let line = read(&d);
    let usage = "Codex usage, read 7s ago: 5-hour 1% left, resets 08:06";
    assert!(line.ends_with(&format!("07:58 · {usage}")), "{line}");
    deliver(
        &mut d,
        Read::Dashboard,
        &reply.replace("true,\"watcher\"", "false,\"watcher\""),
    );
    assert_eq!(read(&d), usage);
    d.complete(Read::Dashboard, Err(Error::Lost), 2);
    assert_eq!(read(&d), "-");
}
