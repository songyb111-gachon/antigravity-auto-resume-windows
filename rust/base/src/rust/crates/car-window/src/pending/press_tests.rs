//! Open the same mounted row through the three input routes.
use super::*;
use car_platform::ui::{
    Point,
    window::{Held, Pointer, Press},
};

#[test]
fn double_right_and_keyboard_offer_the_same_second_row_and_issue_only_once() {
    matrix(false, |layout, _, _| {
        let mut expected = None;
        for route in ["right", "double", "keyboard", "empty"] {
            let mut d = data("pending");
            d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(0), row(1), row(2)]);
            let mut book = Book::default();
            let mut s = mount(layout, &d, &mut book);
            s.nodes.focused = s.nodes.id(LIST);
            let id = s.nodes.id(LIST).unwrap();
            let rect = s.tree.rect(id);
            let y = rect.y + list(&s).header;
            let point = Point::new(
                rect.x + 18.,
                if route == "empty" {
                    rect.end_y() - 4.
                } else {
                    y + 49.
                },
            );
            let down = |press| {
                Event::Pointer(Pointer::Down {
                    at: point,
                    press,
                    twice: press == Press::Left,
                    held: Held::default(),
                })
            };
            let mut input = |event| book.input(&event, Some(LIST), &mut view(&mut s, &d, layout));
            match route {
                "right" => {
                    input(down(Press::Right));
                    assert!(input(Event::Menu(Some(point))));
                }
                "keyboard" => {
                    assert!(input(key(40)));
                    assert!(input(key(93)));
                }
                _ => {
                    input(down(Press::Left));
                }
            }
            let popup = menus(&s.tree).unwrap();
            if route == "empty" {
                assert!(point.y > y + 105.);
                assert!(popup.borrow().levels.is_empty());
                assert!(list(&s).menu_target().is_none());
                assert!(popup.borrow().target.is_none());
                book.flush(&mut d, 0);
                assert!(d.drain().is_empty());
                continue;
            }
            assert_eq!(list(&s).selected().unwrap().key, "1", "{route}");
            let labels = popup.borrow().levels[0]
                .0
                .items()
                .iter()
                .map(|i| i.label.clone())
                .collect::<Vec<_>>();
            assert_eq!(labels[0], "Postpone");
            assert_eq!(expected.get_or_insert_with(|| labels.clone()), &labels);
            for depth in 0..2 {
                book.perform(
                    Message::Virtual(
                        "pending.menu",
                        car_ui::access::Act::Press,
                        car_ui::list::providers::Part::Entry(depth, 0),
                    ),
                    &mut view(&mut s, &d, layout),
                );
            }
            book.flush(&mut d, 0);
            let calls = d.drain();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].1.command, "postpone");
            assert_eq!(
                calls[0].1.argument,
                r#"{"interruption_id":"1","thread_id":"t1","preset":"30_minutes"}"#
            );
            assert!(list(&s).menu_target().is_none());
        }
    })
}

#[test]
fn changing_only_the_flag_refreshes_the_note_without_changing_the_cells() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(0)]);
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let mut cells = None;
        for (flag, expected) in [
            (false, ""),
            (
                true,
                "Words for this time go with its next continuation, once.",
            ),
            (false, ""),
        ] {
            let mut record = row(0).record().to_row().clone();
            record.insert("gates".into(), Value::Object(map("{}")));
            record.insert("once_words".into(), flag.into());
            d.snapshot.as_mut().unwrap().pending =
                Part::Got(vec![PendingRow::read(Value::Object(record)).unwrap()]);
            d.snapshot_revision += 1;
            book.update(&mut view(&mut s, &d, layout));
            let before = &list(&s).rows()[0].cells;
            assert_eq!(cells.get_or_insert_with(|| before.clone()), before);
            let gates = s
                .tree
                .get::<Gates>(s.nodes.id("pending.gates").unwrap())
                .unwrap();
            assert_eq!(gates.checks.body, expected);
        }
    })
}

#[test]
fn rescan_next_to_cancel_all_asks_once_before_sending_an_empty_request() {
    matrix(false, |layout, setter, skin| {
        for any in [false, true] {
            let mut d = data("pending");
            if !any {
                d.snapshot.as_mut().unwrap().pending = Part::Got(vec![]);
            }
            let mut book = Book::default();
            let s = mount(layout, &d, &mut book);
            let [cancel, rescan] =
                ["pending.cancel_all", "pending.rescan"].map(|k| s.nodes.id(k).unwrap());
            let stops = &s.nodes.stops;
            let mut read = 0;
            s.tree.walk(|node| {
                if [cancel, rescan].contains(&node.id) {
                    let said = node.widget.unwrap().said();
                    assert_eq!(said.ready == car_ui::access::Ready::Yes, any);
                    if node.id == rescan {
                        assert_eq!(said.name, "Rescan");
                    }
                    read += 1;
                }
            });
            assert_eq!(read, 2);
            let at = s.tree.pixels(rescan);
            let left = s.tree.pixels(cancel);
            assert_eq!(at.y, left.y);
            assert!(at.x >= left.x + left.w);
            if !any {
                continue;
            }
            assert!(stops.windows(2).any(|w| w == [cancel, rescan]));
            d.drain();
            for answer in [Outcome::Cancel, Outcome::Accept] {
                book.send(Message::Press("pending.rescan"), &d);
                book.flush(&mut d, 0);
                assert!(d.drain().is_empty());
                let (_, tag, Ask::Dialog(make)) = book.dialogs.pop_front().unwrap() else {
                    panic!()
                };
                assert_eq!(tag, "question");
                let q = make(setter, layout.measure, layout.room, skin).unwrap();
                q.tree.walk(|node| {
                    if Some(node.id) == q.accept {
                        assert_eq!(node.widget.unwrap().said().name, "Rescan");
                    }
                });
                assert!(q.accept.is_some());
                for _ in 0..2 {
                    book.send(Message::Answered(tag, ResultOf::Dialog(answer, None)), &d);
                }
                book.flush(&mut d, 0);
                let calls = d.drain();
                if matches!(answer, Outcome::Cancel) {
                    assert!(calls.is_empty());
                } else {
                    assert_eq!(calls.len(), 1);
                    assert_eq!(calls[0].1.command, "rescan");
                    assert_eq!(calls[0].1.argument, "");
                }
            }
        }
    })
}

