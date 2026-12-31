//! The caption, the client area and the sizes, with no window: tables. The hit test's is test_gui_chrome_hit.py's own.

use super::*;

const SIZE: (i32, i32) = (1000, 700);
const TOP: Grip = Grip::Top { band: 8 };
const ALL: Grip = Grip::All { band: 8, span: 24 };

fn on(x: i32, y: i32) -> Option<Placed> {
    Some(Placed {
        at: Pixels::new(x, y, 34, 26),
        on: true,
    })
}

/// The Dashboard's at 100 %: the buttons 34 by 26, 4 apart, the Start button in the hero.
fn caption() -> Caption {
    Caption {
        minimise: on(838, 22),
        maximise: on(876, 22),
        close: on(914, 22),
        solid: vec![Pixels::new(800, 60, 120, 34)],
        mirrored: false,
    }
}

fn mirrored() -> Caption {
    Caption {
        minimise: on(100, 22),
        maximise: on(62, 22),
        close: on(24, 22),
        mirrored: true,
        ..caption()
    }
}

fn faint() -> Caption {
    let mut caption = caption();
    caption.maximise.as_mut().expect("it has one").on = false;
    caption
}

#[test]
fn every_point_of_the_caption_is_what_windows_expects_there() {
    use Button::{Close, Maximise, Minimise};
    use Hit::{Client, Edge, Nowhere};
    let drag = Hit::Caption;
    let button = Hit::Button;
    for (name, at, grip, caption, wanted) in [
        ("band", (500, 3), TOP, caption(), Edge(Side::Top)),
        ("band left", (5, 3), TOP, caption(), Edge(Side::TopLeft)),
        ("band right", (995, 3), TOP, caption(), Edge(Side::TopRight)),
        ("band of one size", (500, 3), Grip::Fixed, caption(), drag),
        ("band maximised", (500, 3), Grip::Maximised, caption(), drag),
        ("below the band", (500, 8), TOP, caption(), drag),
        ("maximise", (893, 35), TOP, caption(), button(Maximise)),
        ("maximise, faint", (893, 35), TOP, faint(), Client),
        ("minimise", (855, 35), TOP, caption(), Client),
        ("close", (931, 35), TOP, caption(), Client),
        ("between buttons", (874, 30), TOP, caption(), drag),
        ("the hero", (500, 40), TOP, caption(), drag),
        ("a control in it", (860, 77), TOP, caption(), Client),
        ("past close", (990, 30), TOP, caption(), drag),
        ("above close", (930, 12), TOP, caption(), drag),
        (
            "maximised, above close",
            (930, 2),
            Grip::Maximised,
            caption(),
            button(Close),
        ),
        (
            "maximised, above maximise",
            (890, 2),
            Grip::Maximised,
            caption(),
            button(Maximise),
        ),
        (
            "maximised, above a faint one",
            (890, 2),
            Grip::Maximised,
            faint(),
            Client,
        ),
        (
            "maximised, above minimise",
            (850, 2),
            Grip::Maximised,
            caption(),
            button(Minimise),
        ),
        (
            "maximised, past close",
            (999, 30),
            Grip::Maximised,
            caption(),
            button(Close),
        ),
        (
            "maximised, the corner",
            (999, 0),
            Grip::Maximised,
            caption(),
            button(Close),
        ),
        (
            "maximised, restore",
            (893, 35),
            Grip::Maximised,
            caption(),
            button(Maximise),
        ),
        (
            "maximised, below",
            (999, 60),
            Grip::Maximised,
            caption(),
            drag,
        ),
        (
            "mirrored, maximise",
            (79, 35),
            TOP,
            mirrored(),
            button(Maximise),
        ),
        (
            "mirrored, the right is ground",
            (900, 30),
            TOP,
            mirrored(),
            drag,
        ),
        (
            "mirrored, maximised, past close",
            (0, 30),
            Grip::Maximised,
            mirrored(),
            button(Close),
        ),
        (
            "mirrored, maximised, far corner",
            (999, 0),
            Grip::Maximised,
            mirrored(),
            drag,
        ),
        (
            "own corner, bottom",
            (30, 699),
            ALL,
            caption(),
            Edge(Side::BottomLeft),
        ),
        (
            "own corner, left",
            (3, 669),
            ALL,
            caption(),
            Edge(Side::BottomLeft),
        ),
        (
            "own corner, top",
            (969, 3),
            ALL,
            caption(),
            Edge(Side::TopRight),
        ),
        (
            "past its reach",
            (33, 699),
            ALL,
            caption(),
            Edge(Side::Bottom),
        ),
        (
            "past its reach up the side",
            (3, 667),
            ALL,
            caption(),
            Edge(Side::Left),
        ),
        (
            "Windows' corner is twice the band",
            (969, 3),
            TOP,
            caption(),
            Edge(Side::Top),
        ),
        (
            "own corner, left from the top",
            (3, 25),
            ALL,
            caption(),
            Edge(Side::TopLeft),
        ),
        (
            "own corner, right from the top",
            (996, 31),
            ALL,
            caption(),
            Edge(Side::TopRight),
        ),
        (
            "left past its reach",
            (3, 32),
            ALL,
            caption(),
            Edge(Side::Left),
        ),
        (
            "right past its reach",
            (996, 40),
            ALL,
            caption(),
            Edge(Side::Right),
        ),
        ("outside", (1000, 30), ALL, caption(), Nowhere),
        ("above", (30, -1), ALL, caption(), Nowhere),
    ] {
        assert_eq!(hit(at, SIZE, grip, &caption), wanted, "{name}");
    }
}

