//! Pending as a person meets it: ledger LED6.
use super::*;
use crate::{
    actions::tests::{data, map, matrix, mount, view},
    data::Read,
    page::Book,
};
use car_machine::json;
use car_surface::wire::Reply;
use car_ui::render_job::Misses;

// tests/test_gui_row_dialog.py: a popup's row is asked for while another page is on the screen.
#[test]
fn a_rows_dialog_waits_until_pending_is_on_the_screen() {
    let mut d = data("history");
    let car_surface::wire::Part::Got(rows) = &d.snapshot.as_ref().unwrap().pending else {
        panic!()
    };
    let row = rows[0].record().to_row();
    let part = |k| text(row, k).unwrap().to_owned();
    let request = format!("message:{}:{}", part("interruption_id"), part("thread_id"));
    d.row_request = Some(request);
    let mut p = Pending::default();
    let mut out = vec![];
    for _ in 0..3 {
        p.receive(Message::Tick, &d, &mut out);
    }
    assert!(out.is_empty());
    d.page = "pending".into();
    p.receive(Message::Tick, &d, &mut out);
    assert!(matches!(out.as_slice(), [Effect::Tool("message", _)]));
    p.receive(Message::Tick, &d, &mut out);
    assert_eq!(out.len(), 1, "once");
}

// tests/test_gui_v0611_tools.py: WindowTests.
#[test]
fn a_weekly_limit_is_said_only_while_its_reset_is_ahead_with_the_credit_sentence() {
    matrix(false, |layout, _, _| {
        let now = 1800000000.;
        for (minutes, used, ahead, said) in [
            (10080, 100, 3600., true),
            (10080, 100, 0., false),
            (10080, 100, -60., false),
            (10080, 99, 3600., false),
            (300, 100, 3600., false),
        ] {
            let mut d = data("pending");
            let raw = format!(
                r#"{{"ok":true,"status":{{"enabled":true,"watcher_running":true,"watcher":{{"usage":{{"read_at":1799136000,"windows":[{{"window_minutes":{minutes},"used_percent":{used},"reset_at":{}}}]}}}}}},"pending":[],"week":{{}},"history":[]}}"#,
                now + ahead
            );
            let reply = Reply::read(json::from_str(&raw).unwrap()).unwrap();
            d.complete(Read::Dashboard, Ok(reply), 1);
            d.now = now;
            let mut shell = mount(layout, &d, &mut Book::default());
            let v = view(&mut shell, &d, layout);
            let w = Words {
                locale: "en",
                data: &d,
            };
            let row = map(
                r#"{"interruption_id":"a","thread_id":"t","code":"waiting_reset","category":"usage_limit","gates":{}}"#,
            );
            let body = Checks::read(&v, Some(&row)).body;
            let block = w.field("usage.weekly_block", "time", w.when(now + ahead));
            let credit = w.s("usage.weekly_credit");
            let both = format!("{block}\n{credit}");
            assert_eq!(
                body.contains(&both),
                said,
                "{minutes} {used} {ahead}: {body}"
            );
            assert_eq!(body.contains(&credit), said);
            assert_eq!(body.contains(&block), said);
            assert!(body.contains("Codex usage, read 10d ago"), "{body}");
            // Another reason to wait says nothing of it.
            let row = map(
                r#"{"interruption_id":"a","thread_id":"t","code":"scheduled","category":"network","gates":{}}"#,
            );
            assert!(!Checks::read(&v, Some(&row)).body.contains(&credit));
        }
    })
}

// tests/test_motion_window_scenes.py: a job's turns of the wheel over the checks.
#[test]
fn the_checks_are_turned_down_inside_their_card_to_the_last_and_no_further() {
    matrix(false, |layout, _, _| {
        let d = data("pending");
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        let misses = Misses::default();
        let answers = Answers::read(&car_ui::render_job::Json::Null, &misses);
        let card = s.tree.pixels(s.nodes.id("pending.explain").unwrap());
        let mut turned = |notches: u32| {
            let raw =
                format!(r#"{{"selected":{{"pending":0}},"explain":{{"notches":{notches}}}}}"#);
            let frame = raw.parse().unwrap();
            let mut v = view(&mut s, &d, layout);
            book.render(Frame(&frame), &mut v, &answers, &mut vec![]);
            let id = v.nodes.id("pending.gates").unwrap();
            let gates = v.tree.get::<Gates>(id).unwrap();
            let bar = gates.scroll.borrow();
            assert_eq!(v.tree.pixels(v.nodes.id("pending.explain").unwrap()), card);
            (bar.offset(layout.clock), bar.extents().range())
        };
        let (rest, range) = turned(0);
        let (one, _) = turned(1);
        assert!(rest == 0 && one > 0 && one <= range, "{one} of {range}");
        assert_eq!((turned(4).0, turned(9).0), (range, range));
        assert_eq!(turned(0).0, 0);
    })
}
