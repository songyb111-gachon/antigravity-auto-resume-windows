//! Bodies, rings, wells and bars as pixels, and a window's surface drawn part by part against the same drawn whole.

mod common;

use std::cell::Cell;
use std::time::Duration;

use car_platform::ui::device::{Canvas, Driver, Host};
use car_platform::ui::painter::{Bitmap, Ground, Painter};
use car_platform::ui::text::{Extent, Setting, Style as TextStyle, Weight};
use car_platform::ui::{Colour, DrawError, Drawing, Rect};
use car_ui::clock::{Clock, Motion, Pace};
use car_ui::layout::{Flow, Kind, Measuring, Place, Style};
use car_ui::measure::Measure;
use car_ui::paint::{Body, Skin};
use car_ui::scroll::Wheel;
use car_ui::theme::{Appearance, Corner, Design, Role, TextSize, Theme, Token};
use car_ui::tree::{Label, Paint, Room, Tree, Widget};
use common::SYSTEM;

fn skin(appearance: Appearance, design: Design) -> (Drawing, Skin) {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
    (drawing, skin)
}

/// What `draw` draws on 200 by 100 pixels of nothing, as the colour at a place.
fn drawn(
    drawing: &Drawing,
    scale: f32,
    draw: impl Fn(&Painter<'_>),
) -> impl Fn(usize, usize) -> Colour {
    let mut picture = Bitmap::new(drawing, 200, 100, scale, Ground::Clear).unwrap();
    picture
        .draw(|painter| {
            painter.clear(Colour::default());
            draw(painter);
        })
        .unwrap();
    let pixels = picture.pixels().unwrap();
    move |x, y| {
        let at = (y * 200 + x) * 4;
        let [b, g, r, a] = pixels[at..at + 4] else {
            panic!("four bytes a pixel");
        };
        Colour { r, g, b, a }
    }
}

const BOX: Rect = Rect::new(20.0, 20.0, 100.0, 40.0);

#[test]
fn a_body_is_its_fill_with_one_line_round_it() {
    let (drawing, skin) = skin(Appearance::Light, Design::Plain);
    let (fill, edge) = (skin.colour(Token::Raised), skin.colour(Token::Danger));
    for scale in [1.0, 1.25, 1.5] {
        let at = drawn(&drawing, scale, |painter| {
            let body = Body {
                corner: Corner::Control,
                fill,
                edge,
                depth: None,
            };
            skin.body(painter, BOX, body);
        });
        let px = |dips: f32| (dips * scale).round() as usize;
        let (left, right, middle) = (px(20.0), px(120.0), px(40.0));
        assert_eq!(at(left - 1, middle), Colour::default());
        assert_eq!(at(left, middle), edge, "{scale}");
        assert_eq!(at(left + 1, middle), fill, "{scale}: a line of one pixel");
        assert_eq!(at(right - 1, middle), edge, "{scale}");
        assert_eq!(at(right, middle), Colour::default());
        assert_eq!(at(left, px(20.0)).a, 0, "its corner is round");
    }
}

#[test]
fn the_ring_stands_two_away_and_is_two_wide() {
    let (drawing, skin) = skin(Appearance::Dark, Design::Soft);
    let focus = skin.colour(Token::Focus);
    let at = drawn(&drawing, 1.0, |painter| {
        skin.ring(painter, BOX, Corner::Control)
    });
    let column: Vec<bool> = (14..22).map(|x| at(x, 40) == focus).collect();
    assert_eq!(
        column,
        [false, false, true, true, false, false, false, false]
    );
}

#[test]
fn the_accent_stands_at_the_start_inside_the_edge() {
    let (drawing, classic) = skin(Appearance::Light, Design::Classic);
    let accent = classic.colour(Token::Accent);
    for (flow, columns) in [
        (Flow::LeftToRight, [21, 22, 23]),
        (Flow::RightToLeft, [116, 117, 118]),
    ] {
        let at = drawn(&drawing, 1.0, |painter| {
            classic.accent_bar(painter, BOX, Corner::Card, accent, flow);
        });
        for x in 0..200 {
            let wanted = if columns.contains(&x) {
                accent
            } else {
                Colour::default()
            };
            assert_eq!(at(x, 40), wanted, "{flow:?} {x}");
        }
    }
    let (drawing, soft) = skin(Appearance::Light, Design::Soft);
    let at = drawn(&drawing, 1.0, |painter| {
        soft.accent_bar(painter, BOX, Corner::Card, accent, Flow::LeftToRight);
    });
    assert_eq!(at(22, 40), Colour::default(), "Soft has none");
}

#[test]
fn a_card_in_high_contrast_is_two_system_colours() {
    let (drawing, skin) = skin(Appearance::Contrast(SYSTEM), Design::Soft);
    let at = drawn(&drawing, 1.0, |painter| skin.card(painter, BOX));
    for x in 0..200 {
        let wanted = match x {
            20 | 119 => SYSTEM.window_frame,
            21..=118 => SYSTEM.window,
            _ => Colour::default(),
        };
        assert_eq!(at(x, 40), wanted, "{x}");
    }
}

#[test]
fn a_page_goes_softly_under_its_top() {
    let (drawing, skin) = skin(Appearance::Light, Design::Soft);
    let ground = skin.colour(Token::Canvas);
    let at = drawn(&drawing, 1.0, |painter| {
        skin.fade_top(painter, Rect::new(0.0, 0.0, 200.0, 20.0), ground);
    });
    let alphas: Vec<u8> = (0..22).map(|y| at(9, y).a).collect();
    assert!(alphas[0] > 240 && alphas[19] < 15 && alphas[20] == 0);
    assert!(alphas.windows(2).all(|pair| pair[0] >= pair[1]));
}

#[test]
fn a_new_theme_drops_what_was_kept_of_the_last() {
    let (drawing, mut skin) = skin(Appearance::Light, Design::Soft);
    let _ = drawn(&drawing, 1.0, |painter| skin.card(painter, BOX));
    assert!(skin.kept() > 0);
    let same = skin.theme().clone();
    skin.set_theme(same);
    assert!(skin.kept() > 0);
    skin.set_theme(Theme::new(Appearance::Dark, Design::Soft, None));
    assert_eq!(skin.kept(), 0);
}

#[test]
fn a_shape_on_a_screen_of_another_scale_is_its_own() {
    let (drawing, both) = skin(Appearance::Light, Design::Plain);
    let ink = both.colour(Token::Accent);
    let fill = |skin: &Skin, painter: &Painter<'_>, rect| {
        skin.fill(painter, rect, Corner::Round, ink);
    };
    let _ = drawn(&drawing, 1.0, |painter| {
        fill(&both, painter, Rect::new(0.0, 0.0, 100.0, 40.0));
    });
    let half = Rect::new(0.0, 0.0, 50.0, 20.0);
    let at = drawn(&drawing, 2.0, |painter| fill(&both, painter, half));
    assert_eq!(at(50, 20), ink);
    assert_eq!(at(110, 20).a, 0, "drawn as large as on the other screen");
    assert_eq!(at(50, 50).a, 0);
}

