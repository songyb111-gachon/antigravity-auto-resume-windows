//! W1c, the menus, the combo and the list ([`super::w1c`] holds the rest and the helpers).

use car_platform::ui::{
    Colour, Drawing, Pixels, Rect,
    dpi::Dpi,
    painter::{Bitmap, Ground},
    screen::{Monitor, Screens},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion, PRESS, TRANSITION},
    combo::{Combo, Command, DropList, Event as ComboEvent},
    controls::{Control, Input, Key, Where},
    layout::{Flow, Measuring},
    list::{Column, List, Row},
    menu::{Action as MenuAction, Item, Menu, Metrics, Reply as MenuReply},
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme, Token},
    tree::{Paint, Widget},
};

use super::w1c::{CanvasBox, count_colour, px_at, render_on};

#[test]
fn menu_renders_card_ground_hot_pill_and_padded_items_in_light_and_dark_at_two_scales() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let metrics = Metrics {
        line: 18.0,
        separator: 9.0,
        check: 20.0,
        arrow: 16.0,
        shortcut: 40.0,
    };

    for appearance in [Appearance::Light, Appearance::Dark] {
        for scale in [1.0_f32, 2.0_f32] {
            let theme = Theme::new(appearance, Design::Soft, None);
            let skin = Skin::new(&drawing, theme.clone());
            let clock = Clock::new(Motion::Nothing);
            let mut menu = Menu::new(
                "Actions",
                vec![
                    Item::new("&Retry now", Some(MenuAction::Command(1))),
                    Item::rule(),
                    Item::new("&Cancel", Some(MenuAction::Command(2))),
                ],
                metrics,
            );
            menu.show(&clock, true); // highlights first item

            let m = Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            };
            setter.set_scale(scale);
            let w_dips = menu.widths(&m).ideal.ceil();
            let h_dips = menu.height(&m, w_dips).ceil();
            let w_px = (w_dips * scale).ceil() as u32;
            let h_px = (h_dips * scale).ceil() as u32;
            let mut bmp = Bitmap::new(&drawing, w_px, h_px, scale, Ground::Clear).unwrap();
            bmp.draw(|painter| {
                painter.clear(Colour::default());
                let with = Paint {
                    painter,
                    skin: &skin,
                    setter: &setter,
                    clock: &clock,
                    flow: Flow::LeftToRight,
                    text: TextSize::default(),
                    ground: Colour::default(),
                };
                menu.paint(&with, Rect::new(0.0, 0.0, w_dips, h_dips));
            })
            .unwrap();
            let px = bmp.pixels().unwrap();

            // Outer corner (0,0) is rounded (not filled with solid Card alpha=255); interior has Card & Raised hot pill.
            assert!(
                px[3] < 255,
                "{appearance:?} {scale}: outer corner must not be square opaque card (alpha={})",
                px[3]
            );
            assert!(
                count_colour(&px, theme.colour(Token::Card)) > 20,
                "{appearance:?} {scale}: missing Card fill"
            );
            assert!(
                count_colour(&px, theme.colour(Token::Raised)) > 20,
                "{appearance:?} {scale}: missing Raised hot pill"
            );
        }
    }
}

