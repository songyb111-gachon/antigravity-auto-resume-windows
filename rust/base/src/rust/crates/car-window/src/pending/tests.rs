use super::*;
use crate::{
    actions::tests::*,
    data::{Read, tests::golden},
    page::{Ask, Book, ResultOf},
};
use car_machine::json::Value;
use car_surface::wire::{Part, PendingRow};
use car_ui::{
    controls::{Control, Input, Key as ButtonKey},
    dialog::Outcome,
    list::Context,
};

#[test]
fn lifecycle_late_words_wait_for_the_row_and_its_dialog() {
    let mut d = data("pending");
    let Part::Got(rows) = &d.snapshot.as_ref().unwrap().pending else {
        panic!()
    };
    let row = rows[0].record().to_row();
    d.row_request = Some(format!(
        "message:{}:{}",
        text(row, "interruption_id").unwrap(),
        text(row, "thread_id").unwrap()
    ));
    let mut b = Book::default();
    b.page(crate::pages::STANDARD[1]);
    d.busy.change(false, true);
    b.deliver("pending", Message::Tick, &d);
    b.flush(&mut d, 0);
    d.busy.change(false, false);
    assert!(b.opening(&d));
    for _ in 0..2 {
        b.deliver("pending", Message::Tick, &d);
        b.flush(&mut d, 0);
    }
    assert!(b.opening(&d));
    assert_eq!(b.dialogs.len(), 1);
    b.dialogs.clear();
    assert!(!b.opening(&d));
}