const THREAD: &str = "12345678-1111-7222-8333-444444444444";

#[test]
fn dialog_arguments_and_peer_requests_accept_only_a_complete_pending_row() {
    use crate::{
        reopen,
        start::{Start, hand_over, parse},
    };
    use car_platform::ui::peer;
    let id = "ab".repeat(32);
    for kind in ["message", "once_words"] {
        let good = format!("{kind}:{id}:{THREAD}");
        for args in [
            vec![format!("--dialog={good}")],
            vec!["--page=history".into(), format!("--dialog={good}")],
        ] {
            let Start::Window(w) = parse(&args).unwrap() else {
                panic!()
            };
            assert_eq!(w.page.as_deref(), Some("pending"));
            assert_eq!(w.row.as_ref(), Some(&good));
            let peer = hand_over(&args, &w, false).unwrap();
            assert_eq!(peer.row.as_ref(), Some(&good));
            assert_eq!(peer.page.as_deref(), Some("pending"));
            assert!(!reopen::accepts(&peer, false));
            assert!(hand_over(&args, &w, true).is_none());
            assert!(reopen::accepts(
                &peer::Request::read(&format!("pending\n{good}")),
                true
            ));
            assert!(!reopen::accepts(
                &peer::Request::read(&format!("history\n{good}")),
                true
            ));
        }
        for bad in [
            String::new(),
            kind.into(),
            format!("{kind}:{id}"),
            good.replace(kind, "settings"),
            good.replace(kind, "Once_words"),
            good.replace(&id, &id.to_uppercase()),
            good.replace(&id, &id[1..]),
            good.replace(&id, &format!("{id}0")),
            good.replace(THREAD, "AAAAAAAA-0000-7000-8000-00000000000B"),
            good.replace(THREAD, &format!("{{{THREAD}}}")),
            format!("{good}:x"),
            format!("{good} "),
            good.replace('-', ""),
            format!("{good}\n--page=x"),
        ] {
            let args = [format!("--dialog={bad}")];
            let Start::Window(w) = parse(&args).unwrap() else {
                panic!()
            };
            assert!(w.row.is_none() && w.page.is_none(), "{bad}");
            assert!(hand_over(&args, &w, false).is_none());
            assert!(!reopen::row(&bad));
            if !bad.is_empty() {
                assert!(
                    !reopen::accepts(&peer::Request::read(&format!("pending\n{bad}")), true),
                    "{bad}"
                );
            }
        }
    }
}

#[test]
fn the_row_request_waits_for_pending_and_only_opens_an_offered_dialog_once() {
    matrix(false, |layout, _, _| {
        for (kind, code, other, allowed) in [
            ("once_words", "scheduled", false, true),
            ("message", "submitted", false, true),
            ("once_words", "submitted", false, false),
            ("message", "scheduled", true, false),
            ("once_words", "scheduled", true, false),
        ] {
            let mut d = data("pending");
            let id = "ab".repeat(32);
            let mut record = row(1).record().to_row().clone();
            record.insert("interruption_id".into(), id.clone().into());
            record.insert(
                "thread_id".into(),
                if other { "different" } else { THREAD }.into(),
            );
            record.insert("code".into(), code.into());
            d.snapshot.as_mut().unwrap().pending = Part::Got(vec![
                row(0),
                PendingRow::read(Value::Object(record)).unwrap(),
            ]);
            let mut book = Book::default();
            let mut s = mount(layout, &d, &mut book);
            let mut p = Pending::default();
            let mut out = vec![];
            d.row_request = Some(format!("{kind}:{id}:{THREAD}"));
            d.page = "history".into();
            p.receive(Message::Tick, &d, &mut out);
            assert!(out.is_empty());
            d.page = "pending".into();
            d.busy.change(false, true);
            p.receive(Message::Tick, &d, &mut out);
            assert!(out.is_empty());
            d.busy.change(false, false);
            for _ in 0..2 {
                p.receive(Message::Tick, &d, &mut out);
            }
            p.update(&mut view(&mut s, &d, layout));
            if allowed {
                assert!(
                    matches!(out.as_slice(),[Effect::Tool(k,Value::Object(m))] if *k==kind && text(m,"interruption_id")==Some(&id))
                );
                assert_eq!(list(&s).selected().unwrap().key, id);
            } else {
                assert!(out.is_empty());
            }
        }
    })
}
