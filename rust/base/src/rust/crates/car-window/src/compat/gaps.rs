//! What tests/test_gui_compat.py, test_gui_compat_local.py and test_gui_skeleton.py held of the C# window's
//! compatibility card (ledger LED4).
use super::*;
use crate::{
    actions::tests::{matrix, mount, view},
    bridge::Error,
    header::Shell,
    page::{Book, Fact, Nodes},
};
use car_machine::json::Str;
use car_surface::wire::Refusal;
use car_ui::{
    chrome::Spoken,
    controls::{Control, button::Button},
    layout::{Kind, Style},
    theme::Token,
    tree::Widget,
};

const FACTS: [&str; 8] = [
    "compat.overall",
    "compat.engine",
    "compat.reported",
    "compat.local",
    "compat.server",
    "compat.route",
    "compat.checked",
    "compat.data",
];

fn map(s: &str) -> Map {
    car_machine::json::from_str(s)
        .unwrap()
        .into_object()
        .unwrap()
}
/// The watcher's report: every part, one of them not offered yet, the data bundled.
fn report() -> Map {
    let states = [
        "VERIFIED",
        "CHECKED",
        "COMPATIBLE",
        "FAILED_HERE",
        "INCOMPATIBLE",
        "UNKNOWN",
    ];
    let caps = model::ORDER
        .iter()
        .enumerate()
        .map(|(i, k)| {
            let reason = if *k == "goal_continuation" {
                "not_implemented"
            } else {
                "-"
            };
            format!(
                r#""{k}":{{"state":"{}","reason":"{reason}"}}"#,
                states[i % 6]
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    map(&format!(
        r#"{{"status":"ok","overall":"COMPATIBLE","engine":{{"version":"codex-cli 0.155.0"}},"checked_at":100,"data":{{"source":"bundled","bundled_sequence":41,"cache_sequence":9}},"reported":{{"state":"none_yet"}},"local":{{"state":"none_yet"}},"capabilities":{{{caps}}}}}"#
    ))
}
/// A card of its own, mounted as the page mounts it.
fn card(mut run: impl FnMut(&mut Compatibility, &mut Shell, &crate::header::Layout<'_>, Data)) {
    matrix(false, |layout, _, _| {
        let d = crate::actions::tests::data("diagnostics");
        let mut s = mount(layout, &d, &mut Book::default());
        let mut c = Compatibility::default();
        // Only the card's own names, so that the page's card is not the one asked.
        s.nodes = Nodes::default();
        let mut v = view(&mut s, &d, layout);
        let column = Style::of(Kind::Column {
            gap: 0.,
            place: car_ui::layout::Place::Fill,
        });
        let host = v.tree.add(v.host, column, None).unwrap();
        c.build(&mut v, host);
        run(&mut c, &mut s, layout, d)
    })
}

fn write(
    c: &mut Compatibility,
    s: &mut Shell,
    l: &crate::header::Layout<'_>,
    d: &Data,
    view_: &Map,
) {
    c.update(&mut view(s, d, l), Some(view_), true);
}
fn said(s: &Shell, key: &str) -> String {
    let id = s.nodes.id(key).unwrap();
    s.tree.get::<Fact>(id).unwrap().name().to_owned()
}
fn waiting(s: &Shell) -> [bool; 8] {
    FACTS.map(|k| {
        let id = s.nodes.id(k).unwrap();
        s.tree.get::<Fact>(id).unwrap().wait.borrow().waiting()
    })
}
fn ready(s: &Shell) -> bool {
    let id = s.nodes.id("diag.compat_refresh").unwrap();
    s.tree
        .get::<Spoken<Button>>(id)
        .unwrap()
        .0
        .touch()
        .is_ready()
}
fn english(d: &Data, key: &str) -> String {
    d.word("en", key)
}

#[test]
fn busy_looks_at_the_installers_lock_and_never_holds_it() {
    let name = format!("Local\\CodexAutoResume.Install-gaps-{}", std::process::id());
    let (held, holding) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let owner = name.clone();
    let installer = std::thread::spawn(move || {
        let gate = car_platform::sync::KeptMutex::new(&owner);
        gate.take().unwrap();
        held.send(()).unwrap();
        released.recv().unwrap();
        gate.give();
    });
    holding.recv().unwrap();
    assert!(!free_of(&name), "an installer holds it: busy");
    release.send(()).unwrap();
    installer.join().unwrap();
    assert!(free_of(&name));
    // It was only looked at: an installation that starts now is not turned away.
    let gate = car_platform::sync::KeptMutex::new(&name);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            assert!(gate.take().is_ok(), "still held by the look");
            gate.give();
        });
    });
}

