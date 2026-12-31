//! What opens from a row, and where a page lands when another one opens it.
use super::{behavior::view, *};
use car_platform::ui::{
    Rect,
    window::{Event, Pointer, Press},
};
use car_ui::list::providers::{Part, Providers};
use car_window::{
    page::{Book, Key, View},
    pages::STANDARD,
};

/// Where the rows of the list are, by their keys, with its headings under none.
fn rows(v: &View<'_>) -> Vec<(Option<String>, Rect)> {
    let mut providers = Providers::default();
    let (nodes, _) = providers.read(v.tree, v.clock, "", None, v.room.flow);
    let list = v.nodes.id("records").unwrap().key();
    nodes
        .iter()
        .filter_map(|n| {
            let (owner, part) = providers.target(n.key)?;
            let key = match part {
                Part::Row(key) => Some(key.clone()),
                Part::Heading(_) => None,
                _ => return None,
            };
            // The test's window stands at 100 %.
            let at = Rect::new(n.at.x as f32, n.at.y as f32, n.at.w as f32, n.at.h as f32);
            (owner == list).then_some((key, at))
        })
        .collect()
}
/// A double click at a row of the page's list, as Windows tells it, and what the page asked for before its next tick.
fn double(page: usize, key: Option<&str>, press: Press, busy: bool) -> Vec<(String, String)> {
    let plug = Advanced::default();
    let mut s = ready();
    if let Some(Value::Array(prompts)) = s.prompts.get_mut("prompts") {
        for prompt in prompts {
            if let Value::Object(m) = prompt {
                m.insert("thread_id".into(), "a".into());
            }
        }
    }
    s.rebuild(&Data::default());
    plug.lists.shared.replace(s);
    let mut d = data(
        r#"{"ok":true,"status":{},"pending":[],"history":[{"interruption_id":"a","code":"recovered","outcome_at":5}],"week":{}}"#,
    );
    d.page = STANDARD[page].name.into();
    plug.snapshot(d.snapshot.as_ref());
    d.busy.change(false, busy);
    let mut book = Book::default();
    view(&d, &plug, |v| {
        book.mount(STANDARD[page], v);
        book.update(v);
        v.tree.arrange(v.room, v.measure);
        book.update(v);
        v.tree.arrange(v.room, v.measure);
        let rows = rows(v);
        let at = rows
            .iter()
            .find(|r| r.0.as_deref() == key)
            .unwrap()
            .1
            .centre();
        for twice in [false, true] {
            let held = Default::default();
            for e in [
                Pointer::Down {
                    at,
                    press,
                    twice,
                    held,
                },
                Pointer::Up { at, press },
            ] {
                book.input(&Event::Pointer(e), None, v);
            }
        }
    });
    book.flush(&mut d, 0);
    let mut asked: Vec<_> = d
        .drain()
        .into_iter()
        .map(|(_, c)| (c.command, c.argument))
        .collect();
    asked.extend(
        book.dialogs
            .iter()
            .map(|(_, key, _)| ("ask".to_owned(), (*key).to_owned())),
    );
    asked.retain(|(c, _)| !matches!(c.as_str(), "advanced-list" | "advanced-resets"));
    asked
}

