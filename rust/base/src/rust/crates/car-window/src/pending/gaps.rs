//! What tests/test_usage_clicks_window.py held of the C# window's "Why it is waiting" (ledger LED4).
use super::*;
use crate::{
    actions::tests::*,
    page::{Book, Label},
};
use car_surface::wire::{Part, PendingRow};

#[test]
fn why_it_is_waiting_says_each_reading_and_who_asked_it() {
    for (source, by) in [
        ("rescan", "action.rescan"),
        ("retry_now", "action.retry_now"),
    ] {
        matrix(false, |layout, _, _| {
            let mut d = data("pending");
            let row = format!(
                r#"{{"interruption_id":"a","thread_id":"b","code":"waiting_reset","category":"usage_limit","reset_at":{0},"gates":{{}},"usage_check":{{"source":"{source}","read":"still_limited","at":{0}}}}}"#,
                d.now as i64
            );
            d.snapshot.as_mut().unwrap().pending = Part::Got(vec![
                PendingRow::read(car_machine::json::Value::Object(map(&row))).unwrap(),
            ]);
            let mut book = Book::default();
            let mut s = mount(layout, &d, &mut book);
            book.update(&mut view(&mut s, &d, layout));
            let w = Words {
                locale: "en",
                data: &d,
            };
            let said = w.field("retry.checked_limited", "time", w.clock_time(d.now));
            let gates = s
                .tree
                .get::<Gates>(s.nodes.id("pending.gates").unwrap())
                .unwrap();
            let lines: Vec<_> = gates
                .checks
                .body
                .lines()
                .filter(|l| l.contains(&said))
                .collect();
            assert_eq!(
                lines,
                [format!("{} · {said}", w.s(by))],
                "{}",
                gates.checks.body
            );
            let note = s.nodes.id("pending.note").unwrap();
            let note = s.tree.get::<Label>(note).unwrap().name();
            assert!(
                !note.contains(&said),
                "the note says only what a click did: {note}"
            );
        });
    }
}
