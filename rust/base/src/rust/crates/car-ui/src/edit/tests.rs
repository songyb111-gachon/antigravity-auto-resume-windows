use super::*;
mod carets;
mod review;
use crate::theme::{Role, TextSize};
use car_platform::ui::{
    Drawing, Point, Rect,
    clipboard::Clipboard,
    text::{Reading, Setting, Typesetter},
    window::{Held, Key},
};

#[test]
fn rows_pages_and_hard_breaks_preserve_horizontal_intent() {
    let mut e = setup("first row\ni\nthird row\nfourth row\nfifth row");
    let press = |e: &mut Editor, k, ctrl, extend| {
        e.key(key(k, ctrl, extend), &mut Clip::default()).unwrap()
    };
    e.select(4, 4);
    press(&mut e, 0x28, false, false);
    assert_eq!(e.selection().caret, 11);
    press(&mut e, 0x28, false, false);
    assert!(e.selection().caret > 13);
    press(&mut e, 0x24, false, false);
    assert_eq!(e.selection().caret, 12);
    press(&mut e, 0x23, false, true);
    assert_eq!(e.selected(), Some("third row"));
    press(&mut e, 0x26, true, false);
    assert_eq!(e.selection().caret, 12);
    press(&mut e, 0x28, true, false);
    assert_eq!(e.selection().caret, 22);
    press(&mut e, 0x21, false, false);
    assert!(e.selection().caret < 22);
    press(&mut e, 0x22, false, false);
    assert_eq!(e.selection().caret, 22);
    press(&mut e, 0x24, true, false);
    press(&mut e, 13, false, false);
    assert!(e.value().starts_with('\n'));
    let mut line = Editor::new(Field::new(Kind::Line, ""));
    assert_eq!(press(&mut line, 13, false, false), Reply::Pass);
    line.insert("x\r\ny");
    assert_eq!(line.value(), "x");
}

#[test]
fn numbers_commit_a_bounded_draft_through_the_existing_control() {
    use crate::{
        clock::{Clock, Motion},
        controls::{
            Control, Input, Key as Button, Where,
            number::{Bounds, Number, Set},
        },
        layout::Flow,
    };
    let clock = Clock::new(Motion::Nothing);
    let mut n = Number::new(
        "Minutes",
        1,
        Bounds {
            least: 0,
            most: 60,
            step: 1,
        },
    );
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 88., 36.),
        flow: Flow::LeftToRight,
        scale: 1.,
    };
    n.editor().select(0, 1);
    assert!(n.editor().insert("700"));
    assert!(!n.editor().insert("invalid"));
    assert_eq!(
        n.handle(at, Input::KeyDown(Button::Enter)).event,
        Some(Set(60))
    );
    n.set(60);
    assert_eq!(n.editor().value(), "60");
    n.editor().select(0, 2);
    n.editor().insert("23");
    assert_eq!(n.handle(at, Input::Blur).event, Some(Set(23)));
}

