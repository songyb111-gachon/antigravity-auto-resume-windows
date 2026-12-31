use super::*;
use crate::{
    plan::Measure,
    wire::{Action as Wire, decode},
};
use car_platform::ui::access::{Act, Checked, Opened, Ready, Role};
use car_ui::clock::Motion;

struct Font;
impl Measure for Font {
    fn size(&self, _: &str, s: &str, _: i32, _: bool) -> (i32, i32) {
        (s.len() as i32 * 8, 18)
    }
    fn ink(&self, _: &str, _: &str) -> (i32, i32) {
        unreachable!()
    }
    fn metrics(&self, _: &str) -> (f64, f64) {
        unreachable!()
    }
}
#[test]
fn modal_tracking_leaves_the_host_free_to_deliver_and_close() {
    use std::sync::mpsc;
    let (tx, rx) = mpsc::channel();
    let (ring, bell) = mpsc::channel();
    let limit = Duration::from_secs(5);
    let menu = Native::start(
        move |_| rx.recv_timeout(limit).ok(),
        move || ring.send(()).unwrap(),
    )
    .unwrap();
    assert!(menu.poll().is_none());
    tx.send(2).unwrap();
    bell.recv_timeout(limit).unwrap();
    assert_eq!(menu.poll(), Some(Some(2)));
}
#[test]
fn mnemonic_cancels_the_previous_hover() {
    let rows = decode(
        r#"[{"text":"How","enabled":true,"items":[{"text":"One","enabled":true,"id":1}]},{"text":"Postpone","enabled":true,"items":[{"text":"Two","enabled":true,"id":2}]}]"#,
    );
    let clock = Clock::new(Motion::Nothing);
    let plan = menu::layout(list(&rows), 1., "en", &Font, None);
    let mut m = menu::control(list(&rows), "Title", &Font, 1.);
    m.show(&clock, false);
    let (nodes, _) = access::menu(&plan, "Title", "Press", (0, 0), m.current(), None);
    let p = nodes[1].at;
    route(&mut m, &plan, &clock, Input::Move((p.x + 2, p.y + 2)));
    assert_eq!(
        route(&mut m, &plan, &clock, Input::Letter('p')),
        Reply::Child(1)
    );
    clock.tick(Duration::from_secs(1));
    m.rested(&clock);
    assert_eq!(m.child(), Some(1));
}
#[test]
fn accessible_hits_follow_the_drawn_rows_and_actions() {
    let rows = decode(
        r#"[{"text":"Status","enabled":false,"id":0},null,{"text":"A & B","enabled":true,"checked":true,"id":9},{"text":"More","enabled":true,"items":[{"text":"Menu","enabled":true,"id":10}]}]"#,
    );
    let clock = Clock::new(Motion::Nothing);
    for locale in ["en", "ar"] {
        let plan = menu::layout(list(&rows), 1.25, locale, &Font, None);
        let mut m = menu::control(list(&rows), "Title", &Font, 1.25);
        m.show(&clock, false);
        route(&mut m, &plan, &clock, Input::Key(0x28));
        let (nodes, focus) = access::menu(&plan, "Title", "Press", (-110, 20), m.current(), None);
        assert_eq!(nodes.len(), 5);
        assert_eq!(nodes[0].said.role, Role::Menu);
        assert_eq!(nodes[1].said.ready, Ready::No);
        assert!(nodes[1].said.press.is_none());
        assert_eq!(nodes[2].said.role, Role::Separator);
        assert_eq!(focus, Some(nodes[3].key));
        assert_eq!(nodes[3].said.checked, Some(Checked::On));
        assert_eq!(nodes[3].said.name, "A & B");
        assert_eq!(nodes[3].said.help, "Press");
        assert_eq!(nodes[4].said.opened, Some(Opened::Closed));
        assert_eq!(m.perform(&clock, 0, Act::Press), Reply::Pass);
        assert_eq!(m.perform(&clock, 3, Act::Open), Reply::Child(3));
        assert_eq!(
            access::menu(&plan, "Title", "Press", (0, 0), m.current(), m.child()).0[4]
                .said
                .opened,
            Some(Opened::Open)
        );
        let i = access::index(focus.unwrap()).unwrap();
        let point = (nodes[3].at.x + 110, nodes[3].at.y - 20);
        assert_eq!(plan.hit(point), Some(i));
        assert_eq!(
            route(
                &mut m,
                &plan,
                &clock,
                Input::Button {
                    point,
                    right: true,
                    down: false
                }
            ),
            Reply::Run(Action::Command(9))
        );
        assert_eq!(m.perform(&clock, i, Act::Press), Reply::Pass);
    }
}
#[test]
fn both_menu_paths_take_the_same_snapshot_and_commands() {
    let items = menu::items(
        &decode(r#"{"enabled":false,"waiting":3,"power_armed":{"action":"sleep"}}"#),
        &Value::Null,
        1.,
        true,
        true,
    );
    let fallback = native(&items);
    assert_eq!(
        fallback
            .iter()
            .filter(|i| i.enabled)
            .map(|i| i.command)
            .collect::<Vec<_>>(),
        [1, 6, 4, 2, 5, 3]
    );
    assert!(fallback[1].rule);
    assert_eq!(
        menu::action(2, true, &"aaaaaaaaaaaaaaaa".into()),
        Some(Wire::Toggle(true))
    );
    assert_eq!(
        menu::action(4, false, &"aaaaaaaaaaaaaaaa".into()),
        Some(Wire::Dashboard {
            page: "pending".into(),
            row: Value::Null
        })
    );
    assert_eq!(
        menu::action(5, false, &"aaaaaaaaaaaaaaaa".into()),
        Some(Wire::DisarmPower("aaaaaaaaaaaaaaaa".into()))
    );
    assert_eq!(menu::action(6, false, &"aaaaaaaaaaaaaaaa".into()), None);
}

#[test]
fn ledger_menu_lifecycle() {
    let icon = crate::stage::icon();
    let c = &icon.content;
    let entries = menu::items(&c.snapshot, &c.catalog, 0., true, true);
    let clock = Clock::new(Motion::All);
    let mut m = MenuWindow::open(entries, c, (900, 670), false, &clock).unwrap();
    let released = m.pages[0].layer.release_check();
    let frame = |m: &MenuWindow| m.pages[0].layer.frames.borrow().last().unwrap().1;
    assert_eq!(frame(&m), 0);
    clock.tick(Duration::from_millis(160));
    m.pages[0]
        .layer
        .events
        .borrow_mut()
        .push_back(Input::Key(0x28));
    m.tick(&clock).unwrap();
    assert_eq!(frame(&m), 255);
    assert!(m.pages[0].layer.focus.get().is_some());
    m.pages[0]
        .layer
        .events
        .borrow_mut()
        .extend([Input::Key(13), Input::Key(13)]);
    m.tick(&clock).unwrap();
    assert_eq!(m.take(), Some(Outcome::Chosen(1)));
    assert!(!m.visible() && !m.done() && m.pages[0].layer.closing.get());
    clock.tick(Duration::from_millis(240));
    m.tick(&clock).unwrap();
    assert!(m.done() && m.take().is_none());
    drop(m);
    released();
}
#[test]
fn ledger_menu_english_fallback() {
    let catalog = crate::stage::catalog("en");
    for power in ["sleep", "hibernate", "shut_down", ""] {
        for enabled in [true, false] {
            let mut status = decode(r#"{"waiting":1,"running":2}"#);
            set(&mut status, "enabled", enabled);
            set(
                &mut status,
                "power_armed",
                crate::wire::object([("action", power.into())]),
            );
            let labels = |words: &Value| {
                menu::items(&status, words, 0., true, true)
                    .into_iter()
                    .skip(1)
                    .collect::<Vec<_>>()
            };
            assert_eq!(labels(&Value::Null), labels(&catalog));
        }
    }
}

#[test]
fn tray_keys_wrap_skip_rules_and_choose_only_the_highlighted_command() {
    let rows = decode(
        r#"[{"text":"Status","enabled":false,"id":0},null,{"text":"Open","enabled":true,"id":1},{"text":"Stop","enabled":true,"id":3}]"#,
    );
    let clock = Clock::new(Motion::Nothing);
    let plan = menu::layout(list(&rows), 1., "en", &Font, None);
    let mut m = menu::control(list(&rows), "Title", &Font, 1.);
    m.show(&clock, false);
    assert!(!matches!(
        route(&mut m, &plan, &clock, Input::Key(13)),
        Reply::Run(_)
    ));
    for (key, index) in [(0x28, 2), (0x26, 3), (0x28, 2), (0x23, 3), (0x24, 2)] {
        route(&mut m, &plan, &clock, Input::Key(key));
        assert_eq!(m.current(), Some(index), "{key}");
    }
    assert_eq!(
        route(&mut m, &plan, &clock, Input::Key(13)),
        Reply::Run(Action::Command(1))
    );
    assert_eq!(route(&mut m, &plan, &clock, Input::Key(13)), Reply::Pass);
    assert_eq!(
        menu::action(1, false, &Value::Null),
        Some(Wire::Dashboard {
            page: Value::Null,
            row: Value::Null
        })
    );
    assert_eq!(menu::action(3, false, &Value::Null), Some(Wire::Stop));
}

// Use the same menu, layout and accessibility requests as the layered window.
// Stage records the presentation without creating a desktop window.
#[test]
fn layered_menu_presents_each_theme_and_runs_one_accessible_choice() {
    use car_platform::ui::access::Request;
    for (scale, theme, contrast) in [
        (1., "light", false),
        (1.5, "dark", false),
        (2., "light", true),
    ] {
        let mut icon = crate::stage::icon();
        crate::stage::CONTRAST.set(contrast);
        set(&mut icon.content.settings, "theme", theme);
        let clock = Clock::new(Motion::Nothing);
        let items = vec![decode(r#"{"text":"Open","enabled":true,"id":1}"#)];
        let mut menu =
            MenuWindow::open(items.clone(), &icon.content, (900, 670), false, &clock).unwrap();
        menu.pages[0] = menu
            .shared
            .make(
                items,
                [900, 670, 900, 670],
                Some(scale),
                false,
                false,
                &clock,
            )
            .unwrap();
        let page = &menu.pages[0];
        assert_eq!(page.plan.scale, scale);
        assert!(page.picture.is_some());
        assert_eq!(page.layer.frames.borrow().last().unwrap().1, 255);
        let key = {
            let nodes = page.layer.nodes.borrow();
            assert_eq!(nodes[0].said.role, Role::Menu);
            assert_eq!(nodes[1].said.role, Role::MenuItem);
            assert_eq!(nodes[1].said.name, "Open");
            assert!(nodes[1].said.press.is_some());
            nodes[1].key
        };
        page.layer.requests.borrow_mut().push(Request {
            key,
            act: Act::Press,
        });
        menu.tick(&clock).unwrap();
        assert_eq!(menu.take(), Some(Outcome::Chosen(1)));
        assert!(!menu.visible() && menu.done());
        crate::stage::CONTRAST.set(false);
    }
}

#[test]
fn row_submenus_keep_depth_first_commands_and_keyboard_direction() {
    let raw = decode(
        r#"[{"text":"No","enabled":false,"action":["no"]},null,{"text":"More","enabled":true,"items":[{"text":"First","enabled":true,"action":["first"]},{"text":"Last","enabled":true,"checked":true,"action":["last"]}]},{"text":"End","enabled":true,"action":["end"]}]"#,
    );
    let mut actions = vec![];
    let rows = menu::numbered(list(&raw), &mut actions);
    assert_eq!(
        Value::Array(actions),
        decode(r#"[null,["first"],["last"],["end"]]"#)
    );
    let plain = native(&rows);
    assert!(!plain[0].enabled && plain[1].rule && plain[2].children[1].checked);
    assert_eq!(plain[2].children[0].command, 2);
    assert_eq!(plain[2].children[1].command, 3);
    assert_eq!(plain[3].command, 4);
    let clock = Clock::new(Motion::Nothing);
    for (locale, forward, back) in [("en", 39, 37), ("ar", 37, 39)] {
        let mut icon = crate::stage::icon();
        icon.content.locale = locale.into();
        let mut m =
            MenuWindow::open(rows.clone(), &icon.content, (800, 600), true, &clock).unwrap();
        for key in [40, back] {
            m.input(&clock, 0, Input::Key(key)).unwrap();
        }
        assert_eq!(m.pages.len(), 1);
        assert_eq!(m.pages[0].menu.current(), Some(2));
        for close in [back, 27] {
            m.input(&clock, 0, Input::Key(forward)).unwrap();
            assert_eq!(m.pages.len(), 2);
            assert_eq!(m.pages[1].menu.current(), Some(0));
            for (key, index) in [(35, 1), (36, 0)] {
                m.input(&clock, 0, Input::Key(key)).unwrap();
                assert_eq!(m.pages[1].menu.current(), Some(index));
            }
            m.input(&clock, 0, Input::Key(close)).unwrap();
            assert_eq!(m.pages.len(), 1);
            assert!(m.visible());
        }
        m.input(&clock, 0, Input::Key(13)).unwrap();
        assert_eq!(m.pages.len(), 2);
        m.input(&clock, 0, Input::Letter('l')).unwrap();
        assert_eq!(m.take(), Some(Outcome::Chosen(3)));
        assert_eq!(m.pages.len(), 1);
    }
}

#[test]
fn popup_letter_and_power_labels_reach_the_same_commands_in_every_locale() {
    for &locale in car_words::l10n::LOCALES {
        let words = crate::stage::catalog(locale);
        for armed in ["sleep", "hibernate", "shut_down"] {
            let mut snapshot = decode(r#"{"enabled":true,"waiting":2}"#);
            set(&mut snapshot, "power_armed", armed);
            let rows = menu::items(&snapshot, &words, 0., true, true);
            let fallback = native(&rows);
            let index = fallback.iter().position(|e| e.command == 6).unwrap();
            let label = text(&words, "menu.open_popup");
            assert!(!label.is_empty());
            assert_eq!(fallback[index].title, label);
            assert_eq!(text(&rows[index], "text"), label);
            let power = text(&words, &format!("menu.power_off.{armed}"));
            assert!(!power.is_empty());
            assert_eq!(
                fallback.iter().find(|e| e.command == 5).unwrap().title,
                power
            );
            let clock = Clock::new(Motion::Nothing);
            let mut m = menu::control(&rows, "Title", &Font, 1.);
            m.show(&clock, false);
            let letter = label.trim_start().chars().next().unwrap();
            assert!(
                (0..rows.len()).any(|_| match m.mnemonic(&clock, letter) {
                    Reply::Run(Action::Command(6)) => true,
                    Reply::Changed => m.current() == Some(index),
                    _ => false,
                }),
                "{locale}"
            );
        }
    }
}
