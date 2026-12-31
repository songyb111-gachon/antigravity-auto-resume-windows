use super::*;
use crate::{clock::Motion, controls::Where};
fn menu(items: Vec<Item>) -> Menu {
    Menu::new(
        "Menu",
        items,
        Metrics {
            line: 16.,
            check: 16.,
            separator: 6.,
            arrow: 12.,
            shortcut: 55.,
        },
    )
}
#[test]
fn children_mnemonics_and_closing() {
    let clock = Clock::new(Motion::All);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 100., 100.),
        flow: Flow::RightToLeft,
        scale: 1.,
    };
    let mut off = Item::new("&Disabled", Some(Action::Command(1)));
    off.enabled = false;
    let mut sub = Item::new("&More", None);
    sub.children
        .push(Item::new("Item", Some(Action::Command(2))));
    let mut m = menu(vec![
        off,
        Item::rule(),
        sub,
        Item::new("A && &B", Some(Action::Command(3))),
    ]);
    // SoftMenu.cs:260-262,429-444,479. First top is 4+1 and text gets 4 per side.
    assert_eq!(
        m.rows(at.rect, 1.).next().unwrap(),
        Rect::new(4., 5., 92., 24.)
    );
    m.show(&clock, true);
    assert_eq!(m.current(), Some(2));
    assert_eq!(m.frame(&clock, 1.5), (0, 6));
    assert_eq!(m.handle(at, Input::KeyDown(Key::Left)), Reply::Child(2));
    m.child_closed();
    assert_eq!(m.mnemonic(&clock, 'd'), Reply::Pass);
    assert_eq!(m.mnemonic(&clock, 'b'), Reply::Run(Action::Command(3)));
    assert_eq!(m.mnemonic(&clock, 'b'), Reply::Pass);
    for input in [
        Input::Blur,
        Input::Down(Point::new(-1., 1.)),
        Input::KeyDown(Key::Escape),
    ] {
        m.show(&clock, false);
        assert_eq!(m.handle(at, input), Reply::Close)
    }
}
#[test]
fn editors_entries_keep_their_own_actions_rules_and_shortcuts() {
    let entries = std::array::from_fn(|i| edit::Entry {
        label: "&Copy".into(),
        shortcut: "Ctrl+C".into(),
        enabled: i == 2,
        rule_before: i == 1 || i == 5,
        action: edit::Action::Copy,
    });
    let clock = Clock::new(Motion::Nothing);
    let mut m = menu(editor(entries));
    m.show(&clock, true);
    assert_eq!(m.items().len(), 8);
    assert_eq!(m.items()[3].shortcut, "Ctrl+C");
    assert_eq!(
        m.mnemonic(&clock, 'C'),
        Reply::Run(Action::Edit(edit::Action::Copy))
    )
}

#[test]
fn tray_letters_release_and_dwell() {
    // MenuPlan.cs:259-284, MenuWindow.cs:325-345,564-601,643-694.
    let clock = Clock::new(Motion::All);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 160., 120.),
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let open = Item::new(" Open", Some(Action::Command(1)));
    let mut sub = Item::new("Other", None);
    sub.children.push(open.clone());
    let mut m = Menu::tray("Tray", vec![open, sub], 16.);
    m.show(&clock, false);
    for i in [0, 1, 0] {
        assert_eq!(m.mnemonic(&clock, 'o'), Reply::Changed);
        assert_eq!(m.current(), Some(i))
    }
    assert_eq!(m.handle(at, Input::KeyDown(Key::Space)), Reply::Pass);
    let p = m.rows(at.rect, 1.).nth(1).unwrap().centre();
    m.handle(at, Input::Move(p));
    clock.tick(Duration::from_millis(399));
    assert_eq!(m.rested(&clock), Reply::Pass);
    clock.tick(Duration::from_millis(400));
    assert_eq!(m.rested(&clock), Reply::Child(1));
    for right in [true, false] {
        m.show(&clock, false);
        assert_eq!(
            m.button(at, Point::new(20., 10.), right, false),
            Reply::Run(Action::Command(1))
        );
    }
    for key in [Dismiss::Alt, Dismiss::F10] {
        m.show(&clock, false);
        assert_eq!(m.dismiss(&clock, key), Reply::Close)
    }
}
#[test]
fn two_menu_geometries() {
    // SoftMenu.cs:220-262,302-340,523-576. MenuPlan.cs:17-20,60-119,181-197.
    let a = Pixels::new(0, 0, 500, 500);
    let anchor = Pixels::new(100, 100, 100, 24);
    let m = Menu::tray("Tray", vec![Item::rule(), Item::new("One", None)], 16.);
    assert_eq!(m.tray_width(48., 500., 10., 1.), 160.);
    assert_eq!(m.tray_width(480., 300., 10., 1.), 280.);
    assert_eq!(m.metrics.check, 24.);
    assert_eq!(m.metrics.arrow, 16.);
    assert_eq!(
        m.dot(Rect::new(4., 5., 24., 24.), 1.),
        Rect::new(13., 14., 6., 6.)
    );
    assert_eq!(
        m.beside(a, anchor, (160, 80), Flow::LeftToRight, 1.),
        Pixels::new(200, 86, 160, 80)
    );
    assert!(!m.uses_native(true));
    let soft = menu(vec![Item::new("One", None)]);
    assert!(soft.uses_native(true));
    assert_eq!(
        soft.dot(Rect::new(8., 7., 16., 16.), 1.),
        Rect::new(12., 11., 8., 8.)
    );
    assert_eq!(
        soft.beside(a, anchor, (160, 80), Flow::LeftToRight, 1.),
        Pixels::new(202, 95, 160, 80)
    );
    let low = Pixels::new(100, 470, 100, 24);
    assert_eq!(soft.beside(a, low, (160, 80), Flow::LeftToRight, 1.).y, 419);
}

