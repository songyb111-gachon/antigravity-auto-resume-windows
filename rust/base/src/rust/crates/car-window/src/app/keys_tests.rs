//! What stays with the person while the window works under them.
use super::{ready, with_settings_scene};
use crate::data::{Data, Read, tests::golden};
use car_platform::ui::window::{Event, Held, Key};
use car_ui::controls::By;

fn key(code: u16, shift: bool) -> Event {
    Event::Key(Key {
        down: true,
        code,
        again: false,
        held: Held {
            shift,
            ..Default::default()
        },
    })
}
/// As the loop gives it: the page first, then the window's own router.
fn press(
    surface: &mut super::super::Surface<'_>,
    s: &mut super::super::Scene,
    d: &mut Data,
    e: Event,
) {
    let target = s.aimed(&e);
    if !surface.route(s, d, &e, target) {
        s.input(e, &d.page);
    }
    surface.book.flush(d, 0);
    surface.contents(s, d);
}
fn focused(s: &super::super::Scene) -> Option<crate::page::Key> {
    s.shell.nodes.key(s.router.focus?)
}

#[test]
fn only_sortable_lists_take_forward_tab_on_the_heading() {
    use car_ui::list::List;
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.complete(Read::Dashboard, golden("dashboard"), 0);
        d.page = "pending".into();
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        let id = s.shell.nodes.id("records").unwrap();
        s.shell.nodes.stops = vec![id];
        for sortable in [false, true] {
            s.shell.tree.change::<List>(id, |l| {
                l.sortable = sortable;
                None
            });
            s.router.focus = s.shell.tabs.last().copied();
            s.input(key(9, false), "pending");
            assert_eq!(s.router.focus, Some(id));
            assert_eq!(
                s.shell.tree.get::<List>(id).unwrap().heading_focus,
                sortable.then_some(0)
            );
        }
    });
}

#[test]
fn tab_goes_on_from_a_button_that_went_off_under_the_keyboard() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.complete(Read::Dashboard, golden("dashboard"), 0);
        d.page = "pending".into();
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        let id = |s: &super::super::Scene, k| s.shell.nodes.id(k).unwrap();
        for (shift, next) in [(false, "pending.timeline"), (true, "records")] {
            let cancel = id(s, "pending.cancel_recovery");
            for (key, on) in [
                ("pending.cancel_recovery", true),
                ("pending.retry", false),
                ("pending.timeline", true),
            ] {
                let id = id(s, key);
                able(s, id, on);
            }
            s.router.focus(&mut s.shell, &s.clock, cancel, By::Keyboard);
            assert_eq!(s.router.focus, Some(cancel));
            able(s, cancel, false);
            s.input(key(9, shift), "pending");
            assert_eq!(focused(s), Some(next));
        }
    })
}
fn able(s: &mut super::super::Scene, id: car_ui::tree::NodeId, on: bool) {
    use car_ui::{
        chrome::Spoken,
        controls::{Ability, Control, button::Button},
    };
    let clock = s.clock.clone();
    s.shell.tree.change::<Spoken<Button>>(id, |b| {
        b.0.set_ability(&clock, if on { Ability::Ready } else { Ability::Off })
    });
}

#[test]
fn an_answer_for_a_card_leaves_the_list_and_the_number_above_it() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let language = "setting.interface_language";
        let id = s.shell.nodes.id(language).unwrap();
        s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
        surface.contents(s, d);
        press(surface, s, d, key(115, false));
        let open = |s: &super::super::Scene| {
            let mut open = false;
            s.shell.tree.walk(|n| {
                open |= n
                    .widget
                    .is_some_and(|w| w.said().opened == Some(car_ui::access::Opened::Open))
            });
            open
        };
        assert!(open(s));
        d.complete(Read::Power, golden("power-action"), 0);
        surface.contents(s, d);
        for on in [true, false] {
            d.busy.change(false, on);
            surface.contents(s, d);
        }
        assert!(open(s) && focused(s) == Some(language));
        press(surface, s, d, key(27, false));

        d.select_section("advanced");
        surface.contents(s, d);
        let number = "setting.max_no_progress";
        let id = s.shell.nodes.id(number).unwrap();
        s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
        surface.contents(s, d);
        let typed = |s: &super::super::Scene| {
            let mut words = None;
            s.shell.tree.walk(|n| {
                if n.id == id
                    && let car_ui::access::Value::Text(text, _) = n.widget.unwrap().said().value
                {
                    words = Some(text.into_owned())
                }
            });
            words.unwrap()
        };
        for _ in 0..4 {
            press(surface, s, d, key(8, false));
            press(surface, s, d, key(46, false));
        }
        assert_eq!(typed(s), "");
        d.complete(Read::Homes, golden("home-suggestion"), 0);
        surface.contents(s, d);
        assert!(s.shell.tree.holds(id));
        assert_eq!((typed(s).as_str(), focused(s)), ("", Some(number)));
    })
}