#[derive(Default)]
struct Clip(Option<String>);
impl Clipboard for Clip {
    fn available(&self) -> bool {
        self.0.is_some()
    }
    fn get(&mut self) -> Option<String> {
        self.0.clone()
    }
    fn put(&mut self, s: &str) -> bool {
        if self.available() {
            self.0 = Some(s.into());
            true
        } else {
            false
        }
    }
}
fn key(code: u16, control: bool, shift: bool) -> Key {
    Key {
        code,
        down: true,
        again: false,
        held: Held {
            control,
            shift,
            alt: false,
        },
    }
}
#[test]
fn contrast_mirrors_the_track_and_reads_mixed_text() {
    use crate::{
        clock::{Clock, Motion},
        layout::Flow,
        paint::Skin,
        theme::{Appearance, Design, Theme, tests::SYSTEM},
        tree::{Paint, Widget},
    };
    use car_platform::ui::painter::{Bitmap, Ground};
    let d = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(
        &d,
        Theme::new(Appearance::Contrast(SYSTEM), Design::Plain, None),
    );
    for lang in ["ar", "he", "fa"] {
        let mut e = Editor::new(Field::new(Kind::Multi, "Name"));
        let t = Typesetter::new(&d, lang, Reading::RightToLeft);
        e.load("سلام ABC שלום\n1\n2\n3\n4\n5\n6\n7");
        e.focus(&clock, true);
        e.select(0, 10);
        let mut b = Bitmap::new(&d, 240, 84, 1., Ground::Opaque).unwrap();
        b.draw(|painter| {
            e.paint(
                &Paint {
                    skin: &skin,
                    painter,
                    clock: &clock,
                    flow: Flow::of(lang),
                    setter: &t,
                    text: TextSize::default(),
                    ground: SYSTEM.window,
                },
                Rect::new(0., 0., 240., 84.),
            )
        })
        .unwrap();
        assert_eq!(t.take_failed(), None);
        assert!(e.track().unwrap().x < 10.);
        assert!(e.rectangles(0..10).unwrap().len() >= 2);
        e.select(0, 0);
        e.key(key(0x25, false, false), &mut Clip::default())
            .unwrap();
        assert_eq!(e.sel.caret, 1);
    }
}
#[test]
fn the_router_counts_a_third_press_and_leaves_tab_to_the_page() {
    use crate::clock::{Clock, Motion};
    use car_platform::ui::window::{Event, Pointer, Press};
    let mut e = setup("one two\nthree");
    let clock = Clock::new(Motion::Nothing);
    let clicks = Clicks {
        wheel: crate::scroll::Wheel::Lines(3),
        interval: std::time::Duration::from_millis(500),
        width: 4.,
        height: 4.,
    };
    let route = |e: &mut Editor, event| {
        e.route(&event, &clock, &clicks, &mut Clip::default())
            .unwrap()
    };
    for twice in [false, true, false] {
        route(
            &mut e,
            Event::Pointer(Pointer::Down {
                at: Point::new(6., 5.),
                press: Press::Left,
                twice,
                held: Held::default(),
            }),
        );
    }
    assert_eq!(e.selected(), Some("one two\n"));
    assert_eq!(route(&mut e, Event::Key(key(9, false, false))), Reply::Pass);
    assert_eq!(
        route(&mut e, Event::Key(key(0x79, false, true))),
        Reply::Menu
    );
    assert_eq!(
        route(&mut e, Event::Key(key(0x5d, false, false))),
        Reply::Menu
    );
}
fn setup(s: &str) -> Editor {
    let mut e = Editor::new(Field::new(Kind::Multi, ""));
    e.load(s);
    let t = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
    e.arrange(
        &t,
        Role::Body.style(TextSize::default()),
        Rect::new(0., 0., 140., 42.),
    )
    .unwrap();
    e
}
#[test]
fn keyboard_and_busy_clipboard() {
    let mut e = setup("ab cd\n😀");
    let mut c = Clip(None);
    let mut hit =
        |e: &mut Editor, code, ctrl, shift| e.key(key(code, ctrl, shift), &mut c).unwrap();
    assert_eq!(hit(&mut e, 9, false, false), Reply::Pass);
    hit(&mut e, 0x27, true, true);
    assert_eq!(e.selected(), Some("ab "));
    hit(&mut e, 0x58, true, false);
    assert_eq!(e.selected(), Some("ab "));
    hit(&mut e, 0x23, true, false);
    hit(&mut e, 0x25, false, true);
    assert_eq!(e.selected(), Some("😀"));
    let mut c = Clip(Some(String::new()));
    e.key(key(0x2d, true, false), &mut c).unwrap();
    e.key(key(0x24, true, false), &mut c).unwrap();
    e.key(key(0x2d, false, true), &mut c).unwrap();
    assert_eq!(e.value(), "😀ab cd\n😀");
    e.key(key(8, false, false), &mut c).unwrap();
    assert_eq!(e.value(), "ab cd\n😀");
    assert!(e.type_char('한'));
}
/// As in v0.6.28's boxes; a held Enter that opened a dialog writes nothing in the box it finds there.
#[test]
fn enter_held_down_goes_on_making_lines_in_the_box_it_was_pressed_in() {
    let clock = crate::clock::Clock::new(crate::clock::Motion::Nothing);
    let clicks = super::Clicks::system(1.);
    let mut e = setup("");
    let hear = |e: &mut Editor, event| {
        e.route(&event, &clock, &clicks, &mut Clip::default())
            .unwrap()
    };
    use car_platform::ui::window::Event;
    assert_eq!(hear(&mut e, Event::Again), Reply::Pass);
    hear(&mut e, Event::Key(key(13, false, false)));
    assert_eq!(hear(&mut e, Event::Again), Reply::Taken);
    hear(&mut e, Event::Again);
    assert_eq!(e.value(), "\n\n\n");
    let up = car_platform::ui::window::Key {
        down: false,
        ..key(13, false, false)
    };
    hear(&mut e, Event::Key(up));
    assert_eq!(hear(&mut e, Event::Again), Reply::Pass);
    hear(&mut e, Event::Key(key(13, false, false)));
    e.focus(&clock, false);
    assert_eq!(hear(&mut e, Event::Again), Reply::Pass);
    assert_eq!(e.value(), "\n\n\n\n");
}
#[test]
fn words_paragraphs_drag_and_edges() {
    let mut e = setup("one two\nthree\nfour\nfive\nsix");
    let at = |pos| e.layout.borrow().caret(pos, false).unwrap().centre();
    let (a, b) = (at(1), at(5));
    e.press(a, 2, false).unwrap();
    assert_eq!(e.selected(), Some("one"));
    e.drag(b).unwrap();
    assert_eq!(e.selected(), Some("one two"));
    e.press(a, 3, false).unwrap();
    assert_eq!(e.selected(), Some("one two\n"));
    e.drag(Point::new(1., 80.)).unwrap();
    assert!(e.tick_drag().unwrap());
    e.release();
    assert!(!e.tick_drag().unwrap());
    assert!(e.wheel(3., crate::scroll::Wheel::Lines(3)));
    assert!(!e.wheel(1., crate::scroll::Wheel::Lines(3)));
    e.press(a, 1, false).unwrap();
    e.press(b, 1, true).unwrap();
    assert!(!e.sel.range().is_empty());
}

