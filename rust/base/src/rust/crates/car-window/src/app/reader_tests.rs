//! What a screen reader or another program still holds of a page.
use super::{ready, with_settings_scene};
use car_ui::{
    access::{Act, Key, Request},
    tree::NodeId,
};

fn told(s: &super::super::Scene, id: NodeId) -> Key {
    let (nodes, _) = s.read();
    let routes = s.providers.borrow();
    let found = nodes.iter().find(|n| routes.node(n.key) == Some(id));
    found.unwrap().key
}

#[test]
fn an_element_of_a_page_that_is_gone_reaches_nothing_and_the_others_go_on() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.page = "overview".into();
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        let button = s.shell.nodes.id("overview.toggle").unwrap();
        let (tab, toggle) = (told(s, s.shell.tabs[2]), told(s, button));
        let press = |key| Request {
            key,
            act: Act::Press,
        };
        assert!(s.invoke(press(toggle), surface, d).is_some());
        // Built anew at another size it is the same button.
        surface.rebuild(s, d, s.hero.clone());
        assert!(!s.shell.tree.holds(button));
        assert!(s.invoke(press(toggle), surface, d).is_some());
        for page in [
            "pending",
            "history",
            "statistics",
            "diagnostics",
            "settings",
        ] {
            d.page = page.into();
            surface.rebuild(s, d, s.hero.clone());
            surface.contents(s, d);
            assert!(s.invoke(press(toggle), surface, d).is_none(), "{page}");
            assert!(s.read().0.iter().all(|n| n.key != toggle), "{page}");
            // The tabs are the window's own.
            assert_eq!(told(s, s.shell.tabs[2]), tab);
        }
    })
}

/// WindowReopen.FocusPending: the header's Start watcher is there once a status says that the watcher is off.
#[test]
fn a_window_opened_anew_gives_start_watcher_the_keyboard_once_it_is_offered() {
    use crate::data::Read;
    use car_ui::controls::By;
    for moved in [false, true] {
        with_settings_scene(|surface, s, d| {
            ready(surface, s, d);
            d.page = "overview".into();
            surface.rebuild(s, d, s.hero.clone());
            surface.initial_focus(s, Some("start"));
            surface.contents(s, d);
            assert_eq!(s.router.focus, Some(s.shell.tabs[0]));
            if moved {
                let tab = s.shell.tabs[1];
                s.router.focus(&mut s.shell, &s.clock, tab, By::Keyboard);
            }
            let off = r#"{"ok":true,"status":{"watcher_running":false},"pending":[],"history":[],"week":{}}"#;
            let off = car_machine::json::from_str(off).unwrap();
            d.complete(
                Read::Dashboard,
                Ok(car_surface::wire::Reply::read(off).unwrap()),
                0,
            );
            surface.contents(s, d);
            let expected = if moved {
                s.shell.tabs[1]
            } else {
                s.shell.nodes.id("start").unwrap()
            };
            assert_eq!(s.router.focus, Some(expected));
        })
    }
}

#[test]
fn a_control_without_a_name_of_its_own_passes_the_tab_it_stands_under() {
    use super::super::replacement::focus_name;
    use car_ui::controls::By;
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        for (key, name) in [
            ("setting.interface_language", "setting.interface_language"),
            ("power.logs", "section.general"),
        ] {
            let id = s.shell.nodes.id(key).unwrap();
            s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
            assert_eq!(s.router.focus, Some(id));
            assert_eq!(focus_name(s, d), name);
        }
        d.page = "pending".into();
        surface.rebuild(s, d, s.hero.clone());
        let list = s.shell.nodes.id("records").unwrap();
        s.router.focus(&mut s.shell, &s.clock, list, By::Keyboard);
        assert_eq!(focus_name(s, d), "page.pending");
    })
}