#[test]
fn tab_takes_a_choice_of_the_messages_lists_and_goes_on() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let m = d.settings.as_mut().unwrap();
        m.insert("continuation_style".into(), "custom".into());
        m.insert("custom_message_mode".into(), "per_reason".into());
        surface.book = Default::default();
        d.select_section("continuation");
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        for list in ["custom.edit_for", "setting.custom_message_mode"] {
            let id = s.shell.nodes.id(list).unwrap();
            s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
            surface.contents(s, d);
            let up = list.starts_with("setting");
            press(surface, s, d, key(115, false));
            press(surface, s, d, key(if up { 38 } else { 40 }, false));
            press(surface, s, d, key(9, false));
            surface.contents(s, d);
            assert_ne!(focused(s), Some(list));
            assert!(s.router.focus.is_some_and(|id| s.shell.tree.holds(id)));
        }
    })
}

#[test]
fn ctrl_tab_goes_to_the_next_page_and_takes_no_row_of_an_open_list() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let list = "setting.interface_language";
        let id = s.shell.nodes.id(list).unwrap();
        s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
        surface.contents(s, d);
        for code in [115, 40] {
            press(surface, s, d, key(code, false));
        }
        let mut e = key(9, false);
        if let Event::Key(k) = &mut e {
            k.held.control = true
        }
        assert!(!surface.route(s, d, &e, Some(list)));
        assert!(s.input(e, &d.page).is_some());
        surface.contents(s, d);
        assert!(!surface.book.dirty());
    })
}

/// DashboardData.SetBusy names what waits for an action in flight. Everything else goes on.
#[test]
fn only_the_buttons_set_busy_names_wait_for_an_action() {
    use car_ui::{
        chrome::Spoken,
        controls::{Ability, Control, button::Button},
    };
    with_settings_scene(|surface, s, d| {
        let m = d.settings.get_or_insert_default();
        m.insert("continuation_style".into(), "custom".into());
        ready(surface, s, d);
        d.settings
            .as_mut()
            .unwrap()
            .insert("continuation_style".into(), "custom".into());
        surface.book = Default::default();
        d.complete(Read::Dashboard, golden("dashboard"), 0);
        d.busy.change(false, true);
        let named = [
            "overview.toggle",
            "start",
            "pending.retry",
            "pending.cancel_recovery",
            "pending.timeline",
            "pending.thread",
            "pending.cancel_all",
            "pending.rescan",
            "history.timeline",
            "history.reset",
            "history.thread",
            "history.clear",
            "action.export",
            "action.check_updates",
            "action.repair",
            "action.stop_watcher",
            "action.demo",
            "action.pick_version",
            "diag.compat_refresh",
        ];
        let mut free = vec![];
        for page in ["overview", "pending", "history", "diagnostics", "settings"] {
            d.page = page.into();
            let sections = if page == "settings" {
                &crate::reopen::SECTIONS[..]
            } else {
                &["general"]
            };
            for section in sections {
                d.select_section(section);
                surface.rebuild(s, d, s.hero.clone());
                surface.contents(s, d);
                for &id in &s.shell.nodes.buttons {
                    let key = s.shell.nodes.key(id).unwrap();
                    let b = s.shell.tree.get::<Spoken<Button>>(id).unwrap();
                    match b.0.touch().ability() {
                        Ability::Busy => assert!(named.contains(&key), "{key} waits"),
                        Ability::Ready => {
                            assert!(!named.contains(&key), "{key} does not wait");
                            free.push(key)
                        }
                        Ability::Off => {}
                    }
                }
            }
        }
        for key in [
            "nav.pending",
            "action.open_logs",
            "action.search_logs",
            "action.detection_check",
            "action.own_report",
            "clear.global",
            "power.logs",
            "homes.add",
        ] {
            assert!(free.contains(&key), "{key}")
        }
        // And they do what they say.
        d.page = "diagnostics".into();
        surface.rebuild(s, d, s.hero.clone());
        let asks = |surface: &super::super::Surface<'_>| surface.book.dialogs.len();
        for (n, key) in ["action.search_logs"].into_iter().enumerate() {
            surface.book.send(crate::page::Message::Press(key), d);
            surface.book.flush(d, 0);
            assert_eq!(asks(surface), n + 1);
        }
    })
}
/// test_gui_v0626_window_fixes: the pointer waits with the window once an action has gone on a while, and is an arrow
/// again as soon as it ends, though it never moved; on a tab it is a hand.
#[test]
fn the_pointer_is_an_arrow_again_when_a_wait_ends() {
    use car_platform::ui::window::Cursor;
    use std::time::Duration;
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let mut hold = super::super::input::BusyHold::default();
        let mut look = |s: &mut super::super::Scene, busy: bool| {
            let super::super::Scene { shell, clock, .. } = s;
            let held = hold.follow(shell, clock, busy);
            s.pointer(held == Some(Duration::ZERO), None)
        };
        assert!(look(s, false) == Cursor::Arrow);
        look(s, true);
        s.clock.tick(s.clock.now() + Duration::from_secs(5));
        assert!(look(s, true) == Cursor::Wait);
        assert!(look(s, false) == Cursor::Arrow);
        s.router.hover = Some(s.shell.tabs[0]);
        assert!(look(s, false) == Cursor::Hand);
    })
}

#[path = "save_edit_tests.rs"]
mod edits;
