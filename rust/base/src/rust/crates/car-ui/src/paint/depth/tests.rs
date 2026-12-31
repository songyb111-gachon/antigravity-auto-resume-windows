//! The shadows against the brand's own formula, and what is kept of them.

use car_brand::data::Num;
use car_brand::elevation;
use car_platform::ui::Drawing;
use car_platform::ui::painter::{Bitmap, Ground};

use super::*;
use crate::theme::{Appearance, Design};

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

fn soft(appearance: Appearance) -> Theme {
    Theme::new(appearance, Design::Soft, None)
}

/// One shadow alone round (or in) a box of 200 by 120 pixels at 60, 60, as the opacity of each pixel.
fn alone(theme: &Theme, cast: Cast, scale: f32, radius: f64) -> impl Fn(usize, usize) -> f64 {
    let mut picture =
        Bitmap::new(&Drawing::new().unwrap(), 320, 240, scale, Ground::Clear).unwrap();
    let depth = Depth::default();
    picture
        .draw(|painter| {
            painter.clear(Colour::default());
            depth.draw(painter, theme, cast, Pixels::new(60, 60, 200, 120), radius);
        })
        .unwrap();
    let pixels = picture.pixels().unwrap();
    move |x, y| f64::from(pixels[(y * 320 + x) * 4 + 3]) / 255.0
}

#[test]
fn a_shadow_beside_a_straight_side_is_the_brands_to_the_bit_it_is_drawn_in() {
    // Dark's control recipe is one drop, so what is drawn is that shadow and nothing over it.
    let dark = soft(Appearance::Dark);
    let cast = Cast {
        recipe: Recipe::Control,
        side: Side::Out,
        lights: true,
    };
    let [shadow] = elevation::shadows("control", Some("dark"), Some("soft")).unwrap()[..] else {
        panic!("dark's control shadow is one drop no more: pick another recipe for this test");
    };
    for scale in SCALES {
        let at = alone(&dark, cast, scale, 11.0 * f64::from(scale));
        for d in 0..8 {
            for (side, x, y) in [
                ("bottom", 160, 180 + d),
                ("top", 160, 59 - d),
                ("left", 59 - d, 120),
                ("right", 260 + d, 120),
            ] {
                let brand = elevation::shadow_alpha(
                    &shadow,
                    Num::F(d as f64 + 0.5),
                    side,
                    Num::F(f64::from(scale)),
                )
                .unwrap();
                // Half a step of 255, and what a blur is under past three sigma.
                assert!(
                    (at(x, y) - brand).abs() < 0.0055,
                    "{scale} {side} {d}: {} {brand}",
                    at(x, y)
                );
            }
        }
    }
}

#[test]
fn a_well_is_dark_along_its_top_and_empty_in_its_middle() {
    let dark = soft(Appearance::Dark);
    let cast = Cast {
        recipe: Recipe::Inset,
        side: Side::In,
        lights: true,
    };
    let [shadow] = elevation::shadows("inset", Some("dark"), Some("soft")).unwrap()[..] else {
        panic!("dark's well is one shadow no more");
    };
    let at = alone(&dark, cast, 1.0, 11.0);
    for d in 0..5 {
        let within = Num::F(d as f64 + 0.5);
        let brand = elevation::shadow_alpha(&shadow, within, "top", Num::F(1.0)).unwrap();
        assert!((at(160, 60 + d) - brand).abs() < 0.0055, "{d}: {brand}");
    }
    assert_eq!(at(160, 120), 0.0);
    assert_eq!(at(160, 59), 0.0, "nothing outside the box");
    assert_eq!(at(60, 60), 0.0, "nothing past the corner");
}