#[test]
fn unavailable_blames_nobody_it_cannot_name() {
    let d = Data::new();
    for &locale in car_words::l10n::LOCALES {
        let said = d.lookup(locale, "diag.compat_unavailable").unwrap();
        assert!(!said.contains("GitHub"), "{locale}: {said}");
    }
    assert_eq!(
        english(&d, "diag.compat_unavailable"),
        "The compatibility data could not be fetched, so nothing was changed."
    );
}

#[test]
fn a_card_read_from_the_watchers_report() {
    card(|c, s, layout, d| {
        write(c, s, layout, &d, &report());
        assert_eq!(
            said(s, "compat.overall"),
            english(&d, "compat.state.COMPATIBLE")
        );
        assert_eq!(said(s, "compat.engine"), "codex-cli 0.155.0");
        assert_eq!(
            said(s, "compat.data"),
            format!("{}, #41", english(&d, "compat.source.bundled"))
        );
        // Two lists side by side, the registry's order, the part not offered yet left out.
        let offered: Vec<_> = model::ORDER
            .iter()
            .enumerate()
            .filter(|(_, k)| **k != "goal_continuation")
            .collect();
        let rows: Vec<_> = offered
            .iter()
            .map(|(i, k)| {
                format!(
                    "{}: {}",
                    english(&d, &format!("compat.capability.{k}")),
                    english(&d, &format!("compat.state.{}", model::STATES[i % 6]))
                )
            })
            .collect();
        assert_eq!(rows.len(), 15);
        let column = |key| {
            let id = s.nodes.id(key).unwrap();
            s.tree
                .get::<gates::Gates>(id)
                .unwrap()
                .said()
                .help
                .to_string()
        };
        assert_eq!(column("compat.left"), rows[..8].join(", "));
        assert_eq!(column("compat.right"), rows[8..].join(", "));
        // Each part's own state, in its tone.
        let read = model::Report::read(
            &Words {
                locale: "en",
                data: &d,
            },
            Some(&report()),
            false,
        );
        for ((i, _), part) in offered.iter().zip(&read.parts) {
            let tone = match model::STATES[i % 6] {
                "FAILED_HERE" | "INCOMPATIBLE" => Token::Danger,
                "UNKNOWN" => Token::Paused,
                _ => Token::Success,
            };
            assert_eq!(part.tone, tone, "{}", part.label);
        }
    })
}

#[test]
fn an_update_checks_refresh_is_shown_as_the_buttons_is() {
    card(|c, s, layout, d| {
        let w = Words {
            locale: "en",
            data: &d,
        };
        let mut old = report();
        old.insert("checked_at".into(), Value::from(50));
        write(c, s, layout, &d, &old);
        let before = said(s, "compat.data");
        // Refused: nothing came in, so only the note changes.
        c.after_check(&w, "refused rollback", None);
        write(c, s, layout, &d, &old);
        assert_eq!(said(s, "compat.data"), before);
        let note = s.nodes.id("compat.note").unwrap();
        let noted = |s: &Shell| {
            s.tree
                .get::<crate::page::Label>(note)
                .unwrap()
                .name()
                .to_owned()
        };
        assert_eq!(
            noted(s),
            english(&d, "diag.compat_refused")
                .replace("{code}", "rollback")
                .replace("{reason}", &english(&d, "compat.refused.rollback"))
        );
        // Refreshed, with the watcher stopped: the live look is shown beside the note that says so.
        let live = map(&format!(
            r#"{{"status":"ok","live":true,"overall":"VERIFIED","checked_at":{},"data":{{"source":"cache","cache_sequence":7}}}}"#,
            d.now as i64
        ));
        c.after_check(&w, "refreshed 7", Some(&live));
        let refreshed = format!("{}, #7", english(&d, "compat.source.cache"));
        for _ in 0..2 {
            write(c, s, layout, &d, &old);
            assert_eq!(said(s, "compat.data"), refreshed);
            assert_eq!(
                noted(s),
                english(&d, "diag.compat_refreshed").replace("{sequence}", "7")
            );
        }
    })
}

#[test]
fn every_answer_is_said_as_itself() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    assert_eq!(
        model::said(&w, "refreshed", "12", None),
        english(&d, "diag.compat_refreshed").replace("{sequence}", "12")
    );
    for (code, key) in [
        ("from_the_future", "future"),
        ("duplicate_key", "invalid"),
        ("rollback", "rollback"),
        ("not_a_json_file", "unreadable"),
        ("write_failed", "not_saved"),
        ("from_newer_product", "newer"),
    ] {
        assert_eq!(
            model::said(&w, "refused", "?", Some(code)),
            english(&d, "diag.compat_refused")
                .replace("{code}", code)
                .replace("{reason}", &english(&d, &format!("compat.refused.{key}"))),
            "{code}"
        );
    }
    for outcome in ["unavailable", "incomplete", "failed", "busy"] {
        assert_eq!(
            model::said(&w, outcome, "?", None),
            english(&d, &format!("diag.compat_{outcome}")),
            "{outcome}"
        );
    }
    assert_eq!(
        model::said(&w, "something", "?", None),
        english(&d, "diag.compat_failed"),
        "a word it does not know is not a success"
    );
}

