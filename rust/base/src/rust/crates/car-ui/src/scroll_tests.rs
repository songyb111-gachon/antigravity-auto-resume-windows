//! tests/test_gui_v064.py SoftScrollTests: the colours of a bar, as they are painted.
use super::*;
use crate::{
    clock::Motion,
    theme::{Appearance, Design, SystemColours},
};
use car_platform::ui::{
    Drawing,
    painter::{Bitmap, Ground},
};

/// A bar of 12 by 200 with its pill at the top, on `ground`: the middle of the pill, and of the groove below it.
fn painted(theme: &Theme, ground: Colour, hold: Hold) -> [Colour; 2] {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, theme.clone());
    let clock = Clock::new(Motion::Nothing);
    let mut bar = Scroller::default();
    bar.set_extents(
        Extents {
            viewport: 200,
            extent: 1000,
        },
        1.,
    );
    bar.hold = hold;
    let mut to = Bitmap::new(&drawing, 40, 220, 1., Ground::Opaque).unwrap();
    to.draw(|painter| {
        painter.clear(ground);
        bar.paint(painter, &skin, &clock, Pixels::new(10, 10, 12, 200), ground);
    })
    .unwrap();
    let bytes = to.pixels().unwrap();
    [26, 150].map(|y| {
        let at = 4 * (40 * y + 16);
        Colour::rgb(bytes[at + 2], bytes[at + 1], bytes[at])
    })
}

#[test]
fn high_contrast_draws_the_bar_in_system_colours() {
    let system = SystemColours {
        window: Colour::rgb(0, 0, 0),
        window_text: Colour::rgb(255, 255, 255),
        window_frame: Colour::rgb(255, 255, 0),
        control: Colour::rgb(0, 0, 32),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(1, 1, 1),
    };
    for design in Design::ALL {
        let theme = Theme::new(Appearance::Contrast(system), design, None);
        for ground in [theme.colour(Token::Card), theme.colour(Token::Inset)] {
            for (hold, pill) in [
                (Hold::Rest, system.grey_text),
                (Hold::Over, system.highlight),
                (Hold::Pill { grip: 4 }, system.highlight),
            ] {
                assert_eq!(painted(&theme, ground, hold), [pill, system.window]);
                assert_eq!(hold.edge(&theme), pill);
            }
        }
        assert_eq!(theme.colour(Token::Line), system.window_frame);
    }
}

#[test]
fn the_groove_is_a_step_deeper_than_the_ground_it_runs_over() {
    let parts = |c: Colour| [c.r, c.g, c.b].map(i32::from);
    for appearance in [Appearance::Light, Appearance::Dark] {
        let theme = Theme::new(appearance, Design::Soft, None);
        let (card, well) = (theme.colour(Token::Card), theme.colour(Token::Inset));
        assert_eq!(theme.deeper(card), well, "on a card, the well");
        let step: Vec<_> = (0..3).map(|c| parts(card)[c] - parts(well)[c]).collect();
        assert!(step.iter().any(|&s| s > 0) && step.iter().all(|&s| s >= 0));
        for token in [Token::Card, Token::Inset, Token::Canvas] {
            let ground = theme.colour(token);
            let groove = theme.deeper(ground);
            for (c, by) in step.iter().enumerate() {
                assert_eq!(parts(groove)[c], (parts(ground)[c] - by).max(0));
            }
            assert_ne!(groove, ground, "{token:?}");
            let [pill, drawn] = painted(&theme, ground, Hold::Rest);
            // The groove's own shade reaches its middle by a step or two.
            for c in 0..3 {
                let off = parts(drawn)[c].abs_diff(parts(groove)[c]);
                assert!(off <= 3, "{appearance:?} {token:?} {drawn:?} {groove:?}");
            }
            // In the light it is no lighter than the cards: nothing that is only there to be read or found outshines them.
            let face = match appearance {
                Appearance::Dark => Token::Raised,
                _ => Token::Card,
            };
            assert_eq!(pill, theme.colour(face));
            let most = step.iter().max().unwrap();
            let apart = (0..3).map(|c| (parts(pill)[c] - parts(groove)[c]).abs());
            assert!(apart.max().unwrap() >= *most, "two colours, never one");
        }
    }
}

#[test]
fn a_fine_wheel_moves_as_far_as_one_notch_of_a_coarse_one() {
    let clock = Clock::new(Motion::Nothing);
    let mut bar = Scroller::default();
    let rows = Extents {
        viewport: 4,
        extent: 100,
    };
    bar.set_extents(rows, 1.);
    let mut turn = |deltas: &[i32]| -> i32 {
        deltas
            .iter()
            .map(|&delta| bar.turned(delta, Wheel::Lines(3), 1))
            .sum()
    };
    assert_eq!(turn(&[-15; 8]), 3);
    assert_eq!(turn(&[15; 8]), -3);
    // What was left of one way is nothing the other way.
    assert_eq!(turn(&[-15, 120]), -3);
    assert_eq!(turn(&[-120]), 3);
    // Less than a pixel is the page's all the same, and at its end it is not.
    let mut page = Scroller::default();
    page.set_extents(rows, 1.);
    assert!(page.wheel(&clock, -1, Wheel::Lines(1)));
    assert_eq!(page.target(), 0);
    page.jump(0);
    assert!(!page.wheel(&clock, 1, Wheel::Lines(1)));
}