/// tests/test_advanced_page_follow.py 72, 99-100: a double click on a delivered message in History opens Follow through.
#[test]
fn a_double_click_on_a_delivered_message_follows_it_at_once() {
    let follow = [("advanced-prompt-follow".into(), r#"{"prompt":5}"#.into())];
    assert_eq!(double(2, Some("done 5"), Press::Left, false), follow);
    // It only reads, so an action in flight does not hold it, as in C#.
    assert_eq!(double(2, Some("done 5"), Press::Left, true), follow);
    for (key, press) in [
        (Some("done 5"), Press::Right),
        (Some("steer 8"), Press::Left),
        (Some("a"), Press::Left),
        (None, Press::Left),
    ] {
        assert!(double(2, key, press, false).is_empty(), "{key:?}");
    }
    // On Pending it is a waiting message's editor.
    let edit = [("ask".into(), "compose".into())];
    assert_eq!(double(1, Some("prompt 2"), Press::Left, false), edit);
    assert!(double(1, Some("prompt 2"), Press::Left, true).is_empty());
    assert!(
        double(1, Some("prompt 6"), Press::Left, false).is_empty(),
        "held"
    );
    assert!(double(1, Some("rule 1"), Press::Left, false).is_empty());
}
/// A message that ended any other way is not one to follow, and the list says so itself.
#[test]
fn only_a_delivered_message_opens_from_history() {
    let plug = Advanced::default();
    let ext = plug.list_ext(ListKind::History).unwrap();
    for (kind, reason, opens) in [
        ("message_done", "delivered", true),
        ("message_done", "handed_over", false),
        ("steer", "delivered", false),
        ("", "delivered", false),
    ] {
        let row = format!(
            r#"{{"row_kind":"{kind}","row_key":"k","row_source":{{"reason":"{reason}"}}}}"#
        );
        let row = PendingRow::read(map(&row).into()).unwrap();
        assert_eq!(ext.open(&row), opens, "{kind} {reason}");
        let opening = plug.lists.shared.borrow_mut().opening.take();
        assert_eq!(opening.is_some(), opens);
    }
}
/// Not while the prompt queue is off (Followable), whose History keeps its rows.
#[test]
fn a_delivered_message_is_not_followed_while_the_queue_is_off() {
    let mut bar = crate::schedule::Bar::new(false);
    let mut s = ready();
    s.c.adopt(map(
        r#"{"done":true,"generation":3,"capabilities":[{"id":"prompt_queue","state":"off"}]}"#,
    ));
    s.opening = Some("done 5".into());
    bar.shared.replace(s);
    let asked = calls(send(&mut bar, &Data::default(), Message::Tick));
    assert!(
        asked.iter().all(|c| c.0 != "advanced-prompt-follow"),
        "{asked:?}"
    );
}

/// tests/test_advanced_window_findings.py: Open the notices card goes to the card, once it is read.
#[test]
fn open_the_notices_card_lands_on_the_card() {
    let d = Data::default();
    for on in [true, false] {
        let mut f = feature("telegram_remote", "advanced-remote-pair-state", "{}");
        let state = if on { "armed" } else { "off" };
        f.c.adopt(map(&format!(
            r#"{{"done":true,"capabilities":[{{"id":"telegram_remote","state":"armed"}},{{"id":"push_notices","state":"{state}","stored":"{state}"}}]}}"#
        )));
        let press = |f: &mut Features, k: Key| send(f, &d, Message::Press(k));
        press(&mut f, "remote.pair");
        assert_eq!(f.c.open, "push_notices");
        let stood = |f: &mut Features| {
            let mut at = (0, 0, 0);
            view(&d, &Advanced::default(), |v| {
                f.build(v);
                v.tree.arrange(v.room, v.measure);
                f.update(v);
                v.tree.settle(v.clock);
                let scroll = v.nodes.scroll.unwrap();
                let page = v.tree.page(scroll).unwrap();
                let card = v.nodes.id("courier.card").map(|id| v.tree.pixels(id).y);
                let top = v.tree.pixels(scroll).y;
                at = (
                    page.target(),
                    card.map_or(-1, |y| y - top),
                    page.extents().range(),
                );
            });
            at
        };
        assert_eq!(stood(&mut f).0, 0, "at its top until the card is read");
        let mut answers = vec![
            ok(
                "advanced-list",
                &car_machine::json::to_string(
                    &Value::Object(f.c.list.clone()),
                    &json::Options::wire(),
                )
                .unwrap(),
            ),
            ok(
                "advanced-statement",
                r#"{"done":true,"capability":"push_notices"}"#,
            ),
            ok("advanced-watch-log", "{}"),
        ];
        answers.push(ok(
            "advanced-courier",
            r#"{"done":true,"channels":[{"channel":"ntfy"},{"channel":"telegram"},{"channel":"email"}],"event_order":[]}"#,
        ));
        for answer in answers {
            send(&mut f, &d, answer);
        }
        let (target, card, range) = stood(&mut f);
        if on {
            assert!(target > 0 && card >= 0, "{target} {card}");
            assert!(card == 6 || target == range, "{target} {card} {range}");
            // Once: the page stays where a person puts it after.
            f.last_y = 0.;
            assert_eq!(stood(&mut f).0, 0);
        } else {
            assert_eq!(
                (target, card),
                (0, -1),
                "no card, so its top, where Turn on is"
            );
        }
    }
}
