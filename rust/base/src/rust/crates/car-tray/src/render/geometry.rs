//! SurfaceRender's geometry and paint questions, without a native device.
use super::*;
use crate::{draw, words::flag};
use car_brand::{days, shape};
use car_platform::ui::Colour;
use car_ui::theme::{Appearance, Corner, Design, SystemColours, Theme, Token};

fn v((x, y): (f64, f64)) -> Value {
    tuple([x.into(), y.into()])
}
fn d(a: &Value, i: usize) -> f64 {
    number(at(a, i)).expect("coordinate")
}
fn points(p: Vec<(f64, f64)>) -> Value {
    Value::Array(p.into_iter().map(v).collect())
}
fn segment(s: &shape::Segment) -> Value {
    use shape::Segment::*;
    match *s {
        Point(p) => tuple(["point".into(), v(p)]),
        Bezier([a, b, c, d]) => tuple(["bezier".into(), v(a), v(b), v(c), v(d)]),
        Arc(p, r, a, b) => tuple(["arc".into(), v(p), r.into(), a.into(), b.into()]),
    }
}
pub(super) fn corners(task: &Value) -> Answer<Value> {
    let (mut outlines, mut flats, mut distances, mut insides) = (vec![], vec![], vec![], vec![]);
    for b in list(get(task, "boxes")) {
        let rect = std::array::from_fn(|i| d(at(b, 0), i));
        let (r, s) = (d(b, 1), d(b, 2));
        let outline = shape::outline(rect, r, s, &shape::ORDER);
        outlines.push(Value::Array(outline.iter().map(segment).collect()));
        flats.push(points(shape::flatten(&outline, 8)));
        let w = (rect[2] - rect[0]) / 2.;
        let h = (rect[3] - rect[1]) / 2.;
        let mut distance = vec![];
        let mut inside = vec![];
        for p in list(get(task, "points")) {
            let (x, y) = (d(p, 0), d(p, 1));
            distance.push(shape::distance(x, y, w, h, r, s)?.into());
            inside.push(shape::inside(x + rect[0] + w, y + rect[1] + h, rect, r, s).into());
        }
        distances.push(Value::Array(distance));
        insides.push(Value::Array(inside));
    }
    Ok(object([
        ("outlines", Value::Array(outlines)),
        ("flats", Value::Array(flats)),
        ("distances", Value::Array(distances)),
        ("insides", Value::Array(insides)),
        (
            "designs",
            tuple(
                ["soft", "classic", "plain"]
                    .map(|s| shape::design_smoothing(Some(s)).unwrap().into()),
            ),
        ),
    ]))
}
fn shapes(frame: Vec<days::Shape>) -> Value {
    Value::Array(
        frame
            .into_iter()
            .map(|s| {
                tuple([
                    s.kind.into(),
                    Value::Array(s.numbers.iter().map(|v| v.f().into()).collect()),
                    s.colour.into(),
                    s.opacity.f().into(),
                ])
            })
            .collect(),
    )
}
pub(super) fn day(task: &Value) -> Answer<Value> {
    let look = text(task, "look");
    let mut scenes = vec![];
    let mut specks = vec![];
    for ms in list(get(task, "moments")) {
        let ms = number(ms).ok_or("moment")?;
        scenes.push(shapes(days::scene_frame(look, ms)?));
        let mut at = vec![shapes(days::speck_frame(look, ms, None)?)];
        for within in list(get(task, "within")) {
            at.push(shapes(days::speck_frame(
                look,
                ms,
                Some((d(within, 0), d(within, 1))),
            )?))
        }
        specks.push(Value::Array(at))
    }
    let mut marks = vec![];
    let mark = days::marks(look)?;
    for p in list(get(task, "points")) {
        marks.push(
            days::mark_colour_of(&mark, d(p, 0), d(p, 1))?
                .map_or(Value::Null, |c| tuple(c.map(Value::from))),
        )
    }
    let mut paths = vec![];
    for ask in list(get(task, "paths")) {
        let steps = n(at(ask, 1));
        if !(1..=4096).contains(&steps) {
            return Err("steps".into());
        }
        paths.push(Value::Array(
            days::path_points(string(at(ask, 0)), steps.into())?
                .into_iter()
                .map(points)
                .collect(),
        ))
    }
    let reach = days::speck_reach(look)?
        .iter()
        .map(|(x, y)| v((x.f(), y.f())))
        .collect();
    Ok(object([
        ("scenes", Value::Array(scenes)),
        ("specks", Value::Array(specks)),
        ("reach", Value::Array(reach)),
        ("marks", Value::Array(marks)),
        ("paths", Value::Array(paths)),
    ]))
}
pub(super) fn system(s: &Value) -> SystemColours {
    if s == &Value::Null {
        return host::fixed_contrast();
    }
    let colour = |name| {
        let c = get(s, name);
        Colour::rgb(d(c, 0) as u8, d(c, 1) as u8, d(c, 2) as u8)
    };
    SystemColours {
        window: colour("Window"),
        window_text: colour("WindowText"),
        window_frame: colour("WindowFrame"),
        control: colour("Control"),
        grey_text: colour("GrayText"),
        highlight: colour("Highlight"),
        highlight_text: colour("HighlightText"),
    }
}
pub(super) fn paint(task: &Value, m: &dyn Measure) -> Answer<Value> {
    let inner = get(task, "of");
    if !matches!(text(inner, "surface"), "popup" | "tip" | "menu" | "card") {
        return Err("paint plan".into());
    }
    let result = cases::plan(inner, m)?;
    let plan = if text(inner, "surface") == "popup" {
        &result
    } else {
        get(&result, "plan")
    };
    let scale = scale(inner)?;
    let looks = each(get(task, "looks"), |look| {
        let appearance = if at(look, 2) == &Value::Bool(true) {
            Appearance::Contrast(system(get(task, "system")))
        } else if string(at(look, 0)) == "dark" {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        let theme = Theme::new(
            appearance,
            Design::named(string(at(look, 1))).unwrap_or_default(),
            None,
        );
        let radius = |c| f64::from(theme.radius(c, 1000.)) * scale;
        let rgb = |c: Colour| array([c.r.into(), c.g.into(), c.b.into()]);
        let items = each(get(plan, "items"), |item| {
            let mut val = object([]);
            let corner = match text(item, "corner") {
                "card" => Some(Corner::Card),
                "control" => Some(Corner::Control),
                "small" => Some(Corner::Small),
                "check" => Some(Corner::Check),
                _ => None,
            };
            if let Some(c) = corner {
                set(&mut val, "corner", round(radius(c)))
            } else if let Some(r) = number(get(item, "radius")) {
                set(&mut val, "corner", r)
            }
            match text(item, "kind") {
                "text" => set(
                    &mut val,
                    "colour",
                    rgb(theme.colour(draw::token(text(item, "colour")))),
                ),
                "chip" => set(
                    &mut val,
                    "tone",
                    rgb(theme.colour(draw::token(text(item, "tone")))),
                ),
                "button" => {
                    let faces = ["rest", "hover", "pressed", "busy"].map(|s| {
                        tuple(
                            draw::colours(
                                &theme,
                                flag(item, "primary"),
                                s == "busy",
                                s == "pressed",
                                s == "hover",
                            )
                            .map(rgb),
                        )
                    });
                    set(&mut val, "faces", tuple(faces));
                    set(
                        &mut val,
                        "lifted",
                        !flag(item, "busy") && get(item, "target") != &Value::Null,
                    )
                }
                _ => {}
            }
            val
        });
        let f = theme.colour(Token::Focus);
        let i = theme.colour(Token::Ink);
        object([
            ("items", items),
            ("depth", theme.depth().into()),
            ("smoothing", theme.smoothing().into()),
            ("control", radius(Corner::Control).into()),
            ("canvas", rgb(theme.colour(Token::Canvas))),
            (
                "focus",
                u64::from(u32::from_be_bytes([255, f.r, f.g, f.b])).into(),
            ),
            (
                "ink",
                u64::from(u32::from_le_bytes([i.r, i.g, i.b, 0])).into(),
            ),
        ])
    });
    Ok(object([("looks", looks)]))
}
