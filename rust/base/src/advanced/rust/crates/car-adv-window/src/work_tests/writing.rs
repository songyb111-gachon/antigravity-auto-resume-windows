//! What is written on the edition's pages: with an input method, stood in for by what its messages leave in the field's
//! mailbox, and what a question says of it.
use super::{behavior::view, *};
use car_platform::ui::{
    ime::{Message as Composed, Target, Update},
    window::Event,
};
use car_ui::edit::Editor;
use car_window::page::{Places, View};

fn compose(v: &View<'_>, k: &str, change: Update) {
    let Target::Field(inbox) = written(v, k).ime_target() else {
        panic!("{k} is written in")
    };
    inbox.post(Composed::Change(change))
}
fn written<'a>(v: &'a View<'_>, k: &str) -> &'a Editor {
    v.tree.get::<Editor>(v.nodes.id(k).unwrap()).unwrap()
}
fn preedit(s: &str) -> Update {
    Update {
        preedit: Some(s.into()),
        ..Default::default()
    }
}
fn result(s: &str) -> Update {
    Update {
        result: Some(s.into()),
        ..Default::default()
    }
}
fn chatting() -> (crate::chat::Chat, Advanced, Data) {
    let mut p = chat();
    p.warm.fields.edits.clear();
    let plug = Advanced::default();
    plug.lists.shared.borrow_mut().c.list = p.warm.c.list.clone();
    let mut d = Data::default();
    d.page = "chat".into();
    (p, plug, d)
}

#[test]
fn a_syllable_that_was_being_composed_is_sent_with_the_others_and_asked_with_them() {
    let (mut p, plug, d) = chatting();
    let k = "chat.words";
    view(&d, &plug, |v| {
        p.build(v);
        compose(v, k, result("안녕하"));
        assert!(p.input(&Event::Woken, Some(k), v, &mut vec![]));
        compose(v, k, preedit("세"));
        p.input(&Event::Woken, Some(k), v, &mut vec![]);
        assert_eq!(p.warm.fields.value(k), "안녕하");
        assert_eq!(written(v, k).display(), "안녕하세");
        // Codex's next line comes: the page is made anew, and the syllable goes on.
        view(&d, &plug, |next| {
            let places = Places::read(v.tree, v.nodes);
            p.build(next);
            places.give(next.tree, next.nodes);
            assert_eq!(written(next, k).display(), "안녕하세");
            compose(next, k, result("세"));
            // While a list is open, or a press is held elsewhere, it is still this field's.
            p.input(&Event::Woken, Some(k), next, &mut vec![]);
        });
    });
    let mut out = send(&mut p, &d, Message::Press("chat.send"));
    let asked = build_dialog(out.pop().unwrap());
    let body = asked.tree.get::<car_ui::tree::Label>(asked.body).unwrap();
    // The question is C#'s, word for word: what goes stands in the field behind it.
    assert!(!car_ui::tree::Widget::name(body).contains("안녕"));
    let yes = Message::Answered("chat.confirm", ResultOf::Dialog(Outcome::Accept, None));
    let sent = calls(send(&mut p, &d, yes));
    assert_eq!(get(&map(&sent[0].1), "words"), "안녕하세");
}

/// tests/test_advanced_chat_reads.py: the caret and what is selected in the words stay over a read that makes the page anew,
/// though nothing was typed since (AdvancedChat.cs 274-284, SelectionStart and SelectionLength).
#[test]
fn the_caret_and_the_selection_stay_over_a_read() {
    let (mut p, plug, d) = chatting();
    let k = "chat.words";
    view(&d, &plug, |v| {
        p.build(v);
        compose(v, k, result("one two three"));
        p.input(&Event::Woken, Some(k), v, &mut vec![]);
        let id = v.nodes.id(k).unwrap();
        for (anchor, caret) in [(4, 4), (4, 7), (9, 2)] {
            v.tree.change::<Editor>(id, |e| {
                e.select(anchor, caret);
                None
            });
            view(&d, &plug, |next| {
                let places = Places::read(v.tree, v.nodes);
                p.build(next);
                places.give(next.tree, next.nodes);
                let (was, is) = (written(v, k), written(next, k));
                assert_eq!(is.selection(), was.selection());
                assert_eq!(is.selection().caret, caret);
                assert_eq!(is.value(), "one two three");
            });
        }
    });
}

