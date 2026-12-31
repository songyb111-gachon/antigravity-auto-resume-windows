use super::*;
use crate::{actions::tests::*, data::tests::golden, display::object, page::Book, plug::NoPlug};
use car_surface::wire::Reply;
use car_ui::render_job::Misses;
#[test]
fn merge_deliveries_and_keep_equal_and_missing_times_stable() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = map(r#"{"thread_id":"t","interruption_id":"r"}"#);
    let result = map(
        r#"{"events":[{"code":"detected","at":20,"to_code":"scheduled","reason":"internal"},{"code":"claim","at":30},{"code":"unknown"}],"receipts":[{"kind":"seen","at":25},{"kind":"uncertain","at":20},{"kind":"queued"},{"kind":"ignore","at":1}]}"#,
    );
    let mut j = Journal::read(&row, &result, &w);
    let keys = |j: &Journal| {
        j.lines
            .iter()
            .map(|l| l.row.key.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(&j), ["0", "4", "5", "3", "1", "2"]);
    assert_eq!(j.lines[0].row.cells[2], w.s("code.scheduled"));
    assert_eq!(j.lines[1].row.cells[1], w.s("receipt.uncertain"));
    assert_eq!(j.lines[5].row.cells[1], "unknown");
    struct Detail;
    impl WindowPlug for Detail {
        fn timeline_line(&self, _: &PendingRow, s: &mut String) {
            s.push('!')
        }
    }
    j.extend(&Detail);
    j.extend(&Detail);
    assert_eq!(j.lines[5].row.cells[2], "!");
    assert!(j.lines[1].row.cells[2].is_empty());
}
#[test]
fn timeline_layout_focus_columns_and_caption_only() {
    let d = data("history");
    let Reply::Ok(m) = golden("timeline").unwrap() else {
        panic!()
    };
    let mut result = object(&m, "result").unwrap().clone();
    let mut events = items(&result, "events").to_vec();
    for (i, (code, state)) in [
        ("detected", "waiting_reset"),
        ("state", "scheduled"),
        ("claim", "submission_claimed"),
        ("submitted", "submitted"),
        ("correlated", "turn_running"),
        ("retry_now", "scheduled"),
        ("release_claim", "outcome_unverified"),
        ("continuation_after_user_turn", "no_progress"),
        ("dispatched_while_paused", "submission_unknown"),
        ("state", "recovered"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut e = Map::new();
        e.insert("at".into(), Value::Float(1.8e9 + 3600. * i as f64));
        e.insert("code".into(), code.into());
        e.insert("to_code".into(), state.into());
        events.push(Value::Object(e));
    }
    result.insert("events".into(), Value::Array(events));
    let car_surface::wire::Part::Got(rows) = &d.snapshot.as_ref().unwrap().pending else {
        panic!()
    };
    let row = rows[0].record().to_row();
    matrix(true, |layout, setter, skin| {
        let w = Words {
            locale: layout.locale,
            data: &d,
        };
        let mut j = Journal::read(row, &result, &w);
        j.extend(&NoPlug);
        j.maximise = layout.commands[1].clone();
        let n = j.lines.len();
        let (q, id) = j.build(setter, layout.measure, layout.room, skin).unwrap();
        // BuildTimeline sets the client before SoftDialog.BuildTitle adds
        // the strip. DialogListCard keeps CardRoom and ListCard's own inset.
        let px = |x: f32| (x * layout.room.scale).round_ties_even() as i32;
        let title = q.tree.pixels(q.strip).h;
        assert_eq!((q.room.width, q.room.height - title), (px(640.), px(420.)));
        let card = q.tree.pixels(q.card);
        assert_eq!((card.x, card.y), (px(16.), title + px(16.)));
        assert_eq!(card.w, px(640.) - 2 * px(16.));
        assert_eq!(card.h, px(420.) - px(16.) - px(17.));
        let rows = q.tree.pixels(id);
        assert_eq!((rows.x, rows.y), (card.x + px(8.), card.y + px(8.)));
        assert_eq!((rows.w, rows.h), (card.w - 2 * px(8.), card.h - 2 * px(8.)));
        let list = q.tree.get::<List>(id).unwrap();
        assert_eq!(
            list.columns.iter().map(|c| c.weight).collect::<Vec<_>>(),
            [140, 250, 220]
        );
        assert_eq!(list.rows().len(), n);
        assert!(n > 0);
        assert!(q.accept.is_none() && q.cancel.is_none());
        assert_eq!(q.focus, Some(id));
        assert!(q.stops().contains(&id));
        assert!(q.maximise.is_some());
        check_dialog(&q, setter, skin, layout.measure);
        let issues = seated(&q.tree, id, q.card, layout, skin);
        assert!(
            issues.is_empty(),
            "{} {} {issues:?}",
            layout.locale,
            q.room.scale
        );
    })
}
#[test]
fn render_reads_only_canned_answers_and_releases_the_overlay() {
    matrix(false, |layout, _, _| {
        for page in ["pending", "history"] {
            let d = data(page);
            let mut book = Book::default();
            let mut s = crate::actions::tests::mount(layout, &d, &mut book);
            let misses = Misses::default();
            let a=Answers::read(&r#"[{"command":"timeline","reply":{"ok":true,"result":{"events":[{"code":"detected"}]}}},{"command":"retry-now","reply":{"ok":true,"result":{}}}]"#.parse().unwrap(),&misses);
            let mut notes = vec![];
            for (raw, shown) in [
                (
                    r#"{"dialog":{"kind":"timeline","appear_ms":120},"hover":"dialog.close","selected":{"pending":0}}"#,
                    true,
                ),
                (r#"{}"#, false),
            ] {
                let mut v = view(&mut s, &d, layout);
                book.render(Frame(&raw.parse().unwrap()), &mut v, &a, &mut notes);
                let overlay = v
                    .tree
                    .get::<Still>(v.nodes.id("timeline.overlay").unwrap())
                    .unwrap();
                assert_eq!(overlay.dialog.borrow().is_some(), shown, "{notes:?}");
                if shown {
                    let id = v.nodes.id("dialog.close").unwrap();
                    let window = v.nodes.id("dialog.window").unwrap();
                    let (close, height) = overlay
                        .dialog
                        .borrow()
                        .as_ref()
                        .map(|d| (d.tree.pixels(d.close), d.room.height))
                        .unwrap();
                    let top = (618 - height) / 2;
                    assert!(height > 420);
                    s.tree.arrange_slots(s.room, layout.measure, &s.slots);
                    let actual = s.tree.pixels(id);
                    let body = s.tree.pixels(window);
                    assert_eq!((body.x, body.y, body.w, body.h), (180, top, 640, height));
                    assert_eq!(
                        (actual.x, actual.y, actual.w, actual.h),
                        (180 + close.x, top + close.y, close.w, close.h)
                    );
                }
            }
            assert!(notes.is_empty());
            assert!(misses.all().is_empty());
        }
    })
}

#[test]
fn mend_unmounted_reply_extends_only_events_and_only_once() {
    use crate::{actions::tests::mount, data::Read, page::Message};
    use car_ui::access::Act;
    struct Detail(Cell<usize>);
    impl WindowPlug for Detail {
        fn timeline_line(&self, _: &PendingRow, text: &mut String) {
            self.0.set(self.0.get() + 1);
            text.push('!')
        }
    }
    matrix(false, |layout, setter, skin| {
        for (page, key) in [
            ("pending", "pending.timeline"),
            ("history", "history.timeline"),
        ] {
            let mut d = data(page);
            let mut b = Book::default();
            let mut s = mount(layout, &d, &mut b);
            let row = list(&s).rows()[0].key.clone();
            b.perform(
                Message::Virtual(
                    "records",
                    Act::Choose,
                    car_ui::list::providers::Part::Row(row),
                ),
                &mut view(&mut s, &d, layout),
            );
            b.send(Message::Press(key), &d);
            b.flush(&mut d, 0);
            let (Read::Page(id), call) = d.drain().pop().expect("request") else {
                panic!()
            };
            assert_eq!(call.command, "timeline");
            d.show("overview", 0);
            let mut s = mount(layout, &d, &mut b);
            let result = map(
                r#"{"ok":true,"result":{"events":[{"code":"detected"},{"code":"claim"}],"receipts":[{"kind":"seen"}]}}"#,
            );
            b.reply(id, Ok(Reply::read(Value::Object(result)).unwrap()), &mut d);
            b.flush(&mut d, 1);
            let detail = Detail(Cell::new(0));
            let mut v = view(&mut s, &d, layout);
            v.plug = &detail;
            b.update(&mut v);
            b.update(&mut v);
            let (_, _, Ask::Dialog(make)) = b.next_dialog(&detail).unwrap() else {
                panic!()
            };
            let _ = make(setter, layout.measure, layout.room, skin).unwrap();
            assert_eq!(detail.0.get(), 2, "{page}");
        }
    });
}

// tests/test_motion_window_scenes.py: RenderTests.
#[test]
fn a_dialog_changes_the_picture_by_its_veil_and_its_window_and_its_close_by_the_pointer() {
    use crate::drawn::Drawn;
    use car_platform::ui::frame::Bounds;
    matrix(false, |layout, setter, skin| {
        let d = data("pending");
        let mut book = Book::default();
        let mut s = crate::actions::tests::mount(layout, &d, &mut book);
        let misses = Misses::default();
        let answers = r#"[{"command":"timeline","reply":{"ok":true,"result":{"events":[{"code":"detected"}]}}}]"#;
        let answers = Answers::read(&answers.parse().unwrap(), &misses);
        let mut notes = vec![];
        let mut picture = |raw: &str| {
            let frame = raw.parse().unwrap();
            let mut v = view(&mut s, &d, layout);
            book.render(Frame(&frame), &mut v, &answers, &mut notes);
            s.tree.arrange_slots(s.room, layout.measure, &s.slots);
            let veil = veil(&s.tree, layout.theme);
            let place = |k| s.nodes.id(k).map(|id| s.tree.pixels(id));
            let at = [place("dialog.window"), place("dialog.close")];
            let picture = Drawn::of(&mut s.tree, skin, setter, layout.clock, s.room);
            (picture, veil, at)
        };
        let rest = r#"{"selected":{"pending":0}}"#;
        let open = r#"{"selected":{"pending":0},"dialog":{"kind":"timeline"}}"#;
        let over =
            r#"{"selected":{"pending":0},"dialog":{"kind":"timeline"},"hover":"dialog.close"}"#;
        let (plain, none, _) = picture(rest);
        let (dialog, veil, [Some(window), Some(close)]) = picture(open) else {
            panic!()
        };
        let (hovered, ..) = picture(over);
        assert_eq!(none, None);
        let [alpha, r, g, b] = veil.unwrap().map(i32::from);
        let inside = |at: Pixels, reach: i32, (x, y): (i32, i32)| {
            x >= at.x - reach
                && x < at.right() + reach
                && y >= at.y - reach
                && y < at.bottom() + reach
        };
        for y in 0..layout.room.height {
            for x in 0..layout.room.width {
                if inside(window, 40, (x, y)) {
                    continue;
                }
                let (was, now) = (plain.at(x, y), dialog.at(x, y));
                for (c, ink) in [b, g, r].into_iter().enumerate() {
                    let wanted = (ink * alpha + i32::from(was[c]) * (255 - alpha) + 127) / 255;
                    assert!((i32::from(now[c]) - wanted).abs() <= 1, "{x} {y}");
                }
            }
        }
        let changed = dialog.changed(&hovered);
        assert!(changed.len() > 100);
        assert!(changed.iter().all(|p| inside(close, 0, *p)));
        let (gone, ..) = picture(rest);
        assert!(gone.changed(&plain).is_empty());
        assert!(notes.is_empty() && misses.all().is_empty());
    })
}

/// test_gui_timeline_reason: why a continuation was taken back is the advanced edition's to say. The standard window leaves
/// the line's detail empty.
#[test]
fn the_standard_window_adds_no_reason_to_a_line() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let result = map(
        r#"{"events":[{"code":"withdraw","at":20,"reason":"channel_not_taken"},{"code":"withdraw","at":30,"reason":"other"}]}"#,
    );
    let mut j = Journal::read(&map(r#"{"interruption_id":"r"}"#), &result, &w);
    j.extend(&NoPlug);
    assert_eq!(j.lines.len(), 2);
    for line in &j.lines {
        assert_eq!(line.row.cells[1], w.s("event.withdraw"));
        assert_eq!(line.row.cells[2], "");
    }
}

#[test]
fn journal_keeps_the_event_and_state_in_every_language() {
    use car_words::l10n;
    let d = data("history");
    let result = map(r#"{"events":[
        {"at":1800000000.0,"code":"detected","reason":null,"to_code":"scheduled"},
        {"at":1800000060.0,"code":"claim","reason":null,"to_code":"submission_claimed"},
        {"at":1800000120.0,"code":"submitted","reason":null,"to_code":"submitted"},
        {"at":1800000270.0,"code":"withdraw","reason":"channel_not_taken","to_code":"withdrawing"},
        {"at":1800000330.0,"code":"withdraw","reason":"cancel","to_code":"withdrawing"},
        {"at":1800000390.0,"code":"withdraw","reason":null,"to_code":"withdrawing"},
        {"at":1800000450.0,"code":"release_claim","reason":"channel_not_taken","to_code":"waiting_reset"},
        {"at":1800000510.0,"code":"withdraw","reason":"channel_not_taken_","to_code":"withdrawing"},
        {"at":1800000570.0,"code":"withdraw","reason":"Channel_Not_Taken","to_code":null}
    ]}"#);
    let expected = [
        ("detected", "scheduled"),
        ("claim", "submission_claimed"),
        ("submitted", "submitted"),
        ("withdraw", "withdrawing"),
        ("withdraw", "withdrawing"),
        ("withdraw", "withdrawing"),
        ("release_claim", "waiting_reset"),
        ("withdraw", "withdrawing"),
        ("withdraw", ""),
    ];
    assert_eq!(l10n::LOCALES.len(), 22);
    for &locale in l10n::LOCALES {
        let w = Words { locale, data: &d };
        let mut journal = Journal::read(&map("{}"), &result, &w);
        journal.extend(&NoPlug);
        assert_eq!(journal.lines.len(), expected.len());
        for (line, (code, state)) in journal.lines.iter().zip(expected) {
            let event = l10n::text(&format!("event.{code}"), locale, &[])
                .unwrap_or_else(|| code.to_owned());
            let detail = l10n::text(&format!("code.{state}"), locale, &[])
                .unwrap_or_else(|| state.replace('_', " "));
            assert_eq!(line.row.cells[1..], [event, detail], "{locale} {code}");
        }
    }
}

#[test]
fn the_delivery_stands_between_events_even_when_a_line_has_no_time() {
    let d = data("history");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = map(r#"{"thread_id":"t","interruption_id":"r"}"#);
    for [a, b, c, receipt] in [
        [36000, 36840, 36900, 36420],
        [100, 200, 200, 150],
        [100, 300, 0, 200],
    ] {
        let result = map(&format!(
            r#"{{"events":[{{"at":{a}}},{{"at":{b}}},{{"at":{c}}}],"receipts":[{{"kind":"seen","at":{receipt}}}]}}"#
        ));
        let journal = Journal::read(&row, &result, &w);
        assert_eq!(
            journal
                .lines
                .iter()
                .map(|l| l.row.key.as_str())
                .collect::<Vec<_>>(),
            ["0", "3", "1", "2"]
        );
    }
    assert!(Journal::read(&row, &Map::new(), &w).lines.is_empty());
}