#[test]
fn menu_fade_and_rise_respect_motion_policy() {
    let metrics = Metrics {
        line: 18.0,
        separator: 9.0,
        check: 20.0,
        arrow: 16.0,
        shortcut: 0.0,
    };
    let make = || {
        Menu::new(
            "Actions",
            vec![Item::new("&Open", Some(MenuAction::Command(1)))],
            metrics,
        )
    };

    // Motion::All fades from 0 -> 255 and rises from >0 -> 0 over TRANSITION.
    let clock = Clock::new(Motion::All);
    let mut m = make();
    m.show(&clock, false);
    let (a0, y0) = m.frame(&clock, 1.0);
    assert_eq!(a0, 0);
    assert!(y0 > 0);
    clock.tick(TRANSITION / 2);
    let (amid, ymid) = m.frame(&clock, 1.0);
    assert!(amid > 0 && amid < 255);
    assert!(ymid < y0);
    clock.tick(TRANSITION);
    assert_eq!(m.frame(&clock, 1.0), (255, 0));

    // Close fades back to 0 in PRESS.
    assert_eq!(m.close(&clock), MenuReply::Close);
    clock.tick(TRANSITION + PRESS);
    assert_eq!(m.frame(&clock, 1.0).0, 0);

    // Motion::Nothing jumps directly to (255, 0) on open and (0, 0) on close.
    let still = Clock::new(Motion::Nothing);
    let mut m_still = make();
    m_still.show(&still, false);
    assert_eq!(m_still.frame(&still, 1.0), (255, 0));
    assert_eq!(m_still.close(&still), MenuReply::Close);
    assert_eq!(m_still.frame(&still, 1.0), (0, 0));
}

#[test]
fn combo_keyboard_navigation_placement_and_list_horizontal_scrollbar() {
    let clock = Clock::new(Motion::Nothing);
    let screens = Screens(vec![Monitor {
        whole: Pixels::new(0, 0, 1280, 720),
        work: Pixels::new(0, 0, 1280, 680),
        dpi: Dpi::new(96),
        first: true,
    }]);

    // 1. Placement flips above near the bottom edge and scrolls when cramped.
    let below = DropList::place(
        &screens,
        Pixels::new(100, 100, 180, 32),
        Flow::LeftToRight,
        12,
        8,
        18.0,
        150.0,
    )
    .unwrap();
    assert!(!below.above);
    assert_eq!(below.rows, 8);
    assert!(below.track.w > 0.0);

    let above = DropList::place(
        &screens,
        Pixels::new(100, 620, 180, 32),
        Flow::LeftToRight,
        12,
        8,
        18.0,
        150.0,
    )
    .unwrap();
    assert!(above.above);
    assert!(above.card.y + above.card.h < 620);

    // 2. Keyboard navigation: Home, End, PageDown/PageUp, Alt+Up/Tab commit vs Escape cancel.
    let items: Vec<String> = (0..10).map(|i| format!("Option {i}")).collect();
    let mut combo = Combo::new("Choice", items, Some(2));
    combo.expand(&clock, true);
    combo.arrange(below);
    let at = Where {
        rect: Rect::new(0.0, 0.0, 180.0, 32.0),
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    combo.handle(at, Input::KeyDown(Key::End));
    assert_eq!(combo.highlight(), 9);
    combo.handle(at, Input::KeyDown(Key::Home));
    assert_eq!(combo.highlight(), 0);
    combo.command(&clock, Command::Page(true));
    assert!(combo.highlight() > 0);
    // Escape cancels without changing selection (still 2).
    assert_eq!(
        combo.handle(at, Input::KeyDown(Key::Escape)).event,
        Some(ComboEvent::Closed)
    );
    assert_eq!(combo.selected(), Some(2));

    // Reopen, move to End, Tab commits the highlighted item.
    combo.expand(&clock, true);
    combo.arrange(below);
    combo.handle(at, Input::KeyDown(Key::End));
    assert_eq!(
        combo.command(&clock, Command::Tab),
        Some(ComboEvent::Picked(9))
    );
    assert_eq!(combo.selected(), Some(9));

    // Reopen, move to Home, Alt+Arrow commits the highlighted item.
    combo.expand(&clock, true);
    combo.arrange(below);
    combo.handle(at, Input::KeyDown(Key::Home));
    assert_eq!(
        combo.command(&clock, Command::AltArrow),
        Some(ComboEvent::Picked(0))
    );
    assert_eq!(combo.selected(), Some(0));

    // 3. List shows no horizontal scrollbar when columns fit, and shows one when columns exceed width.
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Dark, Design::Soft, None);
    let area = Rect::new(0.0, 0.0, 240.0, 110.0);
    let list_at = Where {
        rect: area,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };

    let mut narrow = List::new(
        "Narrow",
        vec![
            Column::new("A", 1, 50.0, 100.0),
            Column::new("B", 1, 50.0, 100.0),
        ],
        28.0,
        18.0,
    );
    narrow.replace(list_at, vec![Row::new("1", vec!["x".into(), "y".into()])]);
    let px_fit = render_on(
        &drawing,
        &theme,
        &setter,
        &clock,
        CanvasBox {
            flow: Flow::LeftToRight,
            size: (240, 110),
            rect: area,
        },
        &narrow,
    );

    let mut wide = List::new(
        "Wide",
        (0..7)
            .map(|i| Column::new(format!("C{i}"), 1, 70.0, 90.0))
            .collect(),
        28.0,
        18.0,
    );
    wide.replace(
        list_at,
        vec![Row::new("1", (0..7).map(|i| format!("v{i}")).collect())],
    );
    let px_wide = render_on(
        &drawing,
        &theme,
        &setter,
        &clock,
        CanvasBox {
            flow: Flow::LeftToRight,
            size: (240, 110),
            rect: area,
        },
        &wide,
    );

    // Bottom 12px band stays pure background when columns fit, but contains scrollbar pill pixels when wide.
    let bottom_diff = (98..110usize)
        .flat_map(|y| (0..240usize).map(move |x| (x, y)))
        .filter(|&(x, y)| px_at(&px_fit, 240, x, y) != px_at(&px_wide, 240, x, y))
        .count();
    assert!(
        bottom_diff > 40,
        "wide columns must paint a horizontal scrollbar pill in the bottom band (diff={bottom_diff})"
    );
}