#[test]
fn a_stretched_shadow_is_the_shadow_of_the_whole_box() {
    let light = soft(Appearance::Light);
    for (recipe, side) in [
        (Recipe::Card, Side::Out),
        (Recipe::Control, Side::Out),
        (Recipe::Inset, Side::In),
    ] {
        let cast = Cast {
            recipe,
            side,
            lights: false,
        };
        for scale in SCALES {
            let radius = 9.0 * f64::from(scale);
            let drawn = alone(&light, cast, scale, radius);
            let shadow = light.shadows(recipe)[0];
            let smoothing = (light.smoothing() * FINE).round() / FINE;
            let mask = Mask::new(200, 120, radius, smoothing);
            let offset = (
                (shadow.dx.f() * f64::from(scale) * 8.0).round() / 8.0,
                (shadow.dy.f() * f64::from(scale) * 8.0).round() / 8.0,
            );
            let sigma = shadow.blur.f() * f64::from(scale) / 2.0;
            let whole = blurred(&mask, (200, 120), sigma, offset, -60, (320, 240));
            for y in 0..240usize {
                for x in 0..320usize {
                    let (column, row) = (x as isize - 60, y as isize - 60);
                    let value = whole[y * 320 + x];
                    let value = match side {
                        // Under the box itself nothing of it is seen, whatever is there.
                        Side::Out if mask.coverage(column, row) >= 1.0 => continue,
                        Side::Out => value,
                        Side::In => (1.0 - value) * mask.coverage(column, row),
                    };
                    let wanted = value * shadow.alpha.f();
                    assert!(
                        (drawn(x, y) - wanted).abs() < 0.008,
                        "{recipe:?} {scale} at {x},{y}: {} {wanted}",
                        drawn(x, y)
                    );
                }
            }
            assert_eq!(drawn(160, 120), 0.0, "drawn where the box hides it");
        }
    }
}

#[test]
fn a_box_shorter_than_its_corners_need_has_its_own_picture() {
    let light = soft(Appearance::Light);
    let mut picture = Bitmap::new(&Drawing::new().unwrap(), 200, 100, 1.5, Ground::Clear).unwrap();
    let depth = Depth::default();
    for (w, h) in [(120, 9), (9, 60), (1, 1), (24, 24), (3, 2)] {
        for (recipe, side) in [(Recipe::Card, Side::Out), (Recipe::Inset, Side::In)] {
            let cast = Cast {
                recipe,
                side,
                lights: true,
            };
            picture
                .draw(|painter| {
                    painter.clear(Colour::default());
                    let bounds = Pixels::new(40, 20, w, h);
                    depth.draw(painter, &light, cast, bounds, 99.0);
                })
                .unwrap();
            let drawn = picture.pixels().unwrap();
            // The shadow of a speck is under a two-hundredth everywhere.
            assert!(
                drawn.iter().any(|&byte| byte > 0) || w * h < 100,
                "{recipe:?} {w} by {h}"
            );
        }
    }
}

#[test]
fn a_pill_of_a_scroll_bar_has_no_light_edge() {
    let light = soft(Appearance::Light);
    let cast = |lights| Cast {
        recipe: Recipe::Control,
        side: Side::Out,
        lights,
    };
    let lit = alone(&light, cast(true), 1.0, 6.0);
    let unlit = alone(&light, cast(false), 1.0, 6.0);
    assert!(lit(160, 58) > 0.2 && unlit(160, 58) < 0.1);
    assert_eq!(unlit(160, 183), unlit(140, 183));
}

#[test]
fn what_is_kept_is_bounded_shared_and_forgotten() {
    let light = soft(Appearance::Light);
    let mut picture = Bitmap::new(&Drawing::new().unwrap(), 400, 400, 1.0, Ground::Clear).unwrap();
    let depth = Depth::default();
    let cast = Cast {
        recipe: Recipe::Control,
        side: Side::Out,
        lights: true,
    };
    picture
        .draw(|painter| {
            for size in 100..140 {
                let bounds = Pixels::new(size, 9, size, 2 * size);
                depth.draw(painter, &light, cast, bounds, 11.0);
            }
        })
        .unwrap();
    assert_eq!(
        depth.kept(),
        2,
        "boxes of any size share a picture of each shadow"
    );
    picture
        .draw(|painter| {
            for size in 1..KEPT as i32 {
                let bounds = Pixels::new(9, 9, size % 25 + 1, size / 25 + 1);
                depth.draw(painter, &light, cast, bounds, 11.0);
            }
        })
        .unwrap();
    assert!(depth.kept() <= KEPT);
    depth.forget();
    assert_eq!(depth.kept(), 0);
}

#[test]
fn high_contrast_and_a_flat_design_cast_nothing() {
    use crate::theme::Day;
    let system = crate::theme::tests::SYSTEM;
    for theme in [
        Theme::new(
            Appearance::Contrast(system),
            Design::Soft,
            Some(Day::Seollal),
        ),
        Theme::new(Appearance::Light, Design::Classic, None),
        Theme::new(Appearance::Dark, Design::Plain, None),
    ] {
        for recipe in Recipe::ALL {
            for side in [Side::Out, Side::In] {
                let cast = Cast {
                    recipe,
                    side,
                    lights: true,
                };
                let at = alone(&theme, cast, 1.0, 11.0);
                assert!((0..240).all(|y| (0..320).all(|x| at(x, y) == 0.0)));
            }
        }
    }
}
