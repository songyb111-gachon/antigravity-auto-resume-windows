//! What tests/test_gui_decisions.py held of the C# window's decisions about a record (ledger LED4).
use super::{tests::*, *};
use crate::{
    data::{Read, tests::good},
    page::Book,
};
use car_ui::{
    chrome::Spoken,
    controls::{Control, button::Button},
    list::providers::Providers,
};

const NOW: f64 = 1000000.;

/// Each record with whether Retry now and Reset attempts are offered on it.
const RECORDS: [(&str, &str, bool, bool); 26] = [
    (
        "reset_passed",
        r#""code":"waiting_reset","reset_at":999940"#,
        true,
        false,
    ),
    (
        "reset_ahead",
        r#""code":"waiting_reset","category":"usage_limit","reset_at":1000600"#,
        true,
        false,
    ),
    (
        "reset_ahead_other",
        r#""code":"waiting_reset","reset_at":1000600"#,
        false,
        false,
    ),
    (
        "reset_ahead_paused",
        r#""code":"waiting_reset","category":"usage_limit","reset_at":1000600,"overlays":["paused"]"#,
        false,
        false,
    ),
    (
        "reset_ahead_off",
        r#""code":"waiting_reset","category":"usage_limit","reset_at":1000600,"overlays":["thread_disabled"]"#,
        false,
        false,
    ),
    (
        "reset_ahead_held",
        r#""code":"waiting_reset","category":"usage_limit","reset_at":1000600,"overlays":["held"],"hold":"ask""#,
        false,
        false,
    ),
    (
        "reset_ahead_postponed",
        r#""code":"waiting_reset","category":"usage_limit","reset_at":1000600,"not_before":1000900"#,
        false,
        false,
    ),
    ("reset_unknown", r#""code":"waiting_usage""#, true, false),
    ("waiting_thread", r#""code":"waiting_thread""#, true, false),
    ("scheduled", r#""code":"scheduled""#, true, false),
    (
        "failed_retryable",
        r#""code":"failed_retryable""#,
        true,
        false,
    ),
    (
        "paused",
        r#""code":"scheduled","overlays":["paused"]"#,
        false,
        false,
    ),
    (
        "thread_off",
        r#""code":"scheduled","overlays":["thread_disabled"]"#,
        false,
        false,
    ),
    (
        "paused_and_off",
        r#""code":"scheduled","overlays":["paused","thread_disabled"]"#,
        false,
        false,
    ),
    (
        "cancelled",
        r#""code":"scheduled","cancel_requested":true"#,
        false,
        false,
    ),
    (
        "cancelled_exhausted",
        r#""code":"exhausted","cancel_requested":true,"budget_resets_left":3"#,
        false,
        false,
    ),
    ("running", r#""code":"running""#, false, false),
    ("recovered", r#""code":"recovered""#, false, false),
    (
        "sent_unverified",
        r#""code":"sent_unverified""#,
        false,
        false,
    ),
    (
        "exhausted",
        r#""code":"exhausted","budget_resets_left":2"#,
        false,
        true,
    ),
    (
        "exhausted_spent",
        r#""code":"exhausted","budget_resets_left":0"#,
        false,
        false,
    ),
    (
        "held",
        r#""code":"scheduled","overlays":["held"],"hold":"ask""#,
        false,
        false,
    ),
    (
        "postponed",
        r#""code":"scheduled","not_before":1000600"#,
        false,
        false,
    ),
    (
        "postponement_over",
        r#""code":"scheduled","not_before":999940"#,
        true,
        false,
    ),
    ("unknown_code", r#""code":"something_new""#, false, false),
    ("empty", "", false, false),
];

fn record(fields: &str) -> Map {
    let comma = if fields.is_empty() { "" } else { "," };
    map(&format!(
        r#"{{"interruption_id":"i","thread_id":"t"{comma}{fields}}}"#
    ))
}

#[test]
fn retry_and_reset_are_offered_only_where_they_could_succeed() {
    for (name, fields, retry, reset) in RECORDS {
        let row = record(fields);
        let offered = |a: Action| a.offered(Some(&row), true, NOW);
        assert_eq!(offered(Action::Retry), retry, "{name}");
        assert_eq!(offered(Action::Reset), reset, "{name}");
    }
    assert!(!Action::Retry.offered(None, true, NOW));
    assert!(!Action::Reset.offered(None, true, NOW));
}

#[test]
fn postpone_and_continue_are_offered_only_where_they_could_succeed() {
    let of = |name: &str| record(RECORDS.iter().find(|r| r.0 == name).unwrap().1);
    for (name, postpone, release) in [
        ("reset_passed", true, false),
        ("reset_ahead", true, false),
        ("scheduled", true, false),
        ("paused", true, false),
        ("thread_off", true, false),
        ("held", true, true),
        ("cancelled", false, false),
        ("running", false, false),
        ("recovered", false, false),
        ("exhausted", false, false),
        ("unknown_code", false, false),
        ("empty", false, false),
    ] {
        let row = of(name);
        let offered = |a: Action| a.offered(Some(&row), true, NOW);
        assert_eq!(offered(Action::Postpone(PRESETS[0])), postpone, "{name}");
        assert_eq!(offered(Action::Release), release, "{name}");
    }
}

#[test]
fn nothing_is_offered_or_sent_while_the_window_is_busy() {
    matrix(false, |layout, _, _| {
        for page in ["pending", "history"] {
            let mut d = data(page);
            let mut book = Book::default();
            let mut s = mount(layout, &d, &mut book);
            let buttons = s.nodes.buttons.clone();
            let ready = |s: &crate::header::Shell| {
                buttons
                    .iter()
                    .filter(|id| {
                        s.tree
                            .get::<Spoken<Button>>(**id)
                            .is_some_and(|b| b.0.touch().is_ready())
                    })
                    .map(|id| s.nodes.key(*id).unwrap())
                    .filter(|k| k.starts_with(page))
                    .collect::<Vec<_>>()
            };
            assert!(!ready(&s).is_empty(), "{page}");
            d.busy.change(false, true);
            book.update(&mut view(&mut s, &d, layout));
            assert!(ready(&s).is_empty(), "{page}: {:?}", ready(&s));
        }
    });
    let mut d = data("pending");
    d.busy.change(false, true);
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = record(r#""code":"scheduled""#);
    let mut out = vec![];
    Actions::default().start(Action::Retry, Some(&row), true, &w, &mut out);
    assert!(out.is_empty());
}

#[test]
fn a_held_task_counts_as_waiting_and_never_as_running() {
    let mut d = data("overview");
    d.complete(
        Read::Dashboard,
        good(
            r#"{"ok":true,"status":{"enabled":true},"history":[],"week":{},"pending":[{"code":"scheduled","eligible_at":999995},{"code":"scheduled","overlays":["held"],"hold":"ask"},{"code":"waiting_reset","eligible_at":1000600},{"code":"submitted"}]}"#,
        ),
        1,
    );
    let counts = d.counts().unwrap();
    assert_eq!(
        (counts.waiting, counts.running, counts.next),
        (3, 0, Some(999995.))
    );
}

#[test]
fn only_the_part_that_failed_is_unreadable_and_shows_no_stale_rows() {
    for (errors, unreadable) in [
        ("", [false, false]),
        (r#","pending_error":"x""#, [true, false]),
        (r#","history_error":"x""#, [false, true]),
        (r#","pending_error":"x","history_error":"y""#, [true, true]),
    ] {
        matrix(false, |layout, _, _| {
            for (page, failed) in ["pending", "history"].into_iter().zip(unreadable) {
                let mut d = data(page);
                let mut book = Book::default();
                let mut s = mount(layout, &d, &mut book);
                assert!(!list(&s).rows().is_empty(), "a row from before");
                let row = |key: &str| {
                    if errors.contains(key) {
                        String::new()
                    } else {
                        format!(
                            r#","{key}":[{{"interruption_id":"n","detected_at":5,"code":"scheduled"}}]"#
                        )
                    }
                };
                let answer = format!(
                    r#"{{"ok":true,"status":{{"enabled":true}},"week":{{}}{}{}{errors}}}"#,
                    row("pending"),
                    row("history")
                );
                d.complete(Read::Dashboard, good(&answer), 1);
                book.update(&mut view(&mut s, &d, layout));
                assert_eq!(
                    list(&s).rows().len(),
                    usize::from(!failed),
                    "{page} {errors}"
                );
                assert_eq!(
                    table::records(&view(&mut s, &d, layout), page == "pending").is_none(),
                    failed
                );
                if failed {
                    let said = d.word("en", d.unreadable());
                    assert_eq!(said, "This cannot be read right now");
                    let empty = s.nodes.id("records.empty").unwrap();
                    let mut visible = false;
                    s.tree.walk(|node| {
                        if node.id == empty {
                            assert_eq!(
                                node.widget.unwrap().name(),
                                "This cannot be read right now"
                            );
                            visible = true;
                        }
                    });
                    assert!(visible, "{page} {errors}");
                }
            }
        });
    }
    // No reply at all is the whole window's problem, not a part that failed.
    let mut d = data("pending");
    d.complete(Read::Dashboard, Err(crate::bridge::Error::Lost), 1);
    assert!(d.snapshot.is_none() && d.counts().is_none());
}

#[test]
fn a_budget_reset_explains_when_the_conversation_is_still_off() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = record(r#""code":"exhausted","budget_resets_left":2"#);
    let given = format!("{} {}", w.s("history.reset_done"), w.s("retry.next_poll"));
    assert_eq!(
        w.s("history.reset_thread_off"),
        "Automatic recovery is off for this conversation; switch it on before recovery can run."
    );
    let off = format!("{given}\r\n\r\n{}", w.s("history.reset_thread_off"));
    for (result, body) in [
        (r#"{"ok":true,"result":{}}"#, Some(given.as_str())),
        (
            r#"{"ok":true,"result":{"note":"automatic recovery is off for this conversation"}}"#,
            Some(off.as_str()),
        ),
        (r#"{"ok":false}"#, None),
    ] {
        let mut actions = Actions::default();
        let mut out = vec![];
        let request = Request {
            action: Action::Reset,
            row: row.clone(),
        };
        actions.finish(request, Ok(Reply::Ok(map(result))), &w, &mut out);
        let mut said = out.into_iter().filter_map(|e| match e {
            Effect::Ask("restored", Ask::Dialog(make)) => Some(make),
            _ => None,
        });
        let make = said.next();
        assert_eq!(make.is_some(), body.is_some(), "{result}");
        if let (Some(make), Some(body)) = (make, body) {
            let mut make = Some(make);
            matrix(false, |layout, setter, skin| {
                let q = make.take().unwrap()(setter, layout.measure, layout.room, skin).unwrap();
                let (nodes, _) =
                    Providers::default().read(&q.tree, layout.clock, "", None, q.room.flow);
                assert!(
                    nodes.iter().any(|n| n.said.name == body),
                    "{body:?}: {:?}",
                    nodes.iter().map(|n| &n.said.name).collect::<Vec<_>>()
                );
            });
        }
    }
    assert_eq!(
        given,
        "Attempts given back. Nothing was sent. The watcher looks at its next check. Every safety check still applies."
    );
}

#[test]
fn restored_attempts_still_need_every_check() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let message = reset_reply(&w, &Map::new());
    assert_eq!(
        message,
        format!("{} {}", w.s("history.reset_done"), w.s("retry.next_poll"))
    );
    assert!(message.contains("Every safety check still applies"));
}

#[test]
fn narrow_lists_give_readable_cells_priority_in_every_catalog() {
    use crate::pages::statistics::audit::matrix_one;
    use car_ui::list::{Row, fit};
    for &locale in car_words::l10n::LOCALES {
        matrix_one(locale, |layout, _, setter| {
            for page in ["pending", "history"] {
                setter.set_scale(1.);
                let shell = mount(layout, &data(page), &mut Book::default());
                let live = list(&shell);
                let pending = page == "pending";
                let count = if pending { 6 } else { 5 };
                assert_eq!(live.columns.len(), count);
                let titles = live
                    .columns
                    .iter()
                    .map(|c| (c.title.as_str(), c.weight))
                    .collect::<Vec<_>>();
                let cells = if pending {
                    vec![
                        "Example conversation",
                        "Waiting for the next check",
                        "Usage limit reached",
                        "12:34",
                        "2",
                        "",
                    ]
                } else {
                    vec![
                        "Example conversation",
                        "Recovered",
                        "Usage limit reached",
                        "12:34",
                        "12:35",
                    ]
                };
                let mut row = Row::new("one", cells.into_iter().map(String::from).collect());
                row.chip = Some(car_ui::theme::Token::Waiting);
                for scale in [1., 2.] {
                    setter.set_scale(scale);
                    let m = car_ui::layout::Measuring {
                        scale,
                        ..layout.measure
                    };
                    let mut measured = table::list(String::new(), locale, &titles, m);
                    table::sample(&mut measured, std::slice::from_ref(&row), m);
                    let cols = &measured.columns;
                    let px = |n: f32| (n * scale).round_ties_even() as i32;
                    let room = px(if pending { 464. } else { 736. });
                    let widths = fit(cols, room, scale);
                    let mut cut = false;
                    let mut spare = false;
                    for (i, (column, &given)) in cols.iter().zip(&widths).enumerate() {
                        let floor = px(if column.switch { 56. } else { 48. });
                        let cell = px(column.widest);
                        let need = floor.max(if i == 0 {
                            cell.min(px(column.heading))
                        } else {
                            cell
                        });
                        let kept = need.min(px(96.));
                        cut |= given + 1 < kept;
                        spare |= i + 1 < count && given > need + 1;
                        if locale == "de" && pending && scale == 2. && (1..=4).contains(&i) {
                            assert!(given + 1 >= kept, "{i}: {widths:?}");
                            if i <= 2 {
                                assert!(given > px(column.heading), "{i}: {widths:?}");
                            }
                        }
                    }
                    assert!(!(cut && spare), "{page} {locale} {scale}: {widths:?}");
                }
            }
        });
    }
}