/// Defect E of the v0.6.24 round: along the page's body the sides did not resize.
#[test]
fn all_four_sides_resize_along_their_whole_length_whatever_lies_there() {
    let mut caption = caption();
    caption.solid = vec![Pixels::new(0, 0, SIZE.0, SIZE.1)];
    let at = |x, y| hit((x, y), SIZE, ALL, &caption);
    for along in 0..SIZE.1 {
        for x in [0, 7, SIZE.0 - 8, SIZE.0 - 1] {
            assert!(matches!(at(x, along), Hit::Edge(_)), "({x}, {along})");
        }
    }
    for along in 0..SIZE.0 {
        for y in [0, 7, SIZE.1 - 8, SIZE.1 - 1] {
            assert!(matches!(at(along, y), Hit::Edge(_)), "({along}, {y})");
        }
    }
    assert_eq!(at(8, 300), Hit::Client);
    assert_eq!(at(SIZE.0 - 9, 300), Hit::Client);
}

#[test]
fn a_dialog_of_one_size_is_ground_and_close_and_nothing_else() {
    let dialog = Caption {
        close: on(914, 22),
        ..Caption::default()
    };
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let close = Pixels::new(914, 22, 34, 26).holds(x, y);
            let wanted = if close { Hit::Client } else { Hit::Caption };
            assert_eq!(hit((x, y), SIZE, Grip::Fixed, &dialog), wanted);
        }
    }
}

#[test]
fn windows_numbers_name_the_buttons_and_the_sides() {
    for (button, code) in [
        (Button::Minimise, 8),
        (Button::Maximise, 9),
        (Button::Close, 20),
    ] {
        assert_eq!(Hit::button(code), Some(button));
    }
    assert_eq!(Hit::button(Hit::Caption.code()), None);
    let resizing: Vec<i32> = (-2..25).filter(|code| Hit::resizes(*code)).collect();
    assert_eq!(resizing, (10..=17).collect::<Vec<_>>());
    assert_eq!(Hit::Edge(Side::BottomRight).code(), 17);
}

#[test]
fn the_client_starts_at_the_top_and_maximised_below_what_hangs_past_the_screen() {
    let whole = Pixels::new(100, 50, 1000, 700);
    let computed = whole.inside(Edges {
        left: 8,
        top: 31,
        right: 8,
        bottom: 8,
    });
    assert_eq!(
        client(whole, computed, false),
        Pixels::new(108, 50, 984, 692)
    );
    assert_eq!(
        client(whole, computed, true),
        Pixels::new(108, 58, 984, 684)
    );
}

