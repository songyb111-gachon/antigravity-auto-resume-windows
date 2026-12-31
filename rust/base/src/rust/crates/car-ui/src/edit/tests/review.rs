//! Input sequences from the W1a review. No window or system clipboard.
use super::*;
use crate::access::Act;
use crate::tree::Widget;
use car_platform::ui::ime::{Message, Update};

fn preedit(s: &str) -> Message {
    Message::Change(Update {
        preedit: Some(s.into()),
        ..Default::default()
    })
}
fn commit(s: &str) -> Message {
    Message::Change(Update {
        result: Some(s.into()),
        ..Default::default()
    })
}
fn paint(e: &Editor, rtl: bool, width: f32) {
    let t = Typesetter::new(
        &Drawing::new().unwrap(),
        if rtl { "he" } else { "en" },
        if rtl {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        },
    );
    e.arrange(
        &t,
        Role::Body.style(TextSize::default()),
        Rect::new(0., 0., width, 42.),
    )
    .unwrap();
}
#[test]
fn a_cancel_cannot_turn_into_text_on_blur() {
    let mut e = setup("ab");
    e.ime(Message::Start);
    e.ime(preedit("한"));
    e.ime(Message::Change(Update::default()));
    e.finish();
    assert_eq!(e.value(), "ab");
}
#[test]
fn completion_cannot_write_into_a_reloaded_draft() {
    let mut e = setup("ab");
    e.ime(Message::Start);
    e.ime(preedit("한"));
    e.finish();
    e.load("new");
    e.ime(commit("韓"));
    assert_eq!(e.value(), "new");
}
#[test]
fn confirm_requires_the_original_feed() {
    let mut e = setup("😀 한국");
    e.select(5, 5);
    e.ime(Message::Feed(true));
    e.load("😀 서울");
    e.select(5, 5);
    assert!(e.ime(Message::Confirm(3..5)).is_none());
    assert_eq!(e.selection().range(), 5..5);
}
#[test]
fn end_sees_the_character_just_typed() {
    let mut e = setup("abc");
    e.select(3, 3);
    e.type_char('d');
    e.key(key(0x23, false, false), &mut Clip::default())
        .unwrap();
    e.type_char('X');
    assert_eq!(e.value(), "abcdX");
}
#[test]
fn accessible_offsets_describe_the_readable_text() {
    let mut e = setup("ab");
    e.select(1, 1);
    e.ime(Message::Start);
    e.ime(preedit("한글"));
    paint(&e, false, 140.);
    let s = e.said();
    let crate::access::Value::Text(value, _) = s.value else {
        panic!()
    };
    let doc = s.text.unwrap();
    assert_eq!(doc.parts[0].len, value.encode_utf16().count());
    assert!(!e.perform(Act::SelectText(0..2)).unwrap());
    assert!(!e.perform(Act::Write("oops".into())).unwrap());
    e.ime(commit("한글"));
    assert_eq!(e.value(), "a한글b");
}
#[test]
fn stepping_back_to_the_committed_value_updates_the_draft() {
    use crate::{
        clock::{Clock, Motion},
        controls::{
            Control, Input, Key as Button, Where,
            number::{Bounds, Number},
        },
        layout::Flow,
    };
    let mut n = Number::new(
        "Minutes",
        5,
        Bounds {
            least: 0,
            most: 60,
            step: 1,
        },
    );
    let clock = Clock::new(Motion::Nothing);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 88., 36.),
        flow: Flow::LeftToRight,
        scale: 1.,
    };
    n.editor().select(0, 1);
    n.editor().insert("4");
    if let Some(set) = n.handle(at, Input::KeyDown(Button::Up)).event {
        n.set(set.0);
    }
    assert_eq!(n.editor().value(), "5");
}
#[test]
fn a_number_is_asked_for_as_a_value_or_as_its_words() {
    use crate::{access::Act, controls::number::Number};
    let asked = |words: &str| Number::asked(&Act::Write(words.into()));
    assert_eq!((asked("7"), asked(" -3 ")), (Some(7), Some(-3)));
    assert_eq!(
        (asked(""), asked("seven"), asked("7.5")),
        (None, None, None)
    );
    assert_eq!(Number::asked(&Act::Set(6.6)), Some(7));
    assert_eq!(Number::asked(&Act::Set(f64::NAN)), None);
    assert_eq!(Number::asked(&Act::Press), None);
}
#[test]
fn huge_signed_numbers_clamp() {
    let mut e = Editor::new(Field::new(Kind::Number, ""));
    for (value, want) in [
        ("9223372036854775808", 60),
        (&"9".repeat(300), 60),
        (&format!("-{}", "9".repeat(300)), 0),
    ] {
        e.load(value);
        assert_eq!(e.number(5, 0, 60), want);
    }
}
#[test]
fn the_trailing_half_still_belongs_to_the_word() {
    let mut e = setup("one two");
    let r = e.rectangles(2..3).unwrap()[0];
    e.press(Point::new(r.x + r.w * 0.8, r.centre().y), 2, false)
        .unwrap();
    assert_eq!(e.selected(), Some("one"));
}
#[test]
fn arrows_in_latin_and_number_runs_follow_the_screen() {
    let mut e = setup("שלום ABC 123 אב");
    paint(&e, true, 220.);
    for pos in [6, 10] {
        e.select(pos, pos);
        let x = e.caret().unwrap().unwrap().x;
        e.key(key(0x27, false, false), &mut Clip::default())
            .unwrap();
        assert!(e.caret().unwrap().unwrap().x > x);
        e.key(key(0x25, false, false), &mut Clip::default())
            .unwrap();
        assert_eq!(e.sel.caret, pos);
    }
}
#[test]
fn show_text_scrolls_a_line_sideways() {
    let mut e = Editor::new(Field::new(Kind::Line, ""));
    e.load(&"W".repeat(50));
    paint(&e, false, 50.);
    e.perform(Act::ShowText(49..50, false)).unwrap();
    assert!(e.rectangles(49..50).unwrap()[0].end_x() <= 50.1);
}
#[test]
fn split_crlf_and_joined_endpoints() {
    let mut e = Editor::new(Field::new(Kind::Log, ""));
    e.append("one\r");
    e.append("\ne");
    assert_eq!(e.value(), "one\ne");
    e.select(4, 5);
    e.append("\u{301}");
    assert_eq!(e.selection().caret, 6);
}
#[test]
fn the_tail_follows_only_while_not_scrolled_away() {
    let mut e = Editor::new(Field::new(Kind::Log, ""));
    paint(&e, false, 120.);
    e.append(&"line\n".repeat(20));
    paint(&e, false, 120.);
    assert_eq!(e.sel.caret, 100);
    assert!(e.layout.borrow().dy > 0.);
    e.wheel(1., crate::scroll::Wheel::Lines(3));
    let y = e.layout.borrow().dy;
    e.append("more\n");
    paint(&e, false, 120.);
    assert_eq!(e.layout.borrow().dy, y);
}
#[test]
fn outside_drag_waits_for_the_scroll_tick() {
    let mut e = setup(&"line\n".repeat(100));
    e.press(Point::new(2., 2.), 1, false).unwrap();
    e.drag(Point::new(2., 5000.)).unwrap();
    assert!(e.sel.caret < 20);
    assert!(e.tick_drag().unwrap());
    assert!(e.sel.caret < 40);
}
#[test]
fn field_mailboxes_outlive_a_page_borrow_and_keep_their_order() {
    use car_platform::ui::ime::Target;
    let password = Editor::new(Field::new(Kind::Password, ""));
    assert!(matches!(password.ime_target(), Target::Password));
    let page = std::cell::RefCell::new(setup(""));
    let Target::Field(q) = page.borrow().ime_target() else {
        panic!()
    };
    let mut other = setup("");
    let Target::Field(next) = other.ime_target() else {
        panic!()
    };
    assert!(!q.same(&next));
    let borrowed = page.borrow_mut();
    q.post(Message::Start);
    q.post(preedit("ㅎ"));
    q.post(commit("한"));
    q.post(Message::End);
    q.post(Message::Start);
    q.post(preedit("글"));
    q.post(Message::Complete);
    q.post(Message::End);
    q.post(commit("late"));
    assert_eq!(borrowed.value(), "");
    drop(borrowed);
    page.borrow_mut().receive();
    assert_eq!(page.borrow().value(), "한글");
    next.post(commit("글"));
    other.receive();
    assert_eq!(other.value(), "글");
    q.input();
    q.post(commit("글"));
    page.borrow_mut().receive();
    assert_eq!(page.borrow().value(), "한글글");
}

#[test]
fn wheel_policy_is_supplied_by_the_window() {
    use crate::scroll::Wheel;
    let mut e = setup(&"x\n".repeat(50));
    assert!(!e.wheel(-1., Wheel::Lines(0)));
    assert!(e.wheel(-1., Wheel::Lines(1)));
    let line = e.layout.borrow().dy;
    assert!(e.wheel(-1., Wheel::Page));
    assert_eq!(e.layout.borrow().dy, 42.);
    assert!(line > 0.);
}