#[test]
fn pending_layout_and_destructive_default() {
    let d = data("pending");
    matrix(true, |layout, setter, skin| {
        let mut book = Book::default();
        let shell = mount(layout, &d, &mut book);
        audit(&shell, layout, skin);
        assert_eq!(
            shell.tree.pixels(shell.nodes.id("records.card").unwrap()).h,
            shell
                .tree
                .pixels(shell.nodes.id("pending.explain").unwrap())
                .h
        );
        assert_eq!(
            shell.nodes.key(shell.nodes.stops[6]),
            Some("pending.rescan")
        );
        let mut changed = data("pending");
        if let Part::Got(rows) = &mut changed.snapshot.as_mut().unwrap().pending {
            for row in rows {
                let mut m = row.record().to_row().clone();
                let mut overlays = crate::display::items(&m, "overlays").to_vec();
                overlays.push("codex_changed".into());
                m.insert("overlays".into(), Value::Array(overlays));
                *row = PendingRow::read(Value::Object(m)).unwrap();
            }
        }
        let shown = mount(layout, &changed, &mut Book::default());
        let overlay = crate::hero::word(layout.locale, "overlay.codex_changed");
        assert!(!list(&shown).rows().is_empty());
        for row in list(&shown).rows() {
            assert!(row.cells[1].contains(&overlay), "{:?} {overlay}", row.cells);
        }
        audit(&shown, layout, skin);
        book.send(Message::Press("pending.cancel_recovery"), &d);
        let mut d = data("pending");
        book.flush(&mut d, 0);
        let (_, _, Ask::Dialog(make)) = book.dialogs.pop_front().unwrap() else {
            panic!()
        };
        let q = make(setter, layout.measure, layout.room, skin).unwrap();
        assert_eq!(q.focus, q.cancel);
        assert_ne!(q.default, q.accept);
        check_dialog(&q, setter, skin, layout.measure);
    })
}
#[test]
fn loading_failure_and_empty_are_distinct_and_bad_ground_fails() {
    matrix(true, |layout, _, skin| {
        let mut d = Data::new();
        d.page = "pending".into();
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let id = s.nodes.id("records.empty").unwrap();
        for word in ["status.loading", "pending.unavailable", "pending.empty"] {
            match word {
                "pending.unavailable" => {
                    d.complete(Read::Dashboard, Err(crate::bridge::Error::Lost), 1)
                }
                "pending.empty" => {
                    d.complete(Read::Dashboard, golden("dashboard"), 2);
                    d.snapshot.as_mut().unwrap().pending = Part::Got(vec![])
                }
                _ => {}
            }
            book.update(&mut view(&mut s, &d, layout));
            s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            assert_eq!(list(&s).wait.waiting(), word == "status.loading");
            assert_eq!(
                s.tree.get::<car_ui::list::Empty>(id).unwrap().name(),
                d.word(layout.locale, word)
            );
            audit(&s, layout, skin);
        }
        let id = s.nodes.id(LIST).unwrap();
        assert!(
            seated(&s.tree, id, s.page, layout, skin)
                .iter()
                .any(|s| s.contains("wrong list ground"))
        );
    })
}
#[path = "sortlists.rs"]
mod sortlists;
fn row(i: usize) -> PendingRow {
    PendingRow::read(Value::Object(map(&format!(r#"{{"interruption_id":"{i}","thread_id":"t{i}","code":"scheduled","eligible_at":1800000020,"recovery_attempts":19,"attempt_limit":6}}"#)))).unwrap()
}

#[test]
fn measured_pending_rows_gates_and_menu_keep_their_device_positions() {
    use car_platform::ui::Pixels;
    use car_ui::{layout::Flow, render_job::Misses};
    measured(|layout| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(0), row(1)]);
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let rtl = layout.room.flow == Flow::RightToLeft;
        let at = |s: &crate::header::Shell, name| {
            let mut p = s.tree.pixels(s.nodes.id(name).unwrap());
            if rtl {
                p.x = 1500 - p.x - p.w;
            }
            p
        };
        assert_eq!(at(&s, LIST), Pixels::new(36, 221, 1021, 599));
        assert_eq!(at(&s, "pending.as_of").y, 282);
        assert_eq!(at(&s, "pending.gates"), Pixels::new(1117, 311, 330, 497));
        let mut gates = Gates::default();
        gates.checks.rows = vec![("check".into(), "ready".into(), Token::Success); 13];
        let r = s.tree.rect(s.nodes.id("pending.gates").unwrap());
        let (body, h, _) = gates.arrange(layout.measure, r, layout.room.flow);
        let px = |d: f32| (d * 1.5).round() as i32;
        let track = gates.track.get();
        assert_eq!((px(body.w), px(h), px(body.y + h)), (294, 42, 353));
        assert_eq!(px(track.x), if rtl { 57 } else { 1425 });
        assert_eq!((px(track.y), px(track.w), px(track.h)), (315, 18, 489));

        let misses = Misses::default();
        let answers = Answers::read(&"[]".parse().unwrap(), &misses);
        let mut notes = vec![];
        for frame in [
            r#"{"selected":{"pending":1},"menu":{"at":"task.0"}}"#,
            r#"{"busy":true}"#,
            r#"{"dialog":{"kind":"timeline"}}"#,
        ] {
            book.render(
                Frame(&frame.parse().unwrap()),
                &mut view(&mut s, &d, layout),
                &answers,
                &mut notes,
            );
            s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            assert_eq!(at(&s, "task.0"), Pixels::new(36, 252, 1021, 52));
            assert_eq!(at(&s, "task.1").y, 304);
            assert_eq!(at(&s, "pending.gates").y, 311);
            if frame.contains("menu") {
                // The card starts at the physical row centre. Its pad and the
                // first item's margin are independent of the reading direction.
                let p = s.tree.pixels(s.nodes.id("menu.0").unwrap());
                assert_eq!(p.x, if rtl { 959 } else { 552 });
                assert_eq!((p.y, p.h), (286, 36));
            } else {
                assert!(list(&s).selected().is_none());
            }
        }
        assert!(misses.all().is_empty());
        assert!(s.nodes.id("dialog.window").is_none());
    });
}
#[test]
fn selection_focus_top_and_cancel_follow_identity_across_refresh_and_remount() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got((0..60).map(row).collect());
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let id = s.nodes.id(LIST).unwrap();
        s.nodes.focused = Some(id);
        let mut v = view(&mut s, &d, layout);
        let at = table::at(&v, id);
        v.tree.change::<List>(id, |l| {
            assert_eq!(l.rows()[0].cells[4], "19/6");
            table::select(l, at, Some("35"));
            l.modified(at, ButtonKey::Down, true, false);
            Some(Change::Look)
        });
        let top = t_top(&v);
        b.input(
            &Event::Key(car_platform::ui::window::Key {
                code: 38,
                held: car_platform::ui::window::Held {
                    control: true,
                    ..Default::default()
                },
                down: true,
                again: false,
            }),
            Some(LIST),
            &mut v,
        );
        b.send(Message::Press("pending.cancel_recovery"), &d);
        b.flush(&mut d, 0);
        let (owner, tag, _) = b.dialogs.pop_front().unwrap();
        d.snapshot.as_mut().unwrap().pending = Part::Got((1..60).map(row).collect());
        d.snapshot_revision += 1;
        b.update(&mut view(&mut s, &d, layout));
        assert_eq!(t_top(&view(&mut s, &d, layout)), top);
        s = mount(layout, &d, &mut b);
        assert_eq!(list(&s).selected().unwrap().key, "35");
        assert_eq!(list(&s).focused().unwrap().key, "35");
        assert_eq!(t_top(&view(&mut s, &d, layout)), top);
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(9)]);
        d.snapshot_revision += 1;
        b.update(&mut view(&mut s, &d, layout));
        s = mount(layout, &d, &mut b);
        assert!(list(&s).selected().is_none());
        for _ in 0..2 {
            b.deliver(
                owner,
                Message::Answered(tag, ResultOf::Dialog(Outcome::Accept, None)),
                &d,
            )
        }
        b.flush(&mut d, 0);
        let calls = d.drain();
        assert_eq!(calls.len(), 1);
        let (Read::Page(n), call) = &calls[0] else {
            panic!()
        };
        assert_eq!(call.argument, r#"{"interruption_id":"35"}"#);
        d.page = "overview".into();
        let _ = mount(layout, &d, &mut b);
        b.reply(*n, golden("cancel"), &mut d);
        b.flush(&mut d, 0);
        assert_eq!(
            d.drain().iter().map(|p| p.0).collect::<Vec<_>>(),
            [Read::Dashboard]
        );
    })
}
fn t_top(v: &View<'_>) -> String {
    use car_ui::list::providers::{Part, Providers};
    let mut p = Providers::default();
    let (nodes, _) = p.read(v.tree, v.clock, "", None, v.room.flow);
    nodes
        .iter()
        .find_map(|n| match p.target(n.key) {
            Some((_, Part::Row(k))) if n.shown.h > 0 => Some(k.clone()),
            _ => None,
        })
        .unwrap()
}
#[test]
fn external_request_checks_both_ids_waits_and_is_spent() {
    let mut d = data("pending");
    let first = match &d.snapshot.as_ref().unwrap().pending {
        Part::Got(rows) => rows[0].record().to_row(),
        _ => panic!(),
    };
    let id = text(first, "interruption_id").unwrap().to_owned();
    d.row_request = Some(format!(
        "once_words:{id}:{}",
        text(first, "thread_id").unwrap()
    ));
    let mut p = Pending::default();
    let mut out = vec![];
    d.busy.change(false, true);
    p.receive(Message::Tick, &d, &mut out);
    assert!(out.is_empty());
    d.busy.change(false, false);
    for _ in 0..2 {
        p.receive(Message::Tick, &d, &mut out)
    }
    assert!(
        matches!(&out[..],[Effect::Tool("once_words",Value::Object(r))] if text(r,"interruption_id")==Some(&id))
    );
    d.row_request = Some(format!("message:{id}:22222222-2222-7222-8222-222222222222"));
    d.snapshot_revision += 1;
    d.row_generation += 1;
    p.receive(Message::Tick, &d, &mut out);
    assert_eq!(out.len(), 1);
}
#[test]
fn held_gate_reason_once_words_and_menu_ignore_the_switch() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending=Part::Got(vec![PendingRow::read(Value::Object(map(r#"{"interruption_id":"r","thread_id":"t","hold":"account_changed","gates":{"consent":["BLOCK","observe_only"],"engine_compatible":["WAIT","held"]},"once_words":true,"code":"scheduled"}"#))).unwrap()]);
        let mut s = mount(layout, &d, &mut Book::default());
        let g = s
            .tree
            .get::<Gates>(s.nodes.id("pending.gates").unwrap())
            .unwrap();
        assert_eq!(g.checks.rows.len(), 13);
        assert_eq!(
            g.checks.body,
            format!(
                "{}\n{}",
                d.word("en", "why.account_changed"),
                d.word("en", "explain.once_words")
            )
        );
        let v = view(&mut s, &d, layout);
        let id = v.nodes.id(LIST).unwrap();
        let at = table::at(&v, id);
        v.tree.change::<List>(id, |l| {
            let p = car_platform::ui::Point::new(at.rect.x + 20., at.rect.y + l.header + 10.);
            assert_eq!(
                l.context(at, Context::Double(p)),
                Some(Hit::Menu("r".into()))
            );
            assert_eq!(
                l.context(
                    at,
                    Context::Double(car_platform::ui::Point::new(at.rect.end_x() - 20., p.y))
                ),
                None
            );
            assert_eq!(
                l.handle(at, Input::KeyDown(ButtonKey::Space)).event,
                Some(Hit::Toggle("r".into()))
            );
            assert_eq!(l.handle(at, Input::KeyDown(ButtonKey::Space)).event, None);
            None
        });
    });
}

fn key(code: u16) -> Event {
    Event::Key(car_platform::ui::window::Key {
        code,
        held: Default::default(),
        down: true,
        again: false,
    })
}
#[test]
fn popup_keyboard_opens_the_right_branch_and_issues_once() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(0), row(1)]);
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        s.nodes.focused = s.nodes.id(LIST);
        for k in [40, 93, 39, 13] {
            assert!(
                book.input(&key(k), Some(LIST), &mut view(&mut s, &d, layout)),
                "{k}"
            );
        }
        book.flush(&mut d, 0);
        let calls = d.drain();
        assert_eq!(calls.len(), 1);
        let (_, call) = &calls[0];
        assert_eq!(call.command, "postpone");
        assert_eq!(
            call.argument,
            r#"{"interruption_id":"1","thread_id":"t1","preset":"30_minutes"}"#
        );
    })
}
#[test]
fn job_targets_the_rows_and_menu_and_uses_the_pinned_answer() {
    use car_ui::render_job::Misses;
    matrix(false, |layout, _, _| {
        let d = data("pending");
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let before = s.tree.pixels(s.nodes.id(LIST).unwrap());
        let misses = Misses::default();
        let a = Answers::read(
            &r#"[{"command":"retry-now","reply":{"ok":true,"result":{"usage_check":"asked"}}}]"#
                .parse()
                .unwrap(),
            &misses,
        );
        let mut notes = vec![];
        for raw in [
            r#"{"selected":{"pending":0},"hover":"menu.0","menu":{"at":"task.0","appear_ms":80},"explain":{"notches":1}}"#,
            r#"{"menu":{"close_ms":34},"selected":{"pending":0},"hover":"task.0"}"#,
        ] {
            book.render(
                Frame(&raw.parse().unwrap()),
                &mut view(&mut s, &d, layout),
                &a,
                &mut notes,
            );
            s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            let rect = |name| s.tree.pixels(s.nodes.id(name).unwrap());
            assert!(rect("task.0").y > before.y);
            assert!(rect("menu.0").w > 0);
            assert_eq!(before, rect(LIST));
        }
        let raw = r#"{"selected":{"pending":0},"answered":"retry-now"}"#;
        book.render(
            Frame(&raw.parse().unwrap()),
            &mut view(&mut s, &d, layout),
            &a,
            &mut notes,
        );
        assert!(notes.is_empty() && misses.all().is_empty());
        assert_eq!(
            s.tree
                .get::<Label>(s.nodes.id("pending.note").unwrap())
                .unwrap()
                .name(),
            d.word("en", "retry.checking_usage")
        );
    })
}
#[test]
fn tick_rewrites_only_the_countdown_until_a_new_read() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(1)]);
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        let mut cells = list(&s).rows()[0].cells.clone();
        d.now += 21.;
        b.send(Message::Tick, &d);
        b.update(&mut view(&mut s, &d, layout));
        assert_ne!(cells[3], d.word("en", "pending.due"));
        cells[3] = d.word("en", "pending.due");
        assert_eq!(cells, list(&s).rows()[0].cells);
        assert!(d.drain().is_empty());
    })
}