#[test]
fn the_accent_is_as_wide_read_from_either_side() {
    let (drawing, classic) = skin(Appearance::Light, Design::Classic);
    let accent = classic.colour(Token::Accent);
    let rect = Rect::new(4.0, 4.0, 100.0, 40.0);
    for scale in [1.0, 1.25, 1.5, 1.75] {
        let columns = |flow| {
            let at = drawn(&drawing, scale, |painter| {
                classic.accent_bar(painter, rect, Corner::Card, accent, flow);
            });
            let y = (24.0 * scale) as usize;
            (0..200).filter(|x| at(*x, y) == accent).collect::<Vec<_>>()
        };
        let (left, right) = (
            (4.0 * scale).round() as usize,
            (104.0 * scale).round() as usize,
        );
        let mirrored: Vec<usize> = columns(Flow::RightToLeft)
            .into_iter()
            .rev()
            .map(|x| left + right - 1 - x)
            .collect();
        assert_eq!(columns(Flow::LeftToRight), mirrored, "{scale}");
    }
}

#[test]
fn a_letter_wider_than_its_box_stays_in_it() {
    let (drawing, skin) = skin(Appearance::Light, Design::Plain);
    let setter = common::setter(&drawing, "ko");
    let clock = Clock::new(Motion::Nothing);
    let at = drawn(&drawing, 1.0, |painter| {
        let with = Paint {
            painter,
            skin: &skin,
            setter: &setter,
            clock: &clock,
            flow: Flow::LeftToRight,
            text: TextSize::new(2.25),
            ground: skin.colour(Token::Canvas),
        };
        let label = Label::new("뷁", Role::Body, Token::Ink);
        label.paint(&with, Rect::new(40.0, 20.0, 9.0, 40.0));
    });
    let inked = |x: usize| (0..100).any(|y| at(x, y).a > 0);
    assert!((40..49).any(inked), "nothing was drawn");
    assert!(
        !(0..40).chain(49..200).any(inked),
        "it ran into its neighbour"
    );
}

