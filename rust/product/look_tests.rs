use super::{mark, tokens};
#[path = "../crates/aar-look/tests/reference/mod.rs"]
mod reference;
use crate::{css, mark as core_mark, tray_motion as motion};

#[test]
fn palettes_reach_css_and_widgets() {
    assert_eq!(crate::tokens::BRAND.s(), tokens::BRAND);
    assert_eq!(crate::tokens::RAMP.strs().collect::<Vec<_>>(), tokens::RAMP);
    for design in tokens::Design::ALL {
        for theme in tokens::Theme::ALL {
            let actual = crate::palette(Some(theme.as_str()), Some(design.as_str())).unwrap();
            let expected = tokens::palette(theme, design);
            assert_eq!(css::pairs(actual), expected);
            assert_eq!(
                css::css_variables(&css::pairs(actual)),
                css::css_variables(expected)
            );
        }
    }
    assert_eq!(css::pairs(&crate::tokens::EDITION_INK), tokens::EDITION_INK);
    assert_eq!(
        css::pairs(&super::ICON_HEAD_PALETTE),
        mark::ICON_HEAD_PALETTE.map(|(key, theme)| (key, theme.as_str()))
    );
}

#[test]
fn static_tiles_match_the_reference() {
    for rim in [0., mark::LOGO_RIM] {
        assert!(
            core_mark::icon_render(mark::LOGO_SIZE, rim).unwrap()
                == reference::icon_render(mark::LOGO_SIZE, rim).unwrap()
        );
    }
    for size in mark::ICO_SIZES {
        assert_eq!(
            core_mark::icon_render(size, 0.).unwrap(),
            reference::icon_render(size, 0.).unwrap()
        );
    }
}

#[test]
fn moving_and_fixed_heads_match_at_both_resolutions() {
    let tray = mark::TRAY_SIZES
        .into_iter()
        .map(|size| (size, mark::TRAY_FINE));
    let taskbar = mark::TASKBAR_SIZES.into_iter().map(|size| (size, 1));
    for (size, fine) in tray.chain(taskbar) {
        let f = motion::IconFrames::new(size, fine, None).unwrap();
        let r = reference::IconFrames::new(size, fine, None).unwrap();
        for state in mark::IconState::ALL {
            for position in 0..(mark::POSITIONS * fine) {
                let level = position % mark::LEVELS;
                let colour = motion::position_colour(Some(state.as_str()), position, fine).unwrap();
                let head = motion::icon_level_colour(colour, level as f64).unwrap();
                let expected = reference::tray_frame(&r, state, position, level).unwrap();
                assert!(
                    f.compose(position, head).unwrap() == expected,
                    "{state:?} {position}"
                );
            }
        }
    }
}

#[test]
fn special_day_keeps_the_ring_and_adds_the_motif_from_24() {
    for size in [20, 24, 32] {
        for day in crate::days::DAY_LOOKS.keys() {
            let colours = crate::days::DAY_LOOKS.at(day).list();
            let body = Some((colours[0].s(), colours[1].s()));
            let plain = reference::IconFrames::new(size, 1, body).unwrap();
            let f = motion::IconFrames::new(size, 1, Some(day)).unwrap();
            assert_eq!(f.heads, plain.heads);
            assert_eq!(f.ground != plain.ground, size >= 24);
            let head = motion::position_colour(Some("watching"), 7, 1).unwrap();
            let image = f.compose(7, head).unwrap();
            let expected = plain.compose(7, head.map(|v| v as u8)).unwrap();
            assert_eq!(image != expected, size >= 24, "{day}");
        }
    }
}
