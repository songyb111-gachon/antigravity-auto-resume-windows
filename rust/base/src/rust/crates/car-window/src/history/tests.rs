use super::*;
use crate::{
    actions::tests::*,
    data::Read,
    page::{Ask, Book},
};
use car_machine::json::Value;
use car_surface::wire::{Part, PendingRow};
use car_ui::list::Row;

pub(super) fn record(key: &str, when: i64, extra: bool) -> Record {
    let kind = if extra {
        r#""row_key":"#
    } else {
        r#""interruption_id":"#
    };
    let mut data = map(&format!(r#"{{{kind}"{key}","detected_at":{when}}}"#));
    if extra {
        data.insert("row_kind".into(), "delivery".into());
    }
    (
        PendingRow::read(Value::Object(data)).unwrap(),
        Row::new(
            key,
            vec![key.into(), "ok".into(), "kind".into(), "".into(), "".into()],
        ),
    )
}
#[test]
fn stable_sort_and_join_preserve_bridge_ties() {
    let d = data("history");
    let w = Words {
        data: &d,
        locale: "en",
    };
    let mut f = Filter::default();
    let mut o = Order::default();
    let mut keys = |o: &Order| {
        let records = vec![
            record("z", 30, false),
            record("a", 30, false),
            record("b", 0, false),
            record("y", 30, true),
            record("c", 50, true),
            record("d", 0, true),
        ];
        f.keep(&w, records, o)
            .into_iter()
            .map(|r| r.1.key)
            .collect::<String>()
    };
    assert_eq!(keys(&o), "czaybd");
    o.click(3);
    assert_eq!(keys(&o), "zaycbd");
    o.click(3);
    assert_eq!(keys(&o), "czaybd");
    o.click(0);
    assert_eq!(keys(&o), "abcdyz");
    o.click(0);
    assert_eq!(keys(&o), "zydcba");
    o.click(4);
    assert_eq!(keys(&o), "zabycd");
    assert_eq!(f.total, 6);
    assert!(f.any);
    assert_eq!(f.choices[1].len(), 2);
}
#[test]
fn calendar_and_sliding_cutoffs() {
    let mut d = data("history");
    d.now = 1709294400.;
    let w = Words {
        data: &d,
        locale: "en",
    };
    let days = model::days(&w, None);
    assert_eq!(days.len(), 31);
    assert_eq!(days[29], "2024-02-29");
    assert_eq!(model::days(&w, Some("1999-01-01")).len(), 3661);
    let p = Period::Range {
        first: days[29].clone(),
        last: days[30].clone(),
    };
    assert!(p.includes(&w, d.now));
    assert!(p.includes(&w, d.now - 86400.));
    assert!(!p.includes(&w, d.now - 172800.));
    let p = Period::Last {
        count: 1,
        hours: true,
    };
    assert!(p.includes(&w, d.now - 3600.));
    assert!(!p.includes(&w, d.now - 3601.));
    assert!(!p.includes(&w, 0.));
    assert_eq!(p.label(&w), w.s("history.filter.last_hours_one"));
}
#[test]
fn history_layout_and_questions() {
    let mut d = data("history");
    matrix(true, |layout, setter, skin| {
        let mut book = Book::default();
        let shell = mount(layout, &d, &mut book);
        audit(&shell, layout, skin);
        let y = |k| shell.tree.pixels(shell.nodes.id(k).unwrap()).y;
        assert_eq!(y(FILTERS[0]), y(FILTERS[3]));
        let clear = shell
            .tree
            .pixels(shell.nodes.id("history.filters_clear").unwrap());
        assert!(
            clear.y <= y(FILTERS[0]) + clear.h / 2,
            "{} {:?}",
            layout.locale,
            clear
        );
        book.send(Message::Press("history.clear"), &d);
        book.flush(&mut d, 0);
        let (_, _, Ask::Dialog(make)) = book.dialogs.pop_front().unwrap() else {
            panic!()
        };
        let q = make(setter, layout.measure, layout.room, skin).unwrap();
        assert_eq!(q.focus, q.cancel);
        check_dialog(&q, setter, skin, layout.measure);
    });
}
#[test]
fn filter_and_clear_retained_choice_after_last_match_disappears() {
    matrix(false, |layout, _, skin| {
        let mut d = data("history");
        let mut h = History::default();
        let mut s = mount(layout, &d, &mut Book::default());
        let mut v = view(&mut s, &d, layout);
        let host = v.tree.add(v.host, table::column(), None).unwrap();
        v.host = host;
        let mut nodes = crate::page::Nodes::default();
        v.nodes = &mut nodes;
        h.build(&mut v);
        h.update(&mut v);
        let mut effects = vec![];
        h.fields.combo(0).select(Some(1));
        h.pick(&mut v, 0, Pick::Changed(1), &mut effects);
        let name = h.fields.combo(0).value().to_owned();
        h.update(&mut v);
        assert!(!h.list.rows.is_empty());
        let mut other = data("history");
        other.snapshot.as_mut().unwrap().history = Part::Got(vec![record("other", 19, false).0]);
        other.snapshot_revision += 1;
        v.data = &other;
        h.update(&mut v);
        assert_eq!(h.fields.combo(0).value(), name);
        assert!(h.list.rows.is_empty());
        h.receive(Message::Press("history.clear"), &other, &mut effects);
        assert!(matches!(effects.pop(), Some(Effect::Ask("question", _))));
        h.receive(
            Message::Answered("question", ResultOf::Dialog(Outcome::Cancel, None)),
            &other,
            &mut effects,
        );
        assert!(effects.is_empty());
        h.receive(
            Message::Press("history.filters_clear"),
            &other,
            &mut effects,
        );
        h.update(&mut v);
        assert!(!h.filter.applied());
        assert_eq!(h.list.rows.len(), 1);
        assert!(h.list.selected.is_none());
        h.pick(&mut v, 3, Pick::Changed(4), &mut effects);
        assert!(effects.is_empty());
        h.pick(&mut v, 3, Pick::Picked(4), &mut effects);
        assert!(matches!(effects.pop(), Some(Effect::Ask("period", _))));
        h.receive(
            Message::Answered("period", ResultOf::Dialog(Outcome::Cancel, None)),
            &other,
            &mut effects,
        );
        assert_eq!(h.filter.date, 0);
        let _ = skin;
        assert!(d.drain().is_empty());
    })
}
#[test]
fn unavailable_then_loaded_empty_never_offers_clear() {
    matrix(true, |layout, _, skin| {
        let mut d = Data::new();
        d.page = "history".into();
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        for state in 0..3 {
            if state == 1 {
                d.complete(Read::Dashboard, Err(crate::bridge::Error::Lost), 1)
            }
            if state == 2 {
                d.complete(Read::Dashboard, crate::data::tests::golden("dashboard"), 2);
                d.snapshot.as_mut().unwrap().history = Part::Got(vec![])
            }
            b.update(&mut view(&mut s, &d, layout));
            s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            audit(&s, layout, skin);
            assert_eq!(list(&s).wait.waiting(), state == 0);
            b.send(Message::Press("history.clear"), &d);
            b.flush(&mut d, 0);
            assert!(b.dialogs.is_empty());
        }
    })
}

#[test]
fn custom_requires_explicit_pick_and_restores_date_on_cancel() {
    use car_platform::ui::window;
    matrix(false, |layout, setter, skin| {
        let mut d = data("history");
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        s.nodes.focused = s.nodes.id(FILTERS[3]);
        let press = |book: &mut Book, s: &mut crate::header::Shell, d: &Data, code| {
            book.input(
                &Event::Key(window::Key {
                    code,
                    held: Default::default(),
                    down: true,
                    again: false,
                }),
                Some(FILTERS[3]),
                &mut view(s, d, layout),
            )
        };
        press(&mut book, &mut s, &d, 35);
        book.flush(&mut d, 0);
        book.update(&mut view(&mut s, &d, layout));
        assert!(book.dialogs.is_empty());
        let before = list(&s).rows().len();
        for accept in [false, true] {
            for code in [115, 35, 13] {
                press(&mut book, &mut s, &d, code);
            }
            book.flush(&mut d, 0);
            let (owner, key, Ask::Dialog(make)) = book.dialogs.pop_front().unwrap() else {
                panic!()
            };
            assert_eq!(key, "period");
            let _dialog = make(setter, layout.measure, layout.room, skin).unwrap();
            book.deliver(
                owner,
                Message::Answered(
                    key,
                    ResultOf::Dialog(
                        if accept {
                            Outcome::Accept
                        } else {
                            Outcome::Cancel
                        },
                        None,
                    ),
                ),
                &d,
            );
            book.update(&mut view(&mut s, &d, layout));
            if !accept {
                assert_eq!(list(&s).rows().len(), before)
            }
        }
        assert!(d.drain().is_empty());
    });
}

#[test]
fn edition_cells_join_before_filtering_and_own_their_clear() {
    use crate::{
        hero::Hero,
        plug::{ListExt, WindowPlug},
    };
    struct Edition(std::cell::Cell<u32>);
    impl WindowPlug for Edition {
        fn list_ext(&self, _: ListKind) -> Option<&dyn ListExt> {
            Some(self)
        }
    }
    impl ListExt for Edition {
        fn join(&self, rows: &mut Vec<PendingRow>) {
            rows.push(record("extra", 1900000000, true).0)
        }
        fn cells(&self, r: &PendingRow, c: &mut Vec<String>) {
            if actions::edition(r.record().to_row()) {
                c[0] = "Extra".into();
                c[1] = "Delivered".into();
                c[2] = "Message".into();
            }
        }
        fn clear(&self) -> bool {
            self.0.set(self.0.get() + 1);
            true
        }
    }
    matrix(false, |layout, _, skin| {
        let mut d = data("history");
        let ext = Edition(Default::default());
        let mut book = Book::default();
        let mut s = layout.mount(&d, &Hero::read(layout.locale, &d, d.now), &ext, &mut book);
        audit(&s, layout, skin);
        let chosen = list(&s).selected().unwrap();
        assert_eq!(chosen.key, "extra");
        assert_eq!(&chosen.cells[..3], ["Extra", "Delivered", "Message"]);
        assert!(
            !s.nodes
                .stops
                .contains(&s.nodes.id("history.reset").unwrap())
        );
        book.send(Message::Press("history.clear"), &d);
        for _ in 0..2 {
            let mut v = view(&mut s, &d, layout);
            v.plug = &ext;
            book.update(&mut v);
            book.send(Message::Tick, &d);
        }
        book.flush(&mut d, 0);
        assert_eq!(ext.0.get(), 1);
        assert!(d.drain().is_empty());
        assert!(book.dialogs.is_empty());
        // The edition's rows alone: no recovery of the core's is listed.
        d.snapshot.as_mut().unwrap().history = Part::Got(vec![]);
        d.snapshot_revision += 1;
        for _ in 0..2 {
            let mut v = view(&mut s, &d, layout);
            v.plug = &ext;
            book.update(&mut v);
            book.send(Message::Press("history.clear"), &d);
        }
        assert_eq!(ext.0.get(), 2, "completed messages alone are cleared");
        assert!(book.dialogs.is_empty());
    })
}

#[test]
fn sorting_reveals_the_selection_and_a_refresh_keeps_the_order() {
    use car_platform::ui::window::{Pointer, Press};
    use car_ui::access::Act;
    use car_ui::list::providers::{Part as Target, Providers};
    matrix(false, |layout, _, _| {
        let mut d = data("history");
        let fill = |n| {
            Part::Got(
                (1..=n)
                    .rev()
                    .map(|t| record(&t.to_string(), t, false).0)
                    .collect(),
            )
        };
        d.snapshot.as_mut().unwrap().history = fill(80);
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let id = s.nodes.id(LIST).unwrap();
        let v = view(&mut s, &d, layout);
        let at = table::at(&v, id);
        v.tree.change::<car_ui::list::List>(id, |l| {
            l.perform(at, Some(&Target::Row("11".into())), Act::Choose);
            l.perform(at, None, Act::ScrollTo(0.));
            Some(Change::Look)
        });
        let mut p = Providers::default();
        let (nodes, _) = p.read(&s.tree, layout.clock, "", None, s.room.flow);
        let heading = nodes
            .iter()
            .find(|n| matches!(p.target(n.key), Some((_, Target::Heading(3)))))
            .unwrap()
            .at;
        let at = car_platform::ui::Point::new(
            (heading.x + heading.w / 2) as f32,
            (heading.y + heading.h / 2) as f32,
        );
        for pointer in [
            Pointer::Down {
                at,
                press: Press::Left,
                twice: false,
                held: Default::default(),
            },
            Pointer::Up {
                at,
                press: Press::Left,
            },
        ] {
            book.input(
                &Event::Pointer(pointer),
                Some(LIST),
                &mut view(&mut s, &d, layout),
            );
            book.update(&mut view(&mut s, &d, layout));
        }
        assert_eq!(list(&s).rows()[0].key, "1");
        assert_eq!(list(&s).selected().unwrap().key, "11");
        let (nodes, _) = p.read(&s.tree, layout.clock, "", None, s.room.flow);
        assert!(
            nodes
                .iter()
                .any(|n| n.shown.h > 0
                    && matches!(p.target(n.key),Some((_,Target::Row(k)))if k=="11"))
        );
        d.snapshot.as_mut().unwrap().history = fill(81);
        d.snapshot_revision += 1;
        book.update(&mut view(&mut s, &d, layout));
        assert_eq!(list(&s).rows()[0].key, "1");
        assert_eq!(list(&s).selected().unwrap().key, "11");
        assert!(d.drain().is_empty());
    })
}

#[test]
fn ctrl_tab_leaves_an_open_filter_as_it_was_and_asks_for_no_period() {
    use car_platform::ui::window::{Event, Held, Key};
    matrix(false, |layout, _, _| {
        for (control, alt) in [(true, false), (false, true), (false, false)] {
            let mut d = data("history");
            let mut b = Book::default();
            let mut s = mount(layout, &d, &mut b);
            let key = FILTERS[3];
            s.nodes.focused = s.nodes.id(key);
            let mut press = |code, held| {
                let e = Event::Key(Key {
                    code,
                    down: true,
                    again: false,
                    held,
                });
                b.input(&e, Some(key), &mut view(&mut s, &d, layout))
            };
            // F4, End: Custom..., which opens a dialog where it is taken.
            assert!(press(115, Held::default()) && press(35, Held::default()));
            let held = Held {
                control,
                alt,
                ..Default::default()
            };
            assert!(!press(9, held), "the window goes on");
            b.flush(&mut d, 0);
            assert_eq!(b.asks(), !control && !alt, "{control} {alt}");
        }
    })
}

#[test]
fn wrapped_drop_has_one_provider_per_choice_and_keeps_the_same_key() {
    use car_ui::{
        access::Act,
        list::providers::{Part as Target, Providers},
    };
    matrix(false, |layout, _, _| {
        let d = data("history");
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let key = FILTERS[3];
        let id = s.nodes.id(key).unwrap();
        s.nodes.focused = Some(id);
        b.perform(
            Message::Access(key, Act::Open),
            &mut view(&mut s, &d, layout),
        );
        b.update(&mut view(&mut s, &d, layout));
        let mut routes = Providers::default();
        let mut last = None;
        for _ in 0..2 {
            let (nodes, focus) = routes.read(&s.tree, layout.clock, "", Some(id), s.room.flow);
            let chosen=nodes.iter().filter(|n|matches!(routes.target(n.key),Some((owner,Target::Choice(1))) if owner==id.key())).map(|n|n.key).collect::<Vec<_>>();
            assert_eq!(chosen.len(), 1);
            assert!(
                matches!(routes.target(focus.unwrap()),Some((owner,Target::Choice(_))) if owner==id.key())
            );
            assert_eq!(*last.get_or_insert(chosen[0]), chosen[0]);
        }
        b.perform(
            Message::Virtual(key, Act::Press, Target::Choice(1)),
            &mut view(&mut s, &d, layout),
        );
        let (nodes, _) = routes.read(&s.tree, layout.clock, "", Some(id), s.room.flow);
        assert!(routes.target(last.unwrap()).is_none());
        assert_eq!(nodes.iter().filter(|n| n.key == id.key()).count(), 1);
    })
}

/// LayoutAuditTests.test_historys_thread_button_follows_its_row_while_history_is_hidden.
#[test]
fn the_thread_button_follows_its_row_while_history_is_hidden() {
    matrix(false, |layout, _, _| {
        let snapshot = |on: bool| {
            let row = map(&format!(
                r#"{{"interruption_id":"r","thread_id":"t","code":"recovered","detected_at":1799999000,"thread_enabled":{on}}}"#
            ));
            Part::Got(vec![PendingRow::read(Value::Object(row)).unwrap()])
        };
        let shown = |s: &crate::header::Shell| {
            let id = s.nodes.id("history.thread").unwrap();
            let mut found = false;
            s.tree.walk(|n| found |= n.id == id);
            assert_eq!(found, s.nodes.stops.contains(&id));
            found
        };
        let mut d = data("history");
        d.snapshot.as_mut().unwrap().history = snapshot(false);
        d.snapshot_revision += 1;
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let id = s.nodes.id(LIST).unwrap();
        let v = view(&mut s, &d, layout);
        let at = crate::actions::table::at(&v, id);
        v.tree.change::<car_ui::list::List>(id, |l| {
            crate::actions::table::select(l, at, Some("r"));
            Some(car_ui::tree::Change::Look)
        });
        b.update(&mut view(&mut s, &d, layout));
        assert_eq!(list(&s).selected().unwrap().key, "r");
        assert!(shown(&s), "offered for a conversation that is off");
        s.tree.arrange_slots(s.room, layout.measure, &s.slots);
        let before = s.tree.laid();
        for _ in 0..10 {
            d.snapshot_revision += 1;
            b.update(&mut view(&mut s, &d, layout));
            if s.tree.is_stale(s.room) {
                s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            }
            assert_eq!(s.tree.laid(), before);
            assert_eq!(list(&s).selected().unwrap().key, "r");
            assert!(shown(&s));
        }
        d.page = "overview".into();
        let _ = mount(layout, &d, &mut b);
        d.snapshot.as_mut().unwrap().history = snapshot(true);
        d.snapshot_revision += 1;
        let _ = mount(layout, &d, &mut b);
        d.page = "history".into();
        let mut s = mount(layout, &d, &mut b);
        assert_eq!(
            list(&s).selected().unwrap().key,
            "r",
            "the row stays chosen"
        );
        assert!(!shown(&s), "it was turned on meanwhile");
        // And while the page is looked at.
        for on in [false, true] {
            d.snapshot.as_mut().unwrap().history = snapshot(on);
            d.snapshot_revision += 1;
            b.update(&mut view(&mut s, &d, layout));
            assert_eq!(shown(&s), !on);
        }
    })
}