#[test]
fn the_corner_is_ours_only_while_nothing_stands_against_it() {
    for bits in 0..32u8 {
        let is = |bit: u8| bits & bit != 0;
        let room = Room {
            wanted: is(1),
            windows11: is(2),
            composed: is(4),
            remote: is(8),
            contrast: is(16),
        };
        for stance in [
            Stance::Normal,
            Stance::Maximised,
            Stance::Minimised,
            Stance::Arranged,
        ] {
            let wanted = if !room.windows11 {
                Corner::Square
            } else if bits == 7 && stance == Stance::Normal {
                Corner::Squircle
            } else {
                Corner::Round
            };
            assert_eq!(Corner::of(room, stance), wanted, "{room:?} {stance:?}");
        }
    }
}

#[test]
fn a_button_acts_where_it_was_pressed_and_only_there() {
    let mut pressing = Pressing::default();
    pressing.moved(Some(Button::Maximise));
    assert_eq!(pressing.look(Button::Maximise), Look::Under);
    assert_eq!(pressing.look(Button::Close), Look::Rest);
    pressing.pressed(Button::Maximise);
    assert_eq!(pressing.look(Button::Maximise), Look::Down);
    assert!(pressing.released(Button::Maximise));
    assert!(!pressing.released(Button::Maximise), "once");
    // Pressed, and let go on another, or after having left.
    pressing.pressed(Button::Maximise);
    assert!(!pressing.released(Button::Close));
    pressing.pressed(Button::Maximise);
    pressing.moved(None);
    assert_eq!(pressing.look(Button::Maximise), Look::Rest);
    pressing.moved(Some(Button::Maximise));
    assert!(!pressing.released(Button::Maximise));
}

/// Defect D of the v0.6.24 round: every way back from maximised, and every monitor crossed, left the window larger.
#[test]
fn a_window_that_crosses_monitors_comes_back_exactly_as_large_as_it_was() {
    let dpis = [96, 120, 144, 168, 192].map(Dpi::new);
    for start in dpis {
        for size in [(1015, 560), (1522, 893), (801, 421), (1000, 588)] {
            let mut sizes = Sizes::new((0.0, 0.0), (0.0, 0.0));
            sizes.sized(size, start);
            for _ in 0..20 {
                for over in dpis {
                    let there = sizes.client(over);
                    sizes.sized(there, over);
                }
            }
            assert_eq!(sizes.client(start), size, "from {} dpi", start.dots());
        }
    }
}

#[test]
fn a_window_is_its_client_inside_the_frame_it_has_there() {
    let sizes = Sizes::new((1000.0, 588.0), (800.0, 420.0));
    let dpi = Dpi::new(144);
    assert_eq!(sizes.window(dpi, Edges::default()), (1500, 882));
    let frame = Edges {
        left: 11,
        top: 0,
        right: 11,
        bottom: 11,
    };
    assert_eq!(sizes.window(dpi, frame), (1522, 893));
    assert_eq!(sizes.least(dpi, frame, (3840, 2100)), (1222, 641));
    // At 200 % of a small screen the least size is what the screen has room for.
    assert_eq!(
        sizes.least(Dpi::new(192), Edges::default(), (1366, 728)),
        (1366, 728)
    );
}

#[test]
fn a_window_is_seen_when_no_reason_against_it_is_left() {
    let mut sight = Sight::hidden();
    assert!(!sight.seen());
    assert_eq!(
        sight.set(Unseen::Locked, true),
        None,
        "it was unseen before"
    );
    assert_eq!(sight.set(Unseen::Hidden, false), None, "it is locked still");
    assert_eq!(sight.set(Unseen::Locked, false), Some(true));
    for why in [
        Unseen::Hidden,
        Unseen::Minimised,
        Unseen::Cloaked,
        Unseen::Covered,
        Unseen::Locked,
    ] {
        assert_eq!(sight.set(why, true), Some(false));
        assert!(sight.because(why));
        assert_eq!(sight.set(why, true), None, "told once");
        assert_eq!(sight.set(why, false), Some(true));
    }
}
