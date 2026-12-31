//! The pending page's usage clicks, paired with tests/test_usage_clicks_window.py.
use super::tests::{data, map};
use super::*;
use crate::page::Message;

#[test]
fn usage_clicks_submit_once_and_explain_the_read() {
    let d = data("pending");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = map(
        r#"{"interruption_id":"one","thread_id":"thread","code":"waiting_reset","category":"usage_limit","reset_at":1800003600,"overlays":["observe_only"]}"#,
    );
    let rows = [car_ui::list::Row::new("one", vec![])];
    for action in [Retry, Rescan] {
        let mut a = Actions::default();
        let mut out = vec![];
        a.start(action, Some(&row), true, &w, &mut out);
        if action == Rescan {
            assert_eq!(w.s("action.rescan"), "Rescan");
            assert!(w.s("confirm.rescan").contains("read Codex's usage once"));
            assert!(matches!(
                &out[..],
                [Effect::Ask("question", Ask::Dialog(_))]
            ));
            out.clear();
            for _ in 0..2 {
                a.receive(
                    Message::Answered("question", ResultOf::Dialog(Outcome::Accept, None)),
                    &w,
                    &mut out,
                );
            }
        }
        let [Effect::Call("record", call, Work::Action)] = &out[..] else {
            panic!("expected a single call for {action:?}")
        };
        if action == Retry {
            assert_eq!(call.command, "retry-now");
            assert_eq!(map(&call.argument), map(r#"{"interruption_id":"one"}"#));
            a.note_reply(Retry, &row, &map(r#"{"usage_check":"asked"}"#), &w);
            assert!(
                a.note(&w, Some("one"), &rows)
                    .contains("Checking usage now")
            );
        } else {
            assert_eq!(call.command, "rescan");
            assert!(call.argument.is_empty());
            let reply = map(r#"{"usage_check":"asked","rechecked":2,"usage_asked":2}"#);
            a.note_reply(Rescan, &row, &reply, &w);
            let note = a.note(&w, None, &rows);
            assert!(note.contains("Rechecked: 2"), "{note}");
            assert!(note.contains(&w.field("rescan.usage_asked", "n", 2)));
            a.note_reply(Rescan, &row, &map(r#"{"usage_check":"paused"}"#), &w);
            assert!(
                a.note(&w, None, &rows)
                    .contains(&w.s("retry.not_checked.paused"))
            );
        }
    }
}
