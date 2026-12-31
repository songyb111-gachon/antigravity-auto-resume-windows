//! Editing each kind of input and putting it back through a mounted page.
use super::*;
use car_ui::{
    access::{Act, Request},
    chrome::Spoken,
    controls::button::{Button, Weight},
};

#[test]
fn save_takes_the_accent_and_gives_it_back_for_each_kind_of_edit() {
    for (section, name) in [
        ("general", "setting.notifications"),
        ("general", "setting.__startup"),
        ("advanced", "setting.max_no_progress"),
        ("appearance", "setting.theme"),
        ("continuation", "setting.custom_message"),
    ] {
        with_settings_scene(|surface, s, d| {
            ready(surface, s, d);
            let settings = d.settings.as_mut().unwrap();
            settings.insert("continuation_style".into(), "custom".into());
            settings.insert("custom_message".into(), "ABC".into());
            settings.insert("theme".into(), "system".into());
            surface.book = Default::default();
            surface.room.height = 3000;
            d.select_section(section);
            surface.rebuild(s, d, s.hero.clone());
            surface.contents(s, d);
            for i in 0..3 {
                if i > 0 {
                    let id = s
                        .shell
                        .nodes
                        .id(name)
                        .unwrap_or_else(|| panic!("missing {name}"));
                    if name == "setting.theme" {
                        s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
                        surface.contents(s, d);
                        press(surface, s, d, key(115, false));
                        press(surface, s, d, key(if i == 1 { 40 } else { 38 }, false));
                        press(surface, s, d, key(13, false));
                    } else if name == "setting.custom_message" {
                        let route = {
                            let (nodes, _) = s.read();
                            let routes = s.providers.borrow();
                            nodes
                                .iter()
                                .find(|n| routes.node(n.key) == Some(id))
                                .unwrap()
                                .key
                        };
                        let act = Act::Write(if i == 1 { "ABCx" } else { "ABC" }.into());
                        s.invoke(Request { key: route, act }, surface, d);
                    } else {
                        let act = if name == "setting.max_no_progress" {
                            Act::Set(if i == 1 { 4. } else { 3. })
                        } else {
                            Act::Toggle
                        };
                        surface
                            .book
                            .send(crate::page::Message::Access(name, act), d);
                    }
                    surface.book.flush(d, 0);
                    surface.contents(s, d);
                }
                assert_eq!(surface.book.dirty(), i == 1, "{name} {i}");
                let id = s.shell.footer.unwrap()[1];
                let save = s.shell.tree.get::<Spoken<Button>>(id).unwrap();
                let want = if i == 1 {
                    Weight::Primary
                } else {
                    Weight::Plain
                };
                let theme = surface.skin.theme();
                assert_eq!(
                    save.0.paints(theme),
                    Button::new("", want).paints(theme),
                    "{name} {i}"
                );
            }
        })
    }
}

#[test]
fn a_card_read_lights_the_header_but_only_an_action_disables_both_footer_buttons() {
    use crate::hero::Hero;
    use car_ui::{controls::Control, light::State};
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.complete(Read::Dashboard, golden("dashboard"), 1);
        d.complete(Read::Power, golden("power-action"), 1);
        d.busy = Default::default();
        surface.contents(s, d);
        let before = Hero::read("en", d, d.now).light;
        assert_ne!(before, State::Checking);
        let mut hold = super::super::super::input::BusyHold::default();
        for (card, on) in [(true, true), (true, false), (false, true), (false, false)] {
            d.busy.change(card, on);
            surface.contents(s, d);
            let current = Hero::read("en", d, d.now).light;
            assert_eq!(current, if on { State::Checking } else { before });
            hold.follow(&mut s.shell, &s.clock, d.busy.waiting());
            for id in s.shell.footer.unwrap() {
                let button = s.shell.tree.get::<Spoken<Button>>(id).unwrap();
                assert_eq!(button.0.touch().is_ready(), card || !on);
                let theme = surface.skin.theme();
                let mut plain = Button::new("", Weight::Plain);
                if !card && on {
                    plain.set_ability(&s.clock, car_ui::controls::Ability::Busy);
                }
                assert_eq!(button.0.paints(theme), plain.paints(theme));
            }
        }
    })
}