/// DirectWrite on a day it has no memory left.
struct Failing(Cell<bool>);

impl Measure for Failing {
    fn extent(&self, _text: &str, _setting: &Setting) -> Extent {
        let (width, height) = if self.0.get() {
            (0.0, 0.0)
        } else {
            (40.0, 16.0)
        };
        Extent {
            width,
            height,
            lines: 1,
        }
    }

    fn narrowest(&self, _text: &str, _style: TextStyle) -> f32 {
        20.0
    }

    fn take_failed(&self) -> Option<DrawError> {
        self.0.take().then_some(NO_MEMORY)
    }
}

const NO_MEMORY: DrawError = DrawError {
    step: "CreateTextLayout",
    code: 0x8007_000E_u32 as i32,
};

#[test]
fn a_page_that_could_not_be_measured_says_so_and_is_laid_out_again() {
    let (drawing, skin) = skin(Appearance::Light, Design::Soft);
    let setter = common::setter(&drawing, "en");
    let clock = Clock::new(Motion::Nothing);
    let mut tree = Tree::new(
        Style::of(Kind::Column {
            gap: 0.0,
            place: Place::Start,
        }),
        None,
    );
    let root = tree.root();
    let words = tree
        .add(
            root,
            Style::default(),
            Some(Box::new(Label::new("words", Role::Body, Token::Ink))),
        )
        .unwrap();
    let measure = Failing(Cell::new(true));
    let mut frame = |measure: &Failing| {
        let measuring = Measuring {
            measure,
            text: TextSize::default(),
            scale: 1.0,
        };
        let room = Room {
            width: 100,
            height: 60,
            scale: 1.0,
            flow: Flow::LeftToRight,
        };
        tree.arrange(room, measuring);
        let mut made = Bitmap::new(&drawing, 100, 60, 1.0, Ground::Clear).unwrap();
        let answer = made.draw(|painter| {
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: &clock,
                flow: Flow::LeftToRight,
                text: TextSize::new(1.0),
                ground: skin.colour(Token::Canvas),
            };
            tree.paint(&with, Rect::new(0.0, 0.0, 100.0, 60.0));
        });
        (answer, tree.is_stale(room), tree.pixels(words).h)
    };
    assert_eq!(frame(&measure), (Err(NO_MEMORY), true, 0));
    assert_eq!(frame(&measure), (Ok(()), false, 16));

    // DirectWrite's own refusal comes the same way.
    let style = TextStyle {
        size: -1.0,
        weight: Weight::Regular,
    };
    assert_eq!(
        setter.extent("words", &Setting::line(style)),
        Extent::default()
    );
    assert!(Measure::take_failed(&setter).is_some());
    assert!(Measure::take_failed(&setter).is_none());
}

