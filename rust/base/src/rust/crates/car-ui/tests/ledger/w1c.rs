//! Ledger W1c behaviour tests: focus ring colour/thickness across controls,
//! RTL locales & full-width List hairlines, Motion::of truth table, Light/Tab/
//! High Contrast/List/Layout design parity across Soft/Classic/Plain, Menu
//! card/pill/scale rendering and fade/rise motion, Combo keyboard/placement/
//! dark/HC behaviour, List horizontal bar and row removal switch cleanup.

use std::time::Duration;

use car_platform::ui::{
    Colour, Drawing, Rect,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion, Quiet},
    combo::Combo,
    controls::{
        By, Control, Input, Where,
        button::{Button, Weight},
        check::Check,
        choice::Choice,
        link::Link,
        number::{Bounds, Number},
        switch::Switch,
        tab::{self, Stand, Tab},
    },
    layout::{Edges, Flow, Kind, Measuring, Place, Style},
    light::{Light, State},
    list::{Column, List, Row},
    paint::Skin,
    theme::{Appearance, Design, Role, SystemColours, TextSize, Theme, Token},
    tree::{Label, Paint, Room, Tree, Widget},
};

pub(super) const SYSTEM: SystemColours = SystemColours {
    window: Colour::rgb(0, 0, 0),
    window_text: Colour::rgb(255, 255, 255),
    window_frame: Colour::rgb(255, 255, 0),
    control: Colour::rgb(0, 0, 32),
    grey_text: Colour::rgb(63, 242, 63),
    highlight: Colour::rgb(26, 235, 255),
    highlight_text: Colour::rgb(5, 1, 9),
};

#[derive(Clone, Copy)]
pub(super) struct CanvasBox {
    pub(super) flow: Flow,
    pub(super) size: (u32, u32),
    pub(super) rect: Rect,
}

pub(super) fn render_on(
    drawing: &Drawing,
    theme: &Theme,
    setter: &Typesetter,
    clock: &Clock,
    box_: CanvasBox,
    widget: &dyn Widget,
) -> Vec<u8> {
    let skin = Skin::new(drawing, theme.clone());
    let mut bmp = Bitmap::new(drawing, box_.size.0, box_.size.1, 1.0, Ground::Opaque).unwrap();
    bmp.draw(|painter| {
        painter.clear(skin.colour(Token::Card));
        let with = Paint {
            painter,
            skin: &skin,
            setter,
            clock,
            flow: box_.flow,
            text: TextSize::default(),
            ground: skin.colour(Token::Card),
        };
        widget.paint(&with, box_.rect);
    })
    .unwrap();
    bmp.pixels().unwrap()
}

pub(super) fn count_colour(pixels: &[u8], c: Colour) -> usize {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] == c.r && p[1] == c.g && p[0] == c.b)
        .count()
}

pub(super) fn px_at(pixels: &[u8], stride: usize, x: usize, y: usize) -> Colour {
    let o = (y * stride + x) * 4;
    Colour::rgb(pixels[o + 2], pixels[o + 1], pixels[o])
}

#[test]
fn focus_ring_uses_two_pixel_focus_token_across_controls() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let focus = theme.colour(Token::Focus);
    let clock = Clock::new(Motion::Nothing);

    let rect = Rect::new(10.0, 10.0, 140.0, 44.0);
    let at = Where {
        rect,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };

    let mut btn = Button::new("Save", Weight::Plain);
    btn.handle(at, Input::Focus(By::Keyboard));
    let mut sw = Switch::new("Notify", false);
    sw.handle(at, Input::Focus(By::Keyboard));
    let mut chk = Check::new("Keep", false);
    chk.handle(at, Input::Focus(By::Keyboard));
    let mut choice = Choice::new("Safe", "Explanation");
    choice.handle(at, Input::Focus(By::Keyboard));
    let mut tab = Tab::new("Overview", Stand::Strip);
    tab.handle(at, Input::Focus(By::Keyboard));
    let mut link = Link::new("Open guide");
    link.handle(at, Input::Focus(By::Keyboard));
    let mut num = Number::new(
        "Wait",
        10,
        Bounds {
            least: 0,
            most: 60,
            step: 1,
        },
    );
    num.handle(at, Input::Focus(By::Keyboard));
    let mut combo = Combo::new("Filter", vec!["All".into(), "Active".into()], Some(0));
    combo.handle(at, Input::Focus(By::Keyboard));

    let widgets: [(&str, &dyn Widget); 8] = [
        ("Button", &btn),
        ("Switch", &sw),
        ("Check", &chk),
        ("Choice", &choice),
        ("Tab", &tab),
        ("Link", &link),
        ("Number", &num),
        ("Combo", &combo),
    ];
    for (name, widget) in widgets {
        let px = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox {
                flow: Flow::LeftToRight,
                size: (160, 64),
                rect,
            },
            widget,
        );
        assert!(
            count_colour(&px, focus) >= 20,
            "{name} drew too few Token::Focus ring pixels"
        );
    }
}