#[test]
fn virtual_menu_entry_uses_the_opening_row_once() {
    use car_ui::{
        access::Act,
        list::providers::{Part as Target, Providers},
    };
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row(0), row(1)]);
        let mut b = Book::default();
        let mut s = mount(layout, &d, &mut b);
        s.nodes.focused = s.nodes.id(LIST);
        let mut routes = Providers::default();
        let list = s.nodes.id(LIST).unwrap().key();
        let (nodes, _) = routes.read(&s.tree, layout.clock, "", s.nodes.focused, s.room.flow);
        assert!(
            nodes
                .iter()
                .any(|n| matches!(routes.target(n.key),Some((id,Target::Cell(_, _))) if id==list))
        );
        for act in [Act::Choose, Act::Focus] {
            b.perform(
                Message::Virtual(LIST, act, Target::Row("1".into())),
                &mut view(&mut s, &d, layout),
            );
        }
        assert!(b.input(&key(93), Some(LIST), &mut view(&mut s, &d, layout)));
        for depth in 0..2 {
            let (nodes, _) = routes.read(&s.tree, layout.clock, "", s.nodes.focused, s.room.flow);
            let choices = nodes
                .iter()
                .filter_map(|n| routes.target(n.key))
                .filter(|(_, p)| **p == Target::Entry(depth, 0))
                .collect::<Vec<_>>();
            assert_eq!(choices.len(), 1);
            let (owner, part) = choices[0];
            assert_eq!(owner, s.nodes.id("pending.menu").unwrap().key());
            let mut v = view(&mut s, &d, layout);
            b.perform(
                Message::Virtual("pending.menu", Act::Press, part.clone()),
                &mut v,
            );
        }
        b.flush(&mut d, 0);
        let calls = d.drain();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1.command, "postpone");
        assert_eq!(
            calls[0].1.argument,
            r#"{"interruption_id":"1","thread_id":"t1","preset":"30_minutes"}"#
        );
    })
}

