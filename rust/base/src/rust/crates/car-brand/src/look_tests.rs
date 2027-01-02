use crate::tray_motion::{icon_head_colour, position_colour};

#[test]
fn product_look_selection() {
    let file = product_text!(look, "");
    assert_eq!(crate::OWN_LOOK, !matches!(file, ""));
    let state = Some("recovering");
    if file == "tests/data/sample_look.rs" {
        assert_eq!(crate::tokens::BRAND.s(), "#9246AC");
        assert_eq!(icon_head_colour(state), Ok([90, 10, 80]));
        assert_eq!(position_colour(state, 6, 1), Ok([10, 90, 80]));
        assert_eq!(position_colour(state, 24, 4), position_colour(state, 6, 1));
        assert_eq!(position_colour(state, 0, 0), Err("ValueError"));
    } else if !crate::OWN_LOOK {
        assert_eq!(crate::tokens::BRAND.s(), "#1257B8");
        for state in [state, None, Some("failed")] {
            assert_eq!(position_colour(state, 6, 1), icon_head_colour(state));
        }
    }
}

#[cfg(car_own_look)]
#[test]
fn product_look_palette_keys() {
    use crate::{look, shared};
    for (actual, reference) in [
        (&look::LIGHT, &shared::LIGHT),
        (&look::DARK, &shared::DARK),
        (&look::CLASSIC_LIGHT, &shared::CLASSIC_LIGHT),
        (&look::CLASSIC_DARK, &shared::CLASSIC_DARK),
        (&look::PLAIN_LIGHT, &shared::PLAIN_LIGHT),
        (&look::PLAIN_DARK, &shared::PLAIN_DARK),
        (&look::EDITION_INK, &shared::EDITION_INK),
    ] {
        let mut keys = actual.keys().collect::<Vec<_>>();
        let mut expected = reference.keys().collect::<Vec<_>>();
        keys.sort_unstable();
        expected.sort_unstable();
        assert_eq!(keys, expected);
    }
}