#[test]
fn what_is_composed_in_one_field_never_reaches_the_one_that_is_pressed() {
    let mut f = feature(
        "push_notices",
        "advanced-courier",
        r#"{"channels":[{"channel":"email"}],"event_order":[]}"#,
    );
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        v.tree.arrange(v.room, v.measure);
        use car_platform::ui::window::{Pointer, Press};
        let at = v.tree.rect(v.nodes.id("email.user").unwrap()).centre();
        let press = Event::Pointer(Pointer::Down {
            at,
            press: Press::Left,
            twice: false,
            held: Default::default(),
        });
        let mut out = vec![];
        compose(v, "email.host", result("가"));
        f.input(&press, Some("email.user"), v, &mut out);
        f.input(&Event::Woken, Some("email.host"), v, &mut out);
        assert_eq!(f.fields.value("email.host"), "가");
        assert_eq!(f.fields.value("email.user"), "");
        // A password has the input method off, and what it holds is no composition's to read.
        let password = written(v, "email.password").ime_target();
        assert!(matches!(password, Target::Password));
    });
}
#[test]
fn a_message_at_a_reset_takes_the_words_as_they_stand_in_its_field() {
    let mut f = feature(
        "reset_message",
        "advanced-resets",
        r#"{"families":[{"bucket":"codex","minutes":300}],"limits":{"words":2000}}"#,
    );
    let shared = crate::lists::Shared::default();
    shared.borrow_mut().names = vec![("a".into(), "A".into())];
    f.shared = Some(shared.clone());
    let plug = Advanced::default();
    plug.lists.shared.borrow_mut().names = vec![("a".into(), "A".into())];
    let k = "message.words";
    view(&Data::default(), &plug, |v| {
        f.build(v);
        compose(v, k, result("일본어 日本語"));
        f.input(&Event::Woken, Some(k), v, &mut vec![]);
    });
    let mut out = send(&mut f, &Data::default(), Message::Press("reset.add"));
    let asked = build_dialog(out.pop().unwrap());
    let body = asked.tree.get::<car_ui::tree::Label>(asked.body).unwrap();
    let body = car_ui::tree::Widget::name(body);
    // The question is C#'s, word for word.
    assert!(!body.contains("日本語"), "{body}");
    let yes = Message::Answered("advanced.confirm", ResultOf::Dialog(Outcome::Accept, None));
    let sent = calls(send(&mut f, &Data::default(), yes));
    assert_eq!(get(&map(&sent[0].1), "words"), "일본어 日本語");
}

/// AdvancedPage.cs UpdateAdvancedButtons names what waits for an action in flight. Nothing a person writes is among it, nor
/// what only shows something.
#[test]
fn an_action_in_flight_takes_no_letter_and_only_the_buttons_csharp_names() {
    let (mut p, plug, mut d) = chatting();
    d.busy.change(false, true);
    let k = "chat.words";
    view(&d, &plug, |v| {
        p.build(v);
        v.tree.arrange(v.room, v.measure);
        v.nodes.focused = v.nodes.id(k);
        for c in "hello".chars() {
            assert!(p.input(&Event::Text(c), Some(k), v, &mut vec![]));
        }
        assert_eq!(p.warm.fields.value(k), "hello");
        let say = car_ui::access::Act::Write("said".into());
        p.perform(Message::Access(k, say), v, &mut vec![]);
        assert_eq!(p.warm.fields.value(k), "said");
        // The list above it does wait.
        let open = Event::Key(key(115));
        assert!(!p.input(&open, Some("chat.click"), v, &mut vec![]));
    });
    let mut f = feature(
        "reset_message",
        "advanced-resets",
        r#"{"families":[{"bucket":"codex","minutes":300}],"rules":[{"rule_id":1,"capability":"reset_message","state":"held"}]}"#,
    );
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        f.update(v);
        use car_ui::controls::{Ability, Control, button::Button};
        let able = |k: &str| {
            let id = v.nodes.id(k).unwrap();
            let b = v.tree.get::<car_ui::chrome::Spoken<Button>>(id).unwrap();
            b.0.touch().ability()
        };
        assert_eq!(able("reset.find"), Ability::Ready);
        assert_eq!(able("rule.cancel.0"), Ability::Busy);
        assert_eq!(able("all_off"), Ability::Busy);
    });
    let find = calls(send(&mut f, &d, Message::Press("reset.find")));
    assert_eq!(find[0].0, "advanced-conversations");
    assert!(send(&mut f, &d, Message::Press("rule.cancel.0")).is_empty());
}
