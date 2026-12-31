use super::{ready, with_settings_scene};
use car_platform::ui::window::{Event, Pointer, Press};
use car_ui::{
    chrome::Spoken,
    clock::Motion,
    controls::{
        By, Control, Focus,
        tab::Tab,
        touch::{self, Looks},
    },
};
use std::time::Duration;

fn switch(slow: bool, keyboard: bool, moves: bool) {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        s.clock.set_motion(Motion::All);
        let wait = Duration::from_secs(2);
        for name in s.shell.names.clone() {
            if keyboard {
                let key = Event::Key(car_platform::ui::window::Key {
                    code: 9,
                    down: true,
                    again: false,
                    held: Default::default(),
                });
                touch::cues(&mut s.shell.tree, &s.clock, &key);
                s.focus_page(&d.page, By::Keyboard);
                let id = s.router.focus.unwrap();
                let tab = &s.shell.tree.get::<Spoken<Tab>>(id).unwrap().0;
                assert!(tab.touch().shows_ring(&s.clock));
            }
            let i = s.shell.names.iter().position(|&n| n == name).unwrap();
            let at = s.shell.tree.rect(s.shell.tabs[i]).centre();
            let press = Press::Left;
            if moves {
                s.input(Event::Pointer(Pointer::Moved(at)), &d.page);
            }
            let down = Event::Pointer(Pointer::Down {
                at,
                press,
                twice: false,
                held: Default::default(),
            });
            touch::cues(&mut s.shell.tree, &s.clock, &down);
            s.input(down, &d.page);
            s.clock.tick(s.clock.now() + Duration::from_millis(60));
            assert_eq!(
                s.input(Event::Pointer(Pointer::Up { at, press }), &d.page),
                Some(super::super::input::Action::Page(name))
            );
            d.page = name.into();
            surface.rebuild(s, d, s.hero.clone());
            if slow {
                s.clock.tick(s.clock.now() + wait);
            }
            surface.contents(s, d);
            s.input(Event::Pointer(Pointer::Left), &d.page);
            s.clock.tick(s.clock.now() + wait);
            for (&id, &page) in s.shell.tabs.iter().zip(&s.shell.names) {
                let tab = &s.shell.tree.get::<Spoken<Tab>>(id).unwrap().0;
                assert_eq!(tab.is_chosen(), page == name);
                let t = tab.touch();
                assert_eq!(t.looks(&s.clock), Looks::REST, "{page} after {name}");
                assert_eq!(
                    t.press().focus(),
                    if page == name {
                        Focus::Quiet
                    } else {
                        Focus::Away
                    },
                    "{page} after {name}"
                );
                assert!(!t.ringed());
            }
        }
    });
}

#[test]
fn click_each_tab() {
    switch(false, false, true);
}

#[test]
fn slow_page_between_clicks() {
    switch(true, false, false);
}

#[test]
fn keyboard_then_mouse() {
    switch(false, true, true);
}