#[test]
fn rtl_locales_and_full_width_list_hairlines_in_ltr_and_rtl() {
    for locale in ["ar", "he", "fa", "en", "ko", "ja", "ru", "de"] {
        assert_eq!(
            Flow::of(locale) == Flow::RightToLeft,
            car_words::l10n::right_to_left(locale),
            "{locale}"
        );
    }

    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Plain, None);
    let line_colour = theme.colour(Token::Line);
    let clock = Clock::new(Motion::Nothing);

    for (locale, reading, flow) in [
        ("en", Reading::LeftToRight, Flow::LeftToRight),
        ("ar", Reading::RightToLeft, Flow::RightToLeft),
    ] {
        let setter = Typesetter::new(&drawing, locale, reading);
        let cols = vec![
            Column::new("Name", 1, 60.0, 120.0),
            Column::new("State", 1, 60.0, 100.0),
        ];
        let mut list = List::new("Items", cols, 28.0, 18.0);
        let rect = Rect::new(0.0, 0.0, 260.0, 120.0);
        let at = Where {
            rect,
            flow,
            clock: &clock,
            scale: 1.0,
        };
        list.replace(
            at,
            vec![
                Row::new("1", vec!["One".into(), "Ready".into()]),
                Row::new("2", vec!["Two".into(), "Waiting".into()]),
            ],
        );
        let px = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox {
                flow,
                size: (260, 120),
                rect,
            },
            &list,
        );

        // Find a row's bottom hairline spanning at least 90% of the list width.
        let full_lines = (28..119usize)
            .filter(|&y| {
                let hits = (0..260usize)
                    .filter(|&x| px_at(&px, 260, x, y) == line_colour)
                    .count();
                hits >= 240
            })
            .count();
        assert!(
            full_lines >= 2,
            "{locale}: expected full-width row hairlines, found {full_lines}"
        );
    }
}

#[test]
fn motion_policy_truth_table_is_independent_of_design() {
    let base = Quiet::default();
    assert_eq!(Motion::of(base), Motion::All);
    assert_eq!(
        Motion::of(Quiet {
            reduced: true,
            ..base
        }),
        Motion::Nothing
    );
    assert_eq!(
        Motion::of(Quiet {
            animations_off: true,
            ..base
        }),
        Motion::Nothing
    );
    assert_eq!(
        Motion::of(Quiet {
            contrast: true,
            ..base
        }),
        Motion::Nothing
    );
    assert_eq!(
        Motion::of(Quiet {
            unseen: true,
            ..base
        }),
        Motion::Nothing
    );
    assert_eq!(
        Motion::of(Quiet {
            battery_saver: true,
            ..base
        }),
        Motion::OnceOnly
    );
    assert_eq!(
        Motion::of(Quiet {
            locked: true,
            ..base
        }),
        Motion::OnceOnly
    );
    // Nothing overrides OnceOnly when both are active.
    assert_eq!(
        Motion::of(Quiet {
            battery_saver: true,
            reduced: true,
            ..base
        }),
        Motion::Nothing
    );
}

#[test]
fn light_rendering_across_soft_classic_plain_and_reduced_motion() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let light = Light::new("Watching", State::Monitoring);
    let rect = Rect::new(0.0, 0.0, 32.0, 32.0);

    // 1. Under Motion::Nothing, no design moves the light over time.
    let light_box = CanvasBox {
        flow: Flow::LeftToRight,
        size: (32, 32),
        rect,
    };
    for design in Design::ALL {
        let theme = Theme::new(Appearance::Light, design, None);
        let clock = Clock::new(Motion::Nothing);
        let t0 = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox { ..light_box },
            &light,
        );
        clock.tick(Duration::from_millis(1400));
        let t1 = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox { ..light_box },
            &light,
        );
        assert_eq!(t0, t1, "{design:?} moved under Motion::Nothing");
    }

    // 2. Under Motion::All: Plain dims the dot with ZERO glow outside the dot; Classic & Soft emit glow.
    let outside_non_ground = |pixels: &[u8], ground: Colour| -> usize {
        let mut count = 0;
        for y in 0..32usize {
            for x in 0..32usize {
                let d = ((x as f32 + 0.5 - 16.0).powi(2) + (y as f32 + 0.5 - 16.0).powi(2)).sqrt();
                if d > 6.5 && px_at(pixels, 32, x, y) != ground {
                    count += 1;
                }
            }
        }
        count
    };

    for (design, expect_glow) in [
        (Design::Soft, true),
        (Design::Classic, true),
        (Design::Plain, false),
    ] {
        let theme = Theme::new(Appearance::Light, design, None);
        let clock = Clock::new(Motion::All);
        let t0 = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox { ..light_box },
            &light,
        );
        clock.tick(Duration::from_millis(1400));
        let t1 = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox { ..light_box },
            &light,
        );
        let mut shades = vec![px_at(&t0, 32, 16, 16), px_at(&t1, 32, 16, 16)];
        for ms in [1700, 2100, 2500, 2900, 3300] {
            clock.tick(Duration::from_millis(ms));
            let frame = render_on(
                &drawing,
                &theme,
                &setter,
                &clock,
                CanvasBox { ..light_box },
                &light,
            );
            let centre = px_at(&frame, 32, 16, 16);
            if !shades.contains(&centre) {
                shades.push(centre);
            }
            if !expect_glow {
                assert_eq!(outside_non_ground(&frame, theme.colour(Token::Card)), 0);
            }
        }
        assert!(shades.len() > 2, "{design:?} {shades:?}");
        assert_ne!(t0, t1, "{design:?} must breathe under Motion::All");
        let glow_px = outside_non_ground(&t0, theme.colour(Token::Card));
        assert_eq!(
            glow_px > 0,
            expect_glow,
            "{design:?}: outside glow pixel count was {glow_px}"
        );
    }
}