/// tests/test_gui_one_line.py: a box of one line shows the whole of it, in the middle, and keeps its size.
#[test]
fn a_one_line_box_shows_its_whole_line_centred_in_the_same_size() {
    use crate::{
        clock::{Clock, Motion},
        layout::{Flow, Measuring},
        paint::Skin,
        theme::{Appearance, Design, Theme, Token},
        tree::{Paint, Widget},
    };
    use car_platform::ui::painter::{Bitmap, Ground};
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);
    for locale in ["en", "ko"] {
        for scale in [1f32, 1.5] {
            let setter = Typesetter::new(&drawing, locale, Reading::LeftToRight);
            setter.set_scale(scale);
            let m = Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            };
            let mut e = Editor::new(Field::new(Kind::Line, ""));
            e.load("Example");
            let tall = Widget::height(&e, &m, 300.);
            assert_eq!((tall * scale).round(), 36. * scale, "{locale} {scale}");
            let (w, h) = ((300. * scale) as u32, (36. * scale) as u32);
            let mut to = Bitmap::new(&drawing, w, h, scale, Ground::Opaque).unwrap();
            to.draw(|painter| {
                e.paint(
                    &Paint {
                        painter,
                        skin: &skin,
                        setter: &setter,
                        clock: &clock,
                        flow: Flow::LeftToRight,
                        text: TextSize::default(),
                        ground: skin.colour(Token::Card),
                    },
                    Rect::new(0., 0., 300., tall),
                )
            })
            .unwrap();
            let caret = e.caret().unwrap().unwrap();
            let line = setter
                .paragraph("0", &Setting::line(Role::Body.style(TextSize::default())))
                .unwrap()
                .extent()
                .height;
            assert!((caret.h - line).abs() < 0.01, "the whole line");
            assert!(caret.y >= 0. && caret.end_y() <= tall);
            let off = (caret.y * 2. + caret.h - tall) * scale;
            assert!(off.abs() <= 1.01, "centred: {off} {locale} {scale}");
        }
    }
}
/// The words, the caret, the selection and the room a line has are all of the field's own size.
#[test]
fn a_field_in_the_reading_size_has_its_caret_and_its_line() {
    use crate::{
        clock::{Clock, Motion},
        layout::{Flow, Measuring},
        paint::Skin,
        theme::{Appearance, Design, Theme},
        tree::{Paint, Widget},
    };
    use car_platform::ui::{
        Colour,
        painter::{Bitmap, Ground},
    };
    let d = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&d, Theme::new(Appearance::Light, Design::Soft, None));
    for (lang, flow) in [("en", Reading::LeftToRight), ("ar", Reading::RightToLeft)] {
        let t = Typesetter::new(&d, lang, flow);
        for kind in [Kind::Multi, Kind::Line] {
            let [body, reading] = [Role::Body, Role::Reading].map(|role| {
                let mut field = Field::new(kind, "Name");
                field.role = role;
                let mut e = Editor::new(field);
                e.load("one two");
                e.focus(&clock, true);
                let mut b = Bitmap::new(&d, 240, 84, 1., Ground::Opaque).unwrap();
                b.draw(|painter| {
                    let text = TextSize::default();
                    let with = Paint {
                        skin: &skin,
                        painter,
                        clock: &clock,
                        flow: Flow::of(lang),
                        setter: &t,
                        text,
                        ground: Colour::rgb(255, 255, 255),
                    };
                    e.paint(&with, Rect::new(0., 0., 240., 84.))
                })
                .unwrap();
                let words = e.rectangles(0..7).unwrap();
                let line = t
                    .paragraph("one", &Setting::line(role.style(TextSize::default())))
                    .unwrap()
                    .extent()
                    .height;
                let caret = e.caret().unwrap().unwrap().h;
                assert!((caret - line).abs() < 1., "{caret} {line}");
                let m = Measuring {
                    measure: &t,
                    text: TextSize::new(2.),
                    scale: 1.,
                };
                (caret, words[0].w, e.height(&m, 200.))
            });
            assert!(reading.0 > body.0 * 1.25 && reading.1 > body.1 * 1.25);
            if kind == Kind::Line {
                assert!(reading.2 > body.2, "a line of it is never cut");
            }
        }
    }
}
