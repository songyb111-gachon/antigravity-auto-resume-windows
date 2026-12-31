//! Where the caret goes, and what of a field shows: hunt h4, 13 to 16.
use super::*;

fn arranged(e: &Editor, room: Rect) {
    let t = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
    e.arrange(&t, Role::Body.style(TextSize::default()), room)
        .unwrap();
}
fn step(e: &mut Editor, code: u16, shift: bool) -> usize {
    e.key(key(code, false, shift), &mut Clip::default())
        .unwrap();
    e.selection().caret
}
const LEFT: u16 = 0x25;
const RIGHT: u16 = 0x27;

#[test]
fn a_secrets_caret_passes_a_letter_of_two_units_at_once() {
    for (words, places) in [("a😀b", [4, 3, 1, 0]), ("ae\u{301}b", [4, 3, 1, 0])] {
        let mut e = Editor::new(Field::new(Kind::Password, "Secret"));
        e.load(words);
        arranged(&e, Rect::new(0., 0., 200., 42.));
        e.select(4, 4);
        for shift in [false, true] {
            e.select(4, 4);
            let back: Vec<_> = (0..3).map(|_| step(&mut e, LEFT, shift)).collect();
            assert_eq!(back, places[1..], "{words} {shift}");
            assert_eq!(e.selection().anchor, if shift { 4 } else { 0 });
        }
        e.select(0, 0);
        let on: Vec<_> = (0..3).map(|_| step(&mut e, RIGHT, false)).collect();
        assert_eq!(on, [1, 3, 4], "{words}");
    }
}

#[test]
fn a_caret_passes_the_place_where_a_long_line_was_cut() {
    let mut field = Field::new(Kind::Multi, "Draft");
    field.limit = 100_000;
    let mut e = Editor::new(field);
    e.load(&"word ".repeat(4000));
    arranged(&e, Rect::new(0., 0., 240., 80.));
    let cut = {
        let l = e.layout.borrow();
        assert!(l.blocks[1].continued);
        l.blocks[1].start
    };
    let at = |e: &Editor| e.caret().unwrap().unwrap();
    e.select(cut, cut);
    let below = at(&e);
    // The end of the row above, then what is before it.
    step(&mut e, LEFT, false);
    assert!(at(&e).y < below.y);
    assert!(step(&mut e, LEFT, false) < cut);
    let passed = (0..4).any(|_| step(&mut e, RIGHT, false) > cut);
    assert!(passed, "{}", e.selection().caret);
    // End stays on the row it is pressed on.
    e.select(cut - 3, cut - 3);
    let row = at(&e).y;
    step(&mut e, 0x23, false);
    assert!((at(&e).y - row).abs() < 0.1);
    step(&mut e, 0x24, false);
    assert!((at(&e).y - row).abs() < 0.1);
}

#[test]
fn a_selection_is_pulled_only_while_the_pointer_is_held_past_the_edge() {
    let mut e = setup(&"line\n".repeat(100));
    assert!(!e.pulls());
    e.press(Point::new(2., 2.), 1, false).unwrap();
    e.drag(Point::new(2., 20.)).unwrap();
    assert!(!e.pulls());
    e.drag(Point::new(2., 60.)).unwrap();
    assert!(e.pulls());
    let first = e.selection().caret;
    for _ in 0..3 {
        assert!(e.tick_drag().unwrap());
    }
    assert!(e.selection().caret > first);
    e.release();
    assert!(!e.pulls());
}