#[test]
fn ledger_tray_has_only_its_fill_and_hairline() {
    use crate::{
        paint::Skin,
        theme::{Appearance, Design, TextSize, Theme},
    };
    use car_platform::ui::{
        Colour, Drawing,
        painter::{Bitmap, Ground},
        text::{Reading, Typesetter},
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    for appearance in [Appearance::Dark, Appearance::Light] {
        let skin = Skin::new(&drawing, Theme::new(appearance, Design::Soft, None));
        let mut image = Bitmap::new(&drawing, 180, 140, 1., Ground::Clear).unwrap();
        let rect = Rect::new(40., 40., 100., 60.);
        let mut render = |menu: Option<Menu>| {
            image
                .draw(|p| {
                    p.clear(Colour::default());
                    if let Some(menu) = menu {
                        menu.paint(
                            &Paint {
                                painter: p,
                                skin: &skin,
                                setter: &setter,
                                clock: &clock,
                                flow: Flow::LeftToRight,
                                text: TextSize::default(),
                                ground: skin.colour(Token::Canvas),
                            },
                            rect,
                        );
                    } else {
                        skin.fill(p, rect, Corner::Card, skin.colour(Token::Card));
                        skin.edge(p, rect, Corner::Card, skin.colour(Token::Line), 1.);
                    }
                })
                .unwrap();
            image.pixels().unwrap()
        };
        let expected = render(None);
        let tray = render(Some(Menu::tray("", vec![], 16.)));
        let row = render(Some(menu(vec![])));
        assert!(row != expected);
        assert_eq!(
            tray.iter().zip(&expected).filter(|(a, b)| a != b).count(),
            0
        );
    }
}

#[test]
fn ledger_open_close_reverse_and_reduced() {
    for tray in [false, true] {
        let items = vec![Item::new("A", Some(Action::Command(1)))];
        let mut m = if tray {
            Menu::tray("", items, 16.)
        } else {
            menu(items)
        };
        let c = Clock::new(Motion::All);
        m.show(&c, false);
        let mut previous = (0, 6);
        for t in 0..=160 {
            c.tick(Duration::from_millis(t));
            let frame = m.frame(&c, 1.5);
            if t == 0 {
                assert_eq!(frame, (0, 6))
            }
            assert!(frame.0 >= previous.0 && frame.1 <= previous.1);
            if t == 80 {
                assert!(frame.0 > 0 && frame.0 < 255)
            }
            previous = frame;
        }
        assert_eq!(previous, (255, 0));
        m.close(&c);
        for t in 161..=240 {
            c.tick(Duration::from_millis(t));
            assert_eq!(m.choose(&c, 0), Reply::Pass);
            let frame = m.frame(&c, 1.5);
            assert!(frame.0 <= previous.0 && frame.1 == 0);
            if t == 200 {
                assert!(frame.0 > 0 && frame.0 < 255)
            }
            previous = frame;
        }
        assert_eq!(previous, (0, 0));
        m.show(&c, true);
        c.tick(Duration::from_millis(300));
        m.close(&c);
        c.tick(Duration::from_millis(310));
        m.show(&c, false);
        assert_eq!(m.frame(&c, 1.5), (0, 6));
        c.set_motion(Motion::Nothing);
        m.show(&c, false);
        assert_eq!(m.frame(&c, 1.5), (255, 0));
        m.close(&c);
        assert_eq!(m.frame(&c, 1.5), (0, 0));
        assert_eq!(m.uses_native(true), !tray);
    }
}