/// A page that scrolls, with lights that breathe, on a swap chain: every frame drawn from what the tree says changed
/// is the frame drawn whole.
#[test]
fn a_window_drawn_part_by_part_is_the_window_drawn_whole() {
    let (drawing, skin) = skin(Appearance::Dark, Design::Soft);
    let setter = common::setter(&drawing, "ko");
    let text = TextSize::default();
    let words = ["세션을 다시 시작합니다", "Retry now", "알림", "5시간 한도"].repeat(5);
    let (mut tree, scroll) = common::page(&words);
    let room = Room {
        width: 700,
        height: 460,
        scale: 1.25,
        flow: Flow::LeftToRight,
    };
    let measuring = Measuring {
        measure: &setter,
        text,
        scale: room.scale,
    };
    let clock = Clock::new(Motion::All);
    let new = || Canvas::new(&drawing, Host::Composition, Driver::Warp, 700, 460, 1.25);
    let mut window = new();
    let mut parts = 0;
    for frame in 0..12u64 {
        let now = Duration::from_millis(40 * frame);
        clock.tick(now);
        if frame == 4 {
            tree.scroll(scroll, |page| page.wheel(&clock, -120, Wheel::Lines(3)));
        }
        tree.arrange(room, measuring);
        tree.settle(&clock);
        let dirty = tree.take_dirty();
        parts += usize::from(!dirty.is_empty() && !dirty.contains(&tree.rect(tree.root())));
        let mut paint = |painter: &Painter<'_>, area: Rect, clock: &Clock| {
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock,
                flow: room.flow,
                text,
                ground: skin.colour(Token::Canvas),
            };
            tree.paint(&with, area);
        };
        window.wait(1000);
        window
            .draw(now, &dirty, &mut |painter, area| {
                paint(painter, area, &clock)
            })
            .unwrap();
        assert!(clock.take_pace() >= Pace::Breath, "the lights breathe");
        // Drawn whole at the same moment, by a clock that notes nothing.
        let mut whole = new();
        let before = tree.take_dirty();
        let still = Clock::new(Motion::All);
        still.tick(now);
        let mut paint = |painter: &Painter<'_>, area: Rect| {
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: &still,
                flow: room.flow,
                text,
                ground: skin.colour(Token::Canvas),
            };
            tree.paint(&with, area);
        };
        whole.draw(now, &[], &mut paint).unwrap();
        tree.take_dirty();
        for area in before {
            tree.mark_area(area);
        }
        let (parts, whole) = (window.pixels().unwrap(), whole.pixels().unwrap());
        let other = parts.iter().zip(&whole).filter(|(a, b)| a != b).count();
        assert_eq!(other, 0, "frame {frame}: bytes that differ");
    }
    assert!(parts > 8, "{parts}: hardly a frame was drawn in parts");
}

/// A window of ours shows what the documentation's pictures show, which are held to the C# window's: with the device all our
/// windows draw with it is the same picture to the byte. (A card's differed in two bytes of a hundred, most by one or two
/// steps, on 2026-12-27.)
#[test]
fn a_window_shows_what_its_picture_shows() {
    for (appearance, design) in [
        (Appearance::Light, Design::Soft),
        (Appearance::Dark, Design::Soft),
        (Appearance::Light, Design::Classic),
        (Appearance::Dark, Design::Classic),
    ] {
        let (drawing, skin) = skin(appearance, design);
        let setter = common::setter(&drawing, "ko");
        let text = TextSize::default();
        let words = ["세션을 다시 시작합니다", "Retry now", "알림", "5시간 한도"].repeat(5);
        let (mut tree, _) = common::page(&words);
        let room = Room {
            width: 700,
            height: 460,
            scale: 1.5,
            flow: Flow::LeftToRight,
        };
        let measuring = Measuring {
            measure: &setter,
            text,
            scale: room.scale,
        };
        let clock = Clock::new(Motion::Nothing);
        clock.tick(Duration::from_millis(40));
        tree.arrange(room, measuring);
        tree.settle(&clock);
        let whole = tree.rect(tree.root());
        let tree = std::cell::RefCell::new(tree);
        let paint = |painter: &Painter<'_>, area: Rect| {
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: &clock,
                flow: room.flow,
                text,
                ground: skin.colour(Token::Canvas),
            };
            tree.borrow_mut().paint(&with, area);
        };
        // Not always to the byte while another program draws the same face (car-installer render_job/tests.rs).
        let same = (0..12).any(|_| {
            let mut window = Canvas::new(&drawing, Host::Composition, Driver::OURS, 700, 460, 1.5);
            window
                .draw(Duration::ZERO, &[], &mut |painter, area| {
                    paint(painter, area)
                })
                .unwrap();
            let mut picture = Bitmap::new(&drawing, 700, 460, 1.5, Ground::Opaque).unwrap();
            picture.draw(|painter| paint(painter, whole)).unwrap();
            window.pixels().unwrap()[..] == picture.pixels().unwrap()[..]
        });
        assert!(
            same,
            "{appearance:?} {design:?}: no window of twelve is its picture"
        );
    }
}