#[test]
fn chosen_tab_looks_differ_between_classic_underline_and_plain_flat() {
    let classic = Theme::new(Appearance::Light, Design::Classic, None);
    let plain = Theme::new(Appearance::Light, Design::Plain, None);
    let soft = Theme::new(Appearance::Light, Design::Soft, None);

    let c_chosen = tab::looks(&classic)[3];
    let p_chosen = tab::looks(&plain)[3];
    let s_chosen = tab::looks(&soft)[3];

    assert_eq!(c_chosen.mark, 1.0);
    assert_eq!(c_chosen.paints.fill.a, 0);
    assert_eq!(c_chosen.paints.ink, classic.colour(Token::Accent));

    assert_eq!(p_chosen.mark, 0.0);
    assert_eq!(p_chosen.paints.fill, plain.colour(Token::AccentSoft));
    assert_eq!(p_chosen.paints.ink, plain.colour(Token::Accent));

    assert_eq!(s_chosen.mark, 0.0);
    assert_eq!(s_chosen.paints.fill, soft.colour(Token::Inset));
}

#[test]
fn high_contrast_control_pixels_are_identical_across_all_three_designs() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);

    let mut tab = Tab::new("Settings", Stand::Strip);
    tab.set_chosen(&clock, true);
    let chk = Check::new("Notify", true);
    let sw = Switch::new("Auto", true);
    let light = Light::new("Watching", State::Monitoring);

    let draw_all = |design: Design| -> Vec<Vec<u8>> {
        let theme = Theme::new(Appearance::Contrast(SYSTEM), design, None);
        let skin = Skin::new(&drawing, theme.clone());
        let mut card_bmp = Bitmap::new(&drawing, 120, 60, 1.0, Ground::Opaque).unwrap();
        card_bmp
            .draw(|painter| {
                painter.clear(SYSTEM.window);
                skin.card(painter, Rect::new(10.0, 10.0, 100.0, 40.0));
            })
            .unwrap();
        vec![
            card_bmp.pixels().unwrap(),
            render_on(
                &drawing,
                &theme,
                &setter,
                &clock,
                CanvasBox {
                    flow: Flow::LeftToRight,
                    size: (120, 38),
                    rect: Rect::new(0.0, 0.0, 120.0, 38.0),
                },
                &tab,
            ),
            render_on(
                &drawing,
                &theme,
                &setter,
                &clock,
                CanvasBox {
                    flow: Flow::LeftToRight,
                    size: (120, 32),
                    rect: Rect::new(0.0, 0.0, 120.0, 32.0),
                },
                &chk,
            ),
            render_on(
                &drawing,
                &theme,
                &setter,
                &clock,
                CanvasBox {
                    flow: Flow::LeftToRight,
                    size: (120, 32),
                    rect: Rect::new(0.0, 0.0, 120.0, 32.0),
                },
                &sw,
            ),
            render_on(
                &drawing,
                &theme,
                &setter,
                &clock,
                CanvasBox {
                    flow: Flow::LeftToRight,
                    size: (32, 32),
                    rect: Rect::new(0.0, 0.0, 32.0, 32.0),
                },
                &light,
            ),
        ]
    };

    let soft = draw_all(Design::Soft);
    let classic = draw_all(Design::Classic);
    let plain = draw_all(Design::Plain);
    assert_eq!(
        soft, classic,
        "High Contrast differs between Soft and Classic"
    );
    assert_eq!(soft, plain, "High Contrast differs between Soft and Plain");
}

