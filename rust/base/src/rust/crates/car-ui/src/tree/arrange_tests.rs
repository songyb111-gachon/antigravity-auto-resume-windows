//! New words that take the room of the old ones move nothing, and nothing is laid out for them.
use super::*;
use crate::{
    layout::Place,
    theme::{Role, TextSize, Token},
};
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};

#[test]
fn only_words_that_need_other_room_lay_the_tree_out() {
    let setter = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.5,
    };
    let room = Room {
        width: 600,
        height: 300,
        scale: 1.5,
        flow: Flow::LeftToRight,
    };
    let label =
        |text: &str| Some(Box::new(Label::new(text, Role::Body, Token::Ink)) as Box<dyn Widget>);
    let row = Style::of(Kind::Row {
        gap: 0.,
        place: Place::Start,
    });
    let mut t = Tree::new(row, None);
    let root = t.root();
    let count = t.add(root, Style::default(), label("in 10:11")).unwrap();
    let beside = t.add(root, Style::default(), label("beside")).unwrap();
    let hidden = t.add(root, Style::default(), label("unseen")).unwrap();
    t.show(hidden, false);
    t.arrange(room, m);
    assert_eq!(t.laid(), 1);
    let stood = t.pixels(beside);
    let say = |t: &mut Tree, id, text: &str| {
        t.take_dirty();
        t.change::<Label>(id, |l| l.set_text(text));
        let laid = t.laid();
        if t.is_stale(room) {
            t.arrange(room, m);
        }
        assert!(!t.is_stale(room));
        t.laid() - laid
    };
    assert_eq!(say(&mut t, count, "in 10:12"), 0);
    assert!(t.dirty(), "it is drawn, where it stands");
    assert_eq!(t.pixels(beside), stood);
    // What nobody sees took no room and takes none.
    assert_eq!(say(&mut t, hidden, "unseen, and much longer"), 0);
    assert_eq!(say(&mut t, count, "in 1:10:12"), 1);
    assert!(t.pixels(beside).x > stood.x);
    assert_eq!(say(&mut t, count, "in 10:12"), 1);
    assert_eq!(t.pixels(beside), stood);
    // Another line of the same width is another height.
    assert_eq!(say(&mut t, count, "in 10:12\nin 10:12"), 1);
    // Another reason to lay out is not lost with words that ask for none.
    t.show(hidden, true);
    assert_eq!(say(&mut t, count, "in 10:13\nin 10:12"), 1);
    assert!(t.pixels(hidden).w > 0);
}
