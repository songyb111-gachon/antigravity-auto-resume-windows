//! What is written, marked and undone in a page's fields: hunt h4, 2, 6, 7 and 14.
use super::super::{super::editing, ready, with_settings_scene};
use crate::{data::Data, page::Key as Name};
use car_platform::ui::{
    Point,
    window::{Event, Held, Key, Pointer, Press, Window},
};
use car_ui::{
    access::{Act, Request},
    controls::By,
    edit::{Editor, TextField},
    tree::{NodeId, Tree},
};
use std::time::Duration;

const ALL: Name = "setting.custom_message";
const ONE: Name = "custom.per_reason";
type Scene = super::super::super::Scene;
type Surface<'a> = super::super::super::Surface<'a>;

/// Settings with a text of its own for each reason, high enough that nothing is scrolled away.
fn written(surface: &mut Surface<'_>, s: &mut Scene, d: &mut Data) {
    ready(surface, s, d);
    let m = d.settings.as_mut().unwrap();
    m.insert("continuation_style".into(), "custom".into());
    m.insert("custom_message_mode".into(), "per_reason".into());
    m.insert("custom_message".into(), "ABC".into());
    surface.book = Default::default();
    surface.room.height = 2400;
    d.select_section("continuation");
    surface.rebuild(s, d, s.hero.clone());
    surface.contents(s, d);
    drawn(surface, s);
}
/// The fields know their letters' places once they were drawn.
fn drawn(surface: &Surface<'_>, s: &Scene) {
    let style = car_ui::theme::Role::Body.style(Default::default());
    for key in [ALL, ONE] {
        let id = s.shell.nodes.id(key).unwrap();
        let mut at = s.shell.tree.rect(id);
        at.h = at.h.min(60.);
        let e = s.shell.tree.get::<Editor>(id).unwrap();
        e.arrange(&surface.setter, style, at).unwrap();
    }
}
fn field<'a>(s: &'a Scene, key: &str) -> &'a Editor {
    let id = s.shell.nodes.id(key).unwrap();
    s.shell.tree.get(id).unwrap()
}
fn focus(surface: &mut Surface<'_>, s: &mut Scene, d: &Data, key: &str) {
    let id = s.shell.nodes.id(key).unwrap();
    s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
    surface.contents(s, d);
}
/// One event of several that came at once: nothing is laid out or flushed after it.
fn event(surface: &mut Surface<'_>, s: &mut Scene, d: &Data, e: Event) {
    let target = s.aimed(&e);
    if !surface.route(s, d, &e, target) {
        s.input(e, &d.page);
    }
}
fn turn(surface: &mut Surface<'_>, s: &mut Scene, d: &mut Data) {
    surface.book.flush(d, 0);
    surface.contents(s, d);
    drawn(surface, s);
}
fn key(code: u16) -> Event {
    let held = Held {
        control: matches!(code, 0x41 | 0x5a),
        ..Default::default()
    };
    Event::Key(Key {
        code,
        down: true,
        again: false,
        held,
    })
}
fn down(at: Point) -> Event {
    Event::Pointer(Pointer::Down {
        at,
        press: Press::Left,
        twice: false,
        held: Default::default(),
    })
}

#[test]
fn what_is_typed_right_after_a_press_is_written_where_it_was_pressed() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        focus(surface, s, d, ALL);
        let at = s.shell.tree.rect(s.shell.nodes.id(ONE).unwrap());
        let at = Point::new(at.x + 5., at.y + 5.);
        event(surface, s, d, down(at));
        let up = Pointer::Up {
            at,
            press: Press::Left,
        };
        event(surface, s, d, Event::Pointer(up));
        event(surface, s, d, Event::Text('x'));
        assert_eq!(field(s, ALL).value(), "ABC");
        assert_eq!(field(s, ONE).value(), "x");
        turn(surface, s, d);
        assert_eq!(s.router.focus, s.shell.nodes.id(ONE));
        assert_eq!((field(s, ALL).value(), field(s, ONE).value()), ("ABC", "x"));
    })
}

