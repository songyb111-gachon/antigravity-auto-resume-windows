//! The main window's fields under an input method, which is stood in for by what its messages leave in the field's mailbox.
use super::{super::editing, ready, with_settings_scene};
use crate::data::Data;
use car_platform::ui::{
    ime::{Message, Target, Update},
    window::{Event, Held, Key, Pointer, Press},
};
use car_ui::{
    controls::By,
    edit::{Editor, TextField},
    tree::Change,
};

#[path = "written_tests.rs"]
mod written;

const WORDS: &str = "setting.custom_message";
type Scene = super::super::Scene;
type Surface<'a> = super::super::Surface<'a>;

/// Settings' own words, with the keyboard in them.
fn written(surface: &mut Surface<'_>, s: &mut Scene, d: &mut Data) {
    ready(surface, s, d);
    let m = d.settings.as_mut().unwrap();
    m.insert("continuation_style".into(), "custom".into());
    m.insert("custom_message".into(), "".into());
    surface.book = Default::default();
    d.select_section("continuation");
    surface.rebuild(s, d, s.hero.clone());
    surface.contents(s, d);
    let id = s.shell.nodes.id(WORDS).unwrap();
    s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
    surface.contents(s, d);
}
fn field(s: &Scene) -> &Editor {
    let id = s.shell.nodes.id(WORDS).unwrap();
    s.shell.tree.get::<Editor>(id).unwrap()
}
fn compose(s: &Scene, text: &str) {
    let Target::Field(inbox) = field(s).ime_target() else {
        panic!("a field to write in")
    };
    inbox.post(Message::Change(Update {
        preedit: Some(text.into()),
        ..Default::default()
    }))
}
fn told(surface: &mut Surface<'_>, s: &mut Scene, d: &Data) {
    surface.route(s, d, &Event::Woken, Some(WORDS));
}
fn finish(s: &mut Scene) {
    let id = s.shell.nodes.id(WORDS).unwrap();
    let Target::Field(inbox) = field(s).ime_target() else {
        panic!()
    };
    inbox.post(Message::Complete);
    s.shell.tree.change::<Editor>(id, |_| Some(Change::Look));
}

#[test]
fn a_composition_is_drawn_in_the_field_goes_on_over_a_rebuild_and_is_the_pages_once_it_ends() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        compose(s, "한");
        told(surface, s, d);
        assert_eq!((field(s).display().as_ref(), field(s).value()), ("한", ""));
        assert!(!surface.book.dirty());
        // A late answer, another size: the page is made anew under the person's hands.
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        assert_eq!(field(s).display(), "한");
        assert_eq!(s.router.focus, s.shell.nodes.id(WORDS));
        compose(s, "한국");
        told(surface, s, d);
        assert_eq!(field(s).display(), "한국");
        finish(s);
        told(surface, s, d);
        assert_eq!(field(s).value(), "한국");
        assert!(surface.book.dirty(), "the page has the words");
    })
}

#[test]
fn a_composition_ends_before_what_is_the_windows_and_never_by_the_input_methods_own_keys() {
    let key = |code, control, down| {
        Event::Key(Key {
            code,
            down,
            again: false,
            held: Held {
                control,
                ..Default::default()
            },
        })
    };
    let press = Event::Pointer(Pointer::Down {
        at: Default::default(),
        press: Press::Left,
        twice: false,
        held: Default::default(),
    });
    for e in [
        press,
        Event::Menu(None),
        Event::SystemChar('s'),
        key(9, false, true),
        key(9, true, true),
        key(13, false, true),
        key(27, false, true),
        key(0x56, true, true),
    ] {
        assert!(editing::finishes(&e), "{e:?}");
    }
    // Enter, Escape and Space in a composition come as VK_PROCESSKEY; Shift, Ctrl and the keys that switch Hangul, Kana
    // and conversion are part of writing. An Enter that comes up belonged to it too.
    for e in [
        key(0xe5, false, true),
        key(0xe5, true, true),
        key(16, false, true),
        key(17, true, true),
        key(0x15, false, true),
        key(0x19, false, true),
        key(0x1c, false, true),
        key(13, false, false),
        Event::Text('a'),
        Event::Woken,
        Event::Focus(true),
    ] {
        assert!(!editing::finishes(&e), "{e:?}");
    }
}

#[test]
#[ignore = "gui_lock.sh, a hidden window, never shown"]
fn the_main_window_finishes_a_composition_before_a_press_and_before_its_page_goes() {
    use super::super::*;
    let _aware = PerMonitor::enter();
    let mail = Rc::new(RefCell::new(Mail::default()));
    let window = Window::unshown(
        Plan {
            kind: Kind::Main,
            title: TITLE,
            at: Pixels::new(-2400, 100, 1000, 618),
            sizes: Sizes::new((1000., 618.), (800., 420.)),
            framed: Some(chrome::framed(&measure::preferences().theme)),
        },
        &mail,
    )
    .unwrap();
    let editing = editing::Editing::new(ui::ime::attach(&window));
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        let hero = s.hero.clone();
        let spare = Scene {
            providers: Default::default(),
            shell: surface.build(d, &s.clock, &hero),
            router: Default::default(),
            clock: s.clock.clone(),
            hero,
        };
        let state = RefCell::new(std::mem::replace(s, spare));
        let value = || field(&state.borrow()).value().to_owned();
        let write = |surface: &mut Surface<'_>, d: &Data, finish| {
            editing.write(&state, &window, surface, d, finish)
        };
        assert!(!write(surface, d, false));
        compose(&state.borrow(), "한");
        assert!(write(surface, d, false));
        assert_eq!(value(), "", "still being composed");
        assert!(write(surface, d, true), "a press");
        assert_eq!(value(), "한");
        assert!(surface.book.dirty());
        compose(&state.borrow(), "국");
        editing.leave(false, &state, &window, surface, d);
        editing.leave(true, &state, &window, surface, d);
        assert_eq!(value(), "한", "made anew, it goes on");
        d.page = "overview".into();
        editing.leave(true, &state, &window, surface, d);
        assert_eq!(value(), "한국", "gone, it is whole");
    });
}

#[test]
fn replacement_waits_for_preedit_and_a_late_result() {
    with_settings_scene(|surface, s, d| {
        written(surface, s, d);
        let dialogs = super::super::dialogs::Host::default();
        let mut follow = super::super::replacement::Follow::new(
            &Default::default(),
            surface.skin.theme(),
            Default::default(),
            d,
        );
        follow.text_changed(1., 1.5);
        compose(s, "한");
        told(surface, s, d);
        assert!(!surface.book.dirty());
        follow.edits(editing::pending_edits(&mut surface.book, s, &dialogs));
        assert!(follow.deferred_note());
        finish(s);
        told(surface, s, d);
        assert_eq!(field(s).value(), "한");
        assert!(surface.book.dirty());
    });
}