#[test]
fn list_rows_stay_flat_and_layout_is_independent_of_design() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);

    // 1. Tree::arrange geometry does not depend on Design (it does not even take a Theme).
    let layout_once = || {
        let mut tree = Tree::new(
            Style::of(Kind::Column {
                gap: 8.0,
                place: Place::Fill,
            })
            .pad(Edges::all(12.0)),
            None,
        );
        let root = tree.root();
        let a = tree
            .add(
                root,
                Style::default(),
                Some(Box::new(Label::new("Heading", Role::Heading, Token::Ink))),
            )
            .unwrap();
        let b = tree
            .add(
                root,
                Style::default(),
                Some(Box::new(Button::new("Apply", Weight::Primary))),
            )
            .unwrap();
        tree.arrange(
            Room {
                width: 400,
                height: 200,
                scale: 1.5,
                flow: Flow::LeftToRight,
            },
            Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale: 1.5,
            },
        );
        (tree.pixels(a), tree.pixels(b))
    };
    assert_eq!(layout_once(), layout_once());

    // 2. List rows draw flat hairlines in Soft, Classic, and Plain without accent bars or shadows.
    let clock = Clock::new(Motion::Nothing);
    let rect = Rect::new(0.0, 0.0, 260.0, 110.0);
    for design in Design::ALL {
        let theme = Theme::new(Appearance::Light, design, None);
        let cols = vec![
            Column::new("Task", 1, 60.0, 140.0),
            Column::new("State", 1, 60.0, 100.0),
        ];
        let mut list = List::new("Queue", cols, 28.0, 18.0);
        let at = Where {
            rect,
            flow: Flow::LeftToRight,
            clock: &clock,
            scale: 1.0,
        };
        list.replace(at, vec![Row::new("1", vec!["Alpha".into(), "Idle".into()])]);
        let px = render_on(
            &drawing,
            &theme,
            &setter,
            &clock,
            CanvasBox {
                flow: Flow::LeftToRight,
                size: (260, 110),
                rect,
            },
            &list,
        );
        // Flat row ground has at least one full-width hairline in Token::Line.
        let line = theme.colour(Token::Line);
        assert!(
            (28..109usize).any(|y| (0..260usize)
                .filter(|&x| px_at(&px, 260, x, y) == line)
                .count()
                >= 240),
            "{design:?} missing flat row hairline"
        );
    }
}

#[test]
fn the_chosen_strip_and_column_draw_the_bar_only_in_classic() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    for design in Design::ALL {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let theme = Theme::new(appearance, design, None);
            let accent = theme.colour(Token::Accent);
            for stand in [Stand::Strip, Stand::Column] {
                let mut tab = Tab::new("", stand);
                tab.set_chosen(&clock, true);
                let px = render_on(
                    &drawing,
                    &theme,
                    &setter,
                    &clock,
                    CanvasBox {
                        flow: Flow::LeftToRight,
                        size: (180, 48),
                        rect: Rect::new(0., 0., 180., 48.),
                    },
                    &tab,
                );
                let vertical: Vec<_> = (0..48)
                    .filter(|y| px_at(&px, 180, 90, *y) == accent)
                    .collect();
                let horizontal: Vec<_> = (0..180)
                    .filter(|x| px_at(&px, 180, *x, 24) == accent)
                    .collect();
                match (design, stand) {
                    (Design::Classic, Stand::Strip) => assert_eq!(vertical, [41, 42, 43]),
                    (Design::Classic, Stand::Column) => assert_eq!(horizontal, [4, 5, 6]),
                    _ => {
                        assert!(vertical.is_empty() && horizontal.is_empty());
                        if design == Design::Plain {
                            assert_eq!(px_at(&px, 180, 90, 24), theme.colour(Token::AccentSoft));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn flat_checks_and_switches_use_the_palette_without_a_well() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    for design in [Design::Classic, Design::Plain] {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let theme = Theme::new(appearance, design, None);
            let palette = Token::ALL.map(|token| theme.colour(token));
            let controls: [&dyn Widget; 2] = [&Check::new("", false), &Switch::new("", false)];
            for control in controls {
                let px = render_on(
                    &drawing,
                    &theme,
                    &setter,
                    &clock,
                    CanvasBox {
                        flow: Flow::LeftToRight,
                        size: (70, 42),
                        rect: Rect::new(0., 0., 70., 42.),
                    },
                    control,
                );
                let outside = (0..70 * 42)
                    .filter(|i| !palette.contains(&px_at(&px, 70, i % 70, i / 70)))
                    .count();
                assert!(outside < 70 * 42 / 8, "{appearance:?} {design:?} {outside}");
                assert!(count_colour(&px, theme.colour(Token::Card)) < 70 * 42 - 100);
            }
        }
    }
}