#[test]
fn undo_never_brings_the_words_of_one_reason_into_another() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        focus(surface, s, d, ONE);
        for c in "mine".chars() {
            event(surface, s, d, Event::Text(c));
        }
        event(surface, s, d, key(0x41));
        event(surface, s, d, key(8));
        turn(surface, s, d);
        assert_eq!(field(s, ONE).value(), "");
        // Built anew it is the same text still, and its steps are there.
        surface.rebuild(s, d, s.hero.clone());
        turn(surface, s, d);
        assert!(field(s, ONE).can_undo());

        focus(surface, s, d, "custom.edit_for");
        event(surface, s, d, key(115));
        event(surface, s, d, key(40));
        event(surface, s, d, key(13));

        turn(surface, s, d);
        assert!(!field(s, ONE).can_undo());
        focus(surface, s, d, ONE);
        event(surface, s, d, key(0x5a));
        turn(surface, s, d);
        assert_eq!(field(s, ONE).value(), "");
    })
}

#[test]
fn what_another_program_marks_is_what_the_next_letter_replaces() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        focus(surface, s, d, ALL);
        event(surface, s, d, key(0x23));
        turn(surface, s, d);
        assert_eq!(field(s, ALL).selection().caret, 3);
        let id = s.shell.nodes.id(ALL).unwrap();
        let told = {
            let (nodes, _) = s.read();
            let routes = s.providers.borrow();
            let found = nodes.iter().find(|n| routes.node(n.key) == Some(id));
            found.unwrap().key
        };
        let ask = |act| Request { key: told, act };
        s.invoke(ask(Act::SelectText(1..2)), surface, d);
        turn(surface, s, d);
        assert_eq!(field(s, ALL).selected(), Some("B"));
        event(surface, s, d, Event::Text('X'));
        turn(surface, s, d);
        assert_eq!(field(s, ALL).value(), "AXC");
        s.invoke(ask(Act::Write("other".into())), surface, d);
        turn(surface, s, d);
        assert_eq!(field(s, ALL).value(), "other");
        let kept = surface.book.dirty();
        assert!(kept, "the page has the words");
        surface.rebuild(s, d, s.hero.clone());
        turn(surface, s, d);
        assert_eq!(field(s, ALL).value(), "other");
    })
}

struct Alone<'a>(std::cell::RefCell<&'a mut Tree>);
impl editing::Fields for Alone<'_> {
    fn tree<T>(&self, f: impl FnOnce(&mut Tree, Option<NodeId>, f32) -> T) -> Option<T> {
        Some(f(&mut self.0.borrow_mut(), None, 1.))
    }
    fn window<T>(&self, _: impl FnOnce(&Window) -> T) -> Option<T> {
        None
    }
}

#[test]
fn a_selection_goes_on_while_the_pointer_stands_still_past_the_edge() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        let id = s.shell.nodes.id(ALL).unwrap();
        s.shell.tree.change::<Editor>(id, |e| {
            e.load(&"line\n".repeat(60));
            None
        });
        drawn(surface, s);
        let at = s.shell.tree.rect(id);
        event(surface, s, d, down(Point::new(at.x + 5., at.y + 5.)));
        let below = Point::new(at.x + 5., at.y + 90.);
        event(surface, s, d, Event::Pointer(Pointer::Moved(below)));
        let pull = editing::Pull::default();
        let ms = Duration::from_millis;
        let due = |s: &mut Scene, now| pull.due(&Alone((&mut s.shell.tree).into()), now);
        assert_eq!(due(s, ms(0)), None);
        assert_eq!(pull.wait(ms(20)), ms(30));
        assert_eq!(due(s, ms(20)), None);
        let mut last = field(s, ALL).selection().caret;
        for turn in 1..4 {
            assert_eq!(due(s, ms(turn * 50)), Some(id));
            assert!(surface.route(s, d, &Event::Beat, Some(ALL)));
            let now = field(s, ALL).selection().caret;
            assert!(now > last, "{now} {last}");
            last = now;
        }
        let up = Pointer::Up {
            at: below,
            press: Press::Left,
        };
        event(surface, s, d, Event::Pointer(up));
        assert_eq!(due(s, ms(500)), None);
        assert_eq!(pull.wait(ms(500)), Duration::MAX);
        assert_eq!(field(s, ALL).selection().caret, last);
    })
}
