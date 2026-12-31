//! What tests/test_history_range.py, test_history_sort_scroll.py and test_history_timeline.py held of the C# window's
//! History list (ledger LED4).
use super::tests::record;
use super::*;
use crate::{actions::tests::*, data::Data, page::Book};
use car_platform::ui::window::{Pointer, Press};
use car_surface::wire::{Part, PendingRow};
use car_ui::{
    access::Act,
    list::providers::{Part as Target, Providers},
};

fn row(json: &str) -> PendingRow {
    PendingRow::read(car_machine::json::Value::Object(map(json))).unwrap()
}
fn with(rows: Vec<PendingRow>) -> Data {
    let mut d = data("history");
    d.snapshot.as_mut().unwrap().history = Part::Got(rows);
    d
}

#[test]
fn the_date_filter_ends_with_custom_and_only_a_pick_takes_it() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let dates = dates(&w, &Filter::default());
    assert_eq!(
        dates.items(),
        [
            "All time",
            "Last 24 hours",
            "Last 7 days",
            "Last 30 days",
            "Custom..."
        ]
    );
    assert!(dates.pick_only_last);
}

#[test]
fn each_filter_offers_every_value_its_rows_have_once_after_all() {
    let rows = [
        ("1", "t1", "Alpha", "usage_limit", "recovered", "recovered"),
        ("2", "t1", "Alpha", "usage_limit", "recovered", "recovered"),
        ("3", "t2", "Beta", "server_5xx", "failed", "stopped_by_user"),
        ("4", "t3", "Gamma", "server_5xx", "failed", "scheduled"),
        ("5", "t2", "Beta", "network_transient", "recovered", "recovered"),
    ]
    .map(|(id, thread, name, category, state, code)| {
        row(&format!(
            r#"{{"interruption_id":"{id}","thread_id":"{thread}","thread_name":"{name}","category":"{category}","state":"{state}","code":"{code}","detected_at":{id}}}"#
        ))
    });
    let d = with(Vec::from(rows));
    matrix(false, |layout, _, _| {
        let mut h = History::default();
        let mut s = mount(layout, &d, &mut Book::default());
        let mut v = view(&mut s, &d, layout);
        let host = v.tree.add(v.host, table::column(), None).unwrap();
        v.host = host;
        let mut nodes = crate::page::Nodes::default();
        v.nodes = &mut nodes;
        h.build(&mut v);
        h.update(&mut v);
        let keys = |i: usize| {
            let mut keys: Vec<_> = h.filter.choices[i].iter().map(|c| c.0.clone()).collect();
            keys.sort();
            keys
        };
        assert_eq!(
            keys(0),
            ["thread t1\u{1f}", "thread t2\u{1f}", "thread t3\u{1f}"]
        );
        assert_eq!(
            keys(1),
            [
                "reason network_transient",
                "reason server_5xx",
                "reason usage_limit"
            ]
        );
        assert_eq!(
            keys(2),
            ["code recovered", "code scheduled", "code stopped_by_user"]
        );
        for (i, all) in ALL.iter().enumerate() {
            let combo = h.fields.combo(i);
            assert_eq!(combo.items().len(), 4, "{i}: All, then each value once");
            assert_eq!(combo.items()[0], v.word(all));
            let mut said = combo.items().to_vec();
            said.dedup();
            assert_eq!(said.len(), 4, "{i}");
        }
        assert_eq!(h.fields.combo(3).items().len(), 5);
    })
}

#[test]
fn the_date_filter_keeps_what_happened_inside_its_range() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let now = d.now as i64;
    let kept = |date| {
        let records = Vec::from(
            [
                ("hour", 3600),
                ("three", 259200),
                ("ten", 864000),
                ("forty", 3456000),
            ]
            .map(|(key, age)| record(key, now - age, false)),
        );
        let mut f = Filter {
            date,
            ..Default::default()
        };
        f.keep(&w, records, &Order::default())
            .into_iter()
            .map(|r| r.1.key)
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(0), ["hour", "three", "ten", "forty"]);
    assert_eq!(kept(1), ["hour"]);
    assert_eq!(kept(2), ["hour", "three"]);
    assert_eq!(kept(3), ["hour", "three", "ten"]);
}

#[test]
fn the_kind_filter_tells_a_message_from_a_recovery() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let records = || {
        let mut message = record("done 5", 20, true);
        let mut m = message.0.record().to_row().clone();
        m.insert("row_kind".into(), "message_done".into());
        message.0 = PendingRow::read(car_machine::json::Value::Object(m)).unwrap();
        vec![record("a", 30, false), message, record("b", 10, false)]
    };
    let mut f = Filter::default();
    f.keep(&w, records(), &Order::default());
    let kinds: Vec<_> = f.choices[1].iter().map(|c| c.0.clone()).collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.iter().any(|k| k == "row message_done"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k.starts_with("reason ")), "{kinds:?}");
    f.keys[1] = "row message_done".into();
    let kept: Vec<_> = f
        .keep(&w, records(), &Order::default())
        .into_iter()
        .map(|r| r.1.key)
        .collect();
    assert_eq!(kept, ["done 5"]);
}

#[test]
fn a_sort_with_nothing_selected_starts_at_the_top() {
    matrix(false, |layout, _, _| {
        let fill = |newest| {
            (1..=newest)
                .rev()
                .map(|t| record(&t.to_string(), t, false).0)
                .collect()
        };
        let mut d = with(fill(81));
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        // The row chosen when the list was first filled goes away with the next read: none is chosen.
        d.snapshot.as_mut().unwrap().history = Part::Got(fill(80));
        d.snapshot_revision += 1;
        book.update(&mut view(&mut s, &d, layout));
        let id = s.nodes.id(LIST).unwrap();
        let at = car_ui::controls::Where {
            clock: layout.clock,
            flow: s.room.flow,
            scale: s.room.scale,
            rect: s.tree.rect(id),
        };
        let mut p = Providers::default();
        // Scrolled far down with no row chosen: a click on a heading, the first and every one after it.
        for first in ["1", "80"] {
            s.tree.change::<car_ui::list::List>(id, |l| {
                l.perform(at, None, Act::ScrollTo(100.));
                Some(Change::Look)
            });
            assert!(list(&s).selected().is_none());
            let (nodes, _) = p.read(&s.tree, layout.clock, "", None, s.room.flow);
            let top = |p: &Providers, nodes: &[car_ui::access::Node], key: &str| {
                nodes.iter().any(|n| {
                    n.shown.h > 0
                        && matches!(p.target(n.key), Some((_, Target::Row(k))) if k == key)
                })
            };
            assert!(
                !top(&p, &nodes, &list(&s).rows()[0].key),
                "the list is scrolled"
            );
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
            assert_eq!(list(&s).rows()[0].key, first);
            assert!(list(&s).selected().is_none());
            let (nodes, _) = p.read(&s.tree, layout.clock, "", None, s.room.flow);
            assert!(top(&p, &nodes, first), "{first}");
        }
    })
}