#[test]
fn list_drops_switch_state_when_row_disappears_on_replace() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let clock = Clock::new(Motion::All);
    let area = Rect::new(0.0, 0.0, 320.0, 140.0);
    let at = Where {
        rect: area,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    let make_cols = || {
        let mut sw = Column::new("Auto", 1, 60.0, 100.0);
        sw.switch = true;
        vec![Column::new("Name", 1, 80.0, 180.0), sw]
    };

    let anchor = Row::new("anchor", vec!["Anchor".into(), String::new()]);
    let mut list = List::new("Tasks", make_cols(), 28.0, 18.0);
    let mut row = Row::new("k1", vec!["Session 1".into(), String::new()]);
    row.switch = Some(true);
    list.replace(at, vec![anchor.clone(), row.clone()]);

    // Remove "k1" on replace (keeping "anchor" selected), then re-add "k1" with switch=false.
    list.replace(at, vec![anchor.clone()]);
    row.switch = Some(false);
    list.replace(at, vec![anchor.clone(), row.clone()]);

    // Because "k1" was forgotten when it disappeared, its switch starts fresh at rest (off)
    // with no lingering glide from its old on=true state.
    let readded_px = render_on(
        &drawing,
        &theme,
        &setter,
        &clock,
        CanvasBox {
            flow: Flow::LeftToRight,
            size: (320, 140),
            rect: area,
        },
        &list,
    );
    assert_eq!(clock.take_pace(), car_ui::clock::Pace::Still);

    let mut fresh = List::new("Tasks", make_cols(), 28.0, 18.0);
    let fresh_clock = Clock::new(Motion::Nothing);
    let fresh_at = Where {
        rect: area,
        flow: Flow::LeftToRight,
        clock: &fresh_clock,
        scale: 1.0,
    };
    fresh.replace(fresh_at, vec![anchor, row]);
    let fresh_px = render_on(
        &drawing,
        &theme,
        &setter,
        &fresh_clock,
        CanvasBox {
            flow: Flow::LeftToRight,
            size: (320, 140),
            rect: area,
        },
        &fresh,
    );
    assert!(
        readded_px == fresh_px,
        "re-added row kept stale switch pixels instead of starting fresh at rest"
    );
}
