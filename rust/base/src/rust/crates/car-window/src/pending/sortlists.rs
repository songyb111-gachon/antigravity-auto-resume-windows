use super::*;
use car_ui::{access::Act, list::providers::Part as Target};

fn sample(i: usize, at: i64, tries: i64) -> PendingRow {
    let mut m = row(i).record().to_row().clone();
    m.insert("eligible_at".into(), at.into());
    m.insert("recovery_attempts".into(), tries.into());
    m.insert("thread_enabled".into(), (i != 1).into());
    m.insert("category".into(), format!("kind{i}").into());
    m.insert("code".into(), format!("status{i}").into());
    PendingRow::read(m.into()).unwrap()
}

#[test]
fn displayed_order_only_and_refresh() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        let rows = || {
            vec![
                sample(2, 0, 2),
                sample(0, 1800000010, 10),
                sample(1, 1800000002, 0),
            ]
        };
        d.snapshot.as_mut().unwrap().pending = Part::Got(rows());
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let keys = |s: &crate::header::Shell| {
            list(s)
                .rows()
                .iter()
                .map(|r| r.key.as_str())
                .collect::<String>()
        };
        assert_eq!(keys(&s), "201");
        assert!(list(&s).columns.iter().all(|c| c.descending.is_none()));
        for (col, expected, down) in [
            (0, "012", false),
            (0, "210", true),
            (0, "012", false),
            (1, "012", false),
            (2, "012", false),
            (3, "012", true),
            (3, "102", false),
            (4, "021", true),
            (4, "120", false),
            (5, "201", true),
            (5, "120", false),
        ] {
            b.perform(
                Message::Virtual(LIST, Act::Press, Target::Heading(col)),
                &mut view(&mut s, &d, layout),
            );
            b.update(&mut view(&mut s, &d, layout));
            assert_eq!(keys(&s), expected, "column {col}");
            assert_eq!(list(&s).columns[col].descending, Some(down));
            assert_eq!(list(&s).selected().unwrap().key, "2");
            assert_eq!(list(&s).focused().unwrap().key, "2");
        }
        d.now += 3.;
        b.send(Message::Tick, &d);
        b.update(&mut view(&mut s, &d, layout));
        assert_eq!(keys(&s), "120");
        d.snapshot_revision += 1;
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(3), sample(1, 0, 1), row(2)]);
        b.update(&mut view(&mut s, &d, layout));
        assert_eq!(keys(&s), "132");
        assert_eq!(list(&s).selected().unwrap().key, "2");
        b.flush(&mut d, 0);
        assert!(d.drain().is_empty());
    })
}

#[test]
fn keyboard_and_row_menu_survive_reordering() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(2), row(0), row(1)]);
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let id = s.nodes.id(LIST).unwrap();
        s.nodes.focused = Some(id);
        let v = view(&mut s, &d, layout);
        let at = table::at(&v, id);
        v.tree.change::<List>(id, |l| {
            l.focus_heading(at, 0);
            Some(Change::Look)
        });
        for code in [39, 13, 9, 93] {
            assert!(b.input(&key(code), Some(LIST), &mut view(&mut s, &d, layout)));
            b.update(&mut view(&mut s, &d, layout));
        }
        assert_eq!(list(&s).columns[1].descending, Some(false));
        b.perform(
            Message::Virtual(LIST, Act::Press, Target::Heading(0)),
            &mut view(&mut s, &d, layout),
        );
        b.update(&mut view(&mut s, &d, layout));
        assert_eq!(list(&s).rows()[2].key, "2");
        assert_eq!(list(&s).menu_target().unwrap().key, "2");
        for depth in 0..2 {
            b.perform(
                Message::Virtual("pending.menu", Act::Press, Target::Entry(depth, 0)),
                &mut view(&mut s, &d, layout),
            );
        }
        b.flush(&mut d, 0);
        assert!(d.drain()[0].1.argument.contains("t2"));
    })
}

#[test]
fn a_key_held_with_control_over_a_heading_reaches_no_row() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(2), row(0), row(1)]);
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let id = s.nodes.id(LIST).unwrap();
        s.nodes.focused = Some(id);
        let v = view(&mut s, &d, layout);
        let at = table::at(&v, id);
        v.tree.change::<List>(id, |l| {
            l.focus_heading(at, 0);
            Some(Change::Look)
        });
        let mut held = key(32);
        let car_platform::ui::window::Event::Key(k) = &mut held else {
            unreachable!()
        };
        k.held.control = true;
        let before = list(&s).selected().unwrap().key.clone();
        assert!(!b.input(&held, Some(LIST), &mut view(&mut s, &d, layout)));
        b.flush(&mut d, 0);
        assert!(d.drain().is_empty());
        assert_eq!(list(&s).selected().unwrap().key, before);
        // Out of the headings the same key is the row's.
        b.input(&key(27), Some(LIST), &mut view(&mut s, &d, layout));
        assert!(b.input(&held, Some(LIST), &mut view(&mut s, &d, layout)));
    })
}

#[test]
fn spoken_direction_and_scrolled_row_survive_a_heading_press() {
    use car_ui::list::providers::Providers;
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending =
            Part::Got((0..100).map(|i| sample(i, 0, i as i64)).collect());
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let id = s.nodes.id(LIST).unwrap();
        let v = view(&mut s, &d, layout);
        let at = table::at(&v, id);
        v.tree.get::<List>(id).unwrap().show(at, 60);
        let mut anchor = None;
        for status in ["sort.default", "sort.descending", "sort.ascending"] {
            let mut providers = Providers::default();
            let (nodes, _) = providers.read(&s.tree, layout.clock, "", Some(id), s.room.flow);
            let top = nodes
                .iter()
                .find_map(|n| match providers.target(n.key) {
                    Some((_, Target::Row(k))) if n.shown.h > 0 => Some(k.clone()),
                    _ => None,
                })
                .unwrap();
            assert_eq!(anchor.get_or_insert_with(|| top.clone()), &top);
            let heading = nodes
                .iter()
                .find(|n| matches!(providers.target(n.key), Some((_, Target::Heading(4)))))
                .unwrap();
            assert_eq!(
                heading.said.item_status,
                car_words::l10n::text(status, layout.locale, &[]).unwrap()
            );
            b.perform(
                Message::Virtual(LIST, Act::Press, Target::Heading(4)),
                &mut view(&mut s, &d, layout),
            );
            b.update(&mut view(&mut s, &d, layout));
        }
    })
}
