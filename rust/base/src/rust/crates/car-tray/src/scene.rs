//! Layered surfaces have their own card inset and fade endpoints. Their
//! RTL tiles keep the original speck order, unlike SoftDayScene. The
//! shapes, motion and painting are shared with the window.
use crate::{
    paint::{Canvas, dips},
    plan::*,
    wire::{get, number, text},
    words::flag,
};
#[cfg(test)]
use car_brand::days::*;
use car_machine::json::Value;
pub(crate) use car_ui::days::colour;
use car_ui::{days::Scene, theme::Corner, tree::Paint};

pub fn draw(canvas: &Canvas, paint: &Paint<'_, '_>, plan: &Plan, item: &Value) {
    draw_at(canvas, paint, plan, item, 0.)
}
pub fn draw_at(_canvas: &Canvas, paint: &Paint<'_, '_>, plan: &Plan, item: &Value, ms: f64) {
    let p = paint.painter;
    let s = p.scale();
    let band = dips(rect(item, "rect"), s);
    let look = text(item, "scene");
    let unit = number(get(item, "unit")).unwrap_or_default() as f32 / s;
    if unit <= 0. {
        return;
    }
    let flipped = plan.rtl;
    let width = plan.size[0] as f32 / s;
    let edge = car_ui::paint::surface_line(s);
    let r = dips(plan.card, s).grown(-edge);
    let radius = paint.skin.theme().radius(Corner::Card, r.h) - edge;

    let [solid, clear, _, _] = rect(item, "fade");
    Scene {
        band,
        unit,
        keep: 0.,
        shown: flag(item, "scene_shown"),
        rtl: flipped,
        fade: [solid, clear].map(|x| {
            if flipped {
                width - x as f32 / s
            } else {
                x as f32 / s
            }
        }),
        ground: paint.ground,
        surface: true,
    }
    .draw(paint, look, ms, r, radius)
}
// tests/test_host_days_scene.py: a light stands in a glow of its own, and with no light there is a flat disc and no more.
#[test]
fn a_days_moon_and_sun_glow_and_nothing_else_is_seen_through() {
    let mut glowing = vec![];
    for look in looks() {
        let frame = scene_frame(look, 0.).unwrap();
        let count = |kind: &str| frame.iter().filter(|v| v.kind == kind).count();
        if count("glow") > 0 {
            assert_eq!(count("glow"), 1, "{look}");
            // Were it drawn as discs laid over each other, they would be circles that can be seen through.
            let clear = frame
                .iter()
                .filter(|v| v.kind == "circle" && v.opacity.f() < 1.)
                .count();
            assert_eq!(clear, 0, "{look}");
            glowing.push(look);
        }
    }
    assert_eq!(glowing, ["new_year", "chuseok"]);
}
#[test]
fn all_days_have_the_drawn_kinds_and_coordinates() {
    for look in looks() {
        assert!(DAY_LOOKS.at(look).list()[2].s().starts_with('#'));
        for v in scene_frame(look, 0.)
            .unwrap()
            .into_iter()
            .chain(speck_frame(look, 0., None).unwrap())
        {
            let len = v.numbers.len();
            assert!(
                match v.kind.as_str() {
                    "glow" | "ellipse" | "ring" => len == 4,
                    "circle" => len == 3,
                    "round" => len == 5,
                    "stroke" => len >= 5 && len % 2 == 1,
                    "poly" => len >= 6 && len % 2 == 0,
                    _ => false,
                },
                "{look} {} {len}",
                v.kind
            )
        }
    }
}