#[test]
fn mend_second_switch_uses_its_own_thread() {
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(
            ["a", "b"]
                .map(|t| {
                    let mut m = map(r#"{"interruption_id":"repeat","thread_enabled":true}"#);
                    m.insert("thread_id".into(), t.into());
                    PendingRow::read(Value::Object(m)).unwrap()
                })
                .into(),
        );
        let mut book = Book::default();
        let mut shell = mount(layout, &d, &mut book);
        shell.nodes.focused = shell.nodes.id(LIST);
        for code in [40, 32] {
            book.input(
                &Event::Key(car_platform::ui::window::Key {
                    code,
                    held: Default::default(),
                    down: true,
                    again: false,
                }),
                Some(LIST),
                &mut view(&mut shell, &d, layout),
            );
        }
        book.flush(&mut d, 0);
        assert_eq!(
            d.drain()[0].1.argument,
            r#"{"interruption_id":"repeat","thread_id":"b","enabled":false}"#
        );
    })
}

#[test]
fn mend_coalesced_dashboard_holds_the_request_for_the_fresh_rows() {
    let mut d = data("pending");
    d.f5();
    d.queued_row = Some("once_words:row:thread".into());
    d.after_change();
    d.complete(Read::Dashboard, golden("dashboard"), 10);
    assert!(d.row_request.is_none());
    d.complete(Read::Dashboard, golden("dashboard"), 1010);
    assert_eq!(d.row_request.as_deref(), Some("once_words:row:thread"));
}
#[test]
fn mend_late_status_cannot_replay_the_row_dialog() {
    let mut d = data("pending");
    let Part::Got(rows) = &d.snapshot.as_ref().unwrap().pending else {
        panic!()
    };
    let row = rows[0].record().to_row();
    d.row_request = Some(format!(
        "message:{}:{}",
        text(row, "interruption_id").unwrap(),
        text(row, "thread_id").unwrap()
    ));
    let mut p = Pending::default();
    let mut out = vec![];
    p.receive(Message::Tick, &d, &mut out);
    assert!(matches!(out.as_slice(), [Effect::Tool("message", _)]));
    d.complete(Read::Status, golden("status"), 2000);
    p.receive(Message::Tick, &d, &mut out);
    assert_eq!(out.len(), 1);
}