#[test]
fn the_bridges_answer_is_read_as_itself() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    let answered = |result: &str| -> crate::bridge::Answer {
        Ok(Reply::Ok(map(&format!(r#"{{"ok":true{result}}}"#))))
    };
    let refused_request = Ok(Reply::Refused(Refusal {
        error: Str::from("no"),
        error_code: Str::from("unknown_command"),
    }));
    let cases = [
        (
            answered(r#","result":{"answer":"refreshed","sequence":3}"#),
            "refreshed",
        ),
        (
            answered(r#","result":{"answer":"refused","reason":"rollback"}"#),
            "refused",
        ),
        (
            answered(r#","result":{"answer":"unavailable"}"#),
            "unavailable",
        ),
        (
            answered(r#","result":{"answer":"incomplete"}"#),
            "incomplete",
        ),
        (answered(r#","result":{"answer":"failed"}"#), "failed"),
        (answered(r#","result":{"answer":"unknown_word"}"#), "failed"),
        (answered(""), "failed"),
        (refused_request, "failed"),
        (Err(Error::Lost), "failed"),
    ];
    for (i, (answer, outcome)) in cases.into_iter().enumerate() {
        let mut c = Compatibility::default();
        let mut reads = Supplements::default();
        let mut out = vec![];
        c.refresh(&w, || true, &mut out);
        c.finish(&w, answer, &mut reads, &mut out);
        let expected = model::said(
            &w,
            outcome,
            if outcome == "refreshed" { "3" } else { "?" },
            (outcome == "refused").then_some("rollback"),
        );
        assert_eq!(c.note, expected, "{i} {outcome}");
    }
}

#[test]
fn the_registry_words_map_to_its_six_states() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    for (word, state) in [
        ("VERIFIED", "VERIFIED"),
        ("verified", "VERIFIED"),
        ("CHECKED", "CHECKED"),
        ("checked", "CHECKED"),
        ("FAILED_HERE", "FAILED_HERE"),
        ("failed_here", "FAILED_HERE"),
        ("COMPATIBLE", "COMPATIBLE"),
        ("structurally_compatible", "COMPATIBLE"),
        ("INCOMPATIBLE", "INCOMPATIBLE"),
        ("incompatible", "INCOMPATIBLE"),
        ("UNKNOWN", "UNKNOWN"),
        ("unknown", "UNKNOWN"),
        ("something", "UNKNOWN"),
        ("", "UNKNOWN"),
    ] {
        let view = map(&format!(r#"{{"status":"ok","overall":"{word}"}}"#));
        let read = model::Report::read(&w, Some(&view), false);
        assert_eq!(
            read.facts[0],
            english(&d, &format!("compat.state.{state}")),
            "{word}"
        );
    }
}

#[test]
fn the_button_waits_while_anything_else_is_in_flight() {
    card(|c, s, layout, mut d| {
        let report = report();
        write(c, s, layout, &d, &report);
        assert!(ready(s));
        // Another action of the window's.
        d.busy.change(false, true);
        write(c, s, layout, &d, &report);
        assert!(!ready(s));
        let mut out = vec![];
        let w = Words {
            locale: "en",
            data: &d,
        };
        assert!(!c.refresh(&w, || panic!("nothing is looked at"), &mut out));
        d.busy.change(false, false);
        write(c, s, layout, &d, &report);
        assert!(ready(s));
        // Installing, mending: the page says it may not be pressed.
        c.update(&mut view(s, &d, layout), Some(&report), false);
        assert!(!ready(s));
        // Its own refresh.
        let w = Words {
            locale: "en",
            data: &d,
        };
        c.refresh(&w, || true, &mut out);
        write(c, s, layout, &d, &report);
        assert!(!ready(s));
    })
}

#[test]
fn what_others_report_is_muted_lines_and_never_a_state() {
    card(|c, s, layout, d| {
        let skin = car_ui::paint::Skin::new(
            &car_platform::ui::Drawing::new().unwrap(),
            layout.theme.clone(),
        );
        let ink = |s: &Shell, key| {
            let id = s.nodes.id(key).unwrap();
            s.tree.get::<Fact>(id).unwrap().ink(&skin)
        };
        let muted = Some(skin.colour(Token::Secondary));
        for other in [Token::Success, Token::Danger, Token::Warning] {
            assert_ne!(muted, Some(skin.colour(other)));
        }
        for reported in [
            r#"{"state":"none_yet"}"#,
            r#"{"state":"reported","worked":3,"failed":1,"neither":1,"both":1}"#,
            r#"{"state":"rejected"}"#,
            r#"{"state":"something"}"#,
        ] {
            let mut view_ = report();
            view_.insert("reported".into(), Value::Object(map(reported)));
            view_.insert(
                "local".into(),
                Value::Object(map(
                    r#"{"state":"counted","recovered":4,"failed":0,"neither":1}"#,
                )),
            );
            write(c, s, layout, &d, &view_);
            for key in ["compat.reported", "compat.local"] {
                assert_eq!(ink(s, key), muted, "{key} {reported}");
            }
        }
        // The route is Codex's queue while both of its checks pass.
        let mut view_ = report();
        view_.insert(
            "checks".into(),
            Value::Object(map(
                r#"{"protocol_queue_add_method":"PASS","queue_flags":"PASS"}"#,
            )),
        );
        write(c, s, layout, &d, &view_);
        assert_eq!(said(s, "compat.route"), english(&d, "compat.route.queue"));
    })
}

#[test]
fn a_refresh_holds_every_value_in_its_bar_until_its_answer() {
    card(|c, s, layout, d| {
        let w = Words {
            locale: "en",
            data: &d,
        };
        let mut old = report();
        old.insert("checked_at".into(), Value::from(50));
        write(c, s, layout, &d, &old);
        assert_eq!(waiting(s), [false; 8]);
        let mut out = vec![];
        c.refresh(&w, || true, &mut out);
        write(c, s, layout, &d, &old);
        assert_eq!(waiting(s), [true; 8]);
        // The watcher's own report arriving in between ends nothing.
        write(c, s, layout, &d, &report());
        assert_eq!(waiting(s), [true; 8]);
        let mut reads = Supplements::default();
        c.finish(&w, Err(Error::Lost), &mut reads, &mut out);
        write(c, s, layout, &d, &report());
        assert_eq!(waiting(s), [false; 8]);
    })
}

#[path = "report_tests.rs"]
mod reports;

#[test]
fn card_boundary_diagnostics_mounts_with_the_products_button() {
    let local = matches!(car_brand::product_text!(local_card, ""), "yes");
    let offered = local || !car_brand::names::lacks("compatibility");
    let mut data = Data::new();
    data.diagnostics();
    assert_eq!(
        data.drain().iter().any(|(r, _)| *r == Read::Compatibility),
        offered
    );
    card(|c, s, layout, d| {
        assert_eq!(c.card.is_some(), offered);
        assert_eq!(
            s.nodes.id("diag.compat_refresh").is_some(),
            offered && (!local || matches!(car_brand::product_text!(card_refresh, ""), "yes"))
        );
        if offered {
            write(
                c,
                s,
                layout,
                &d,
                &map(
                    r#"{"rows":[{"label":"Local","value":"Data"}],"meanings":["one","two"],"notices":["1","2","3","4"]}"#,
                ),
            );
            assert_eq!(said(s, "compat.overall"), "Data");
            if local {
                let rows = vec![Value::Object(map(r#"{"label":"Local","value":"Ninth"}"#)); 9];
                write(
                    c,
                    s,
                    layout,
                    &d,
                    &Map::from_iter([
                        ("rows".into(), Value::Array(rows)),
                        (
                            "meanings".into(),
                            Value::Array(vec![Value::from("one"), Value::from("two")]),
                        ),
                    ]),
                );
                assert_eq!(said(s, "compat.additional"), "Ninth");
                if matches!(car_brand::product_text!(card_refresh, ""), "yes") {
                    let w = Words {
                        locale: "en",
                        data: &d,
                    };
                    let mut out = Vec::new();
                    c.refresh(&w, || true, &mut out);
                    let live = c.report.clone().unwrap();
                    write(c, s, layout, &d, &live);
                    assert!(!ready(s));
                    let id = s.nodes.id("compat.additional").unwrap();
                    assert!(s.tree.get::<Fact>(id).unwrap().wait.borrow().waiting());
                    c.finish(&w, Err(Error::Lost), &mut Supplements::default(), &mut out);
                    write(c, s, layout, &d, &live);
                    assert!(!s.tree.get::<Fact>(id).unwrap().wait.borrow().waiting());
                    assert_eq!(said(s, "compat.additional"), "Ninth");
                    assert_eq!(c.note, w.s("diag.compat_failed"));
                }
            }
            let id = s.nodes.id("compat.legend").unwrap();
            assert_eq!(s.tree.get::<card::Legend>(id).unwrap().name(), "one\r\ntwo");
        }
    });
}