/// WaitsTests.test_the_attempts_cell_keeps_the_count_beside_the_limit.
#[test]
fn the_attempts_cell_keeps_the_count_beside_the_limit() {
    matrix(false, |layout, _, _| {
        for (fields, said) in [
            (r#""recovery_attempts":19,"attempt_limit":6"#, "19/6"),
            (r#""recovery_attempts":3,"attempt_limit":4"#, "3/4"),
            (r#""recovery_attempts":0,"attempt_limit":null"#, "0"),
            (r#""recovery_attempts":2"#, "2"),
        ] {
            let row =
                format!(r#"{{"interruption_id":"r","thread_id":"t","code":"scheduled",{fields}}}"#);
            let row = PendingRow::read(Value::Object(map(&row))).unwrap();
            let mut d = data("pending");
            d.snapshot.as_mut().unwrap().pending = Part::Got(vec![row]);
            let s = mount(layout, &d, &mut Book::default());
            assert_eq!(list(&s).rows()[0].cells[4], said, "{fields}");
        }
    })
}

/// KeptInStepTests.test_why_it_is_waiting_lists_the_watchers_checks_in_its_order.
#[test]
fn the_reasons_are_the_watchers_checks_in_its_order() {
    use car_machine::vocab_gen::domain_vocabulary::GateName;
    let checks: Vec<_> = GateName::ALL.iter().map(|g| g.as_str()).collect();
    assert_eq!(explain::ORDER.to_vec(), checks);
}

#[path = "press_tests.rs"]
mod press_tests;

#[test]
fn changed_state_paints_once_and_equal_snapshots_leave_rows_and_checks_alone() {
    crate::pages::statistics::audit::matrix_one("en", |layout, _, _| {
        let row = |code: &str| {
            let mut record = map(
                r#"{"interruption_id":"r","thread_id":"t","gates":{"consent":["BLOCK","observe_only"]}}"#,
            );
            record.insert("code".into(), code.into());
            Part::Got(vec![PendingRow::read(Value::Object(record)).unwrap()])
        };
        for page in ["pending", "history"] {
            let mut d = data(page);
            d.snapshot.as_mut().unwrap().pending = row("scheduled");
            let mut book = Book::default();
            let mut shell = mount(layout, &d, &mut book);
            assert!(!list(&shell).rows().is_empty());
            let first = list(&shell).rows()[0].cells.clone();
            if page == "pending" {
                assert_eq!(first[1], "retry scheduled");
                let gates = shell.nodes.id("pending.gates").unwrap();
                assert_eq!(
                    shell.tree.get::<Gates>(gates).unwrap().checks.rows.len(),
                    13
                );
            }
            shell.tree.take_dirty();
            for tick in 1..=5 {
                d.snapshot.as_mut().unwrap().pending = row(if tick < 3 {
                    "scheduled"
                } else {
                    "waiting_thread"
                });
                d.snapshot_revision += 1;
                book.send(Message::Tick, &d);
                book.update(&mut view(&mut shell, &d, layout));
                if tick == 3 && page == "pending" {
                    assert!(shell.tree.dirty());
                    shell
                        .tree
                        .arrange_slots(shell.room, layout.measure, &shell.slots);
                } else {
                    assert!(!shell.tree.is_stale(shell.room), "{page} {tick}");
                    assert!(!shell.tree.dirty(), "{page} {tick}");
                }
                let cells = &list(&shell).rows()[0].cells;
                if tick >= 3 && page == "pending" {
                    assert_eq!(cells[1], "waiting for the conversation");
                } else {
                    assert_eq!(cells, &first);
                }
                shell.tree.take_dirty();
            }
        }
    });
}
