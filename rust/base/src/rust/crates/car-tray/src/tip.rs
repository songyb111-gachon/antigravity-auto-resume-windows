//! TipPlan.cs. Layout uses the same measurements for jobs and live cards.
use crate::{
    plan::*,
    wire::{get, number, object, text},
    words::Parts,
};
use car_brand::{
    data::Num,
    days::{self, SCENE_FOCUS, SCENE_HEIGHT, SCENE_WIDTH, WIDE},
    tables_gen::{GLOW, LAYOUT, RADII, SPACING},
};
use car_machine::json::Value;

pub fn anchor(
    icon: Option<BoxPx>,
    point: Option<(i32, i32)>,
    cursor: Option<(i32, i32)>,
) -> Option<BoxPx> {
    if let Some(r) = icon
        && [cursor, point]
            .into_iter()
            .flatten()
            .any(|p| contains(r, p))
    {
        return Some(r);
    }
    point.or(cursor).map(|(x, y)| [x, y, x + 1, y + 1]).or(icon)
}
pub fn place(plan: &Plan, work: BoxPx, monitor: BoxPx, icon: BoxPx) -> (i32, i32) {
    let [w, h] = plan.size;
    let (x, y, _) = car_surface::popup::placement::place(
        (w.into(), h.into()),
        work.map(i64::from),
        monitor.map(i64::from),
        Some(icon.map(i64::from)),
        None,
        round(8. * plan.scale).into(),
    );
    (x as i32, y as i32)
}
pub fn away(icon: BoxPx, card: BoxPx, point: (i32, i32), scale: f64) -> bool {
    let [l, t, r, b] = icon;
    let d = round(16. * scale);
    !contains([l - d, t - d, r + d, b + d], point) && !contains(card, point)
}
pub(crate) fn label(
    rect: BoxPx,
    role: &str,
    s: &str,
    colour: &str,
    wrap: bool,
    align: &str,
) -> Value {
    object([
        ("kind", "text".into()),
        ("rect", array(rect)),
        ("role", role.into()),
        ("text", s.into()),
        ("colour", colour.into()),
        ("wrap", wrap.into()),
        ("align", align.into()),
        ("target", Value::Null),
    ])
}
pub fn tip_text(plan: &Plan) -> String {
    plan.items
        .iter()
        .filter(|i| text(i, "kind") == "text")
        .map(|i| text(i, "text"))
        .collect::<Vec<_>>()
        .join(" ")
}
struct Run<'a> {
    words: &'a str,
    colour: &'static str,
    width: i32,
}

pub fn layout(
    p: &Parts,
    light: &str,
    scale: f64,
    locale: &str,
    day: Option<&str>,
    m: &dyn Measure,
) -> Plan {
    let rtl = car_words::l10n::right_to_left(locale);
    let px = |d: f64| round(d * scale);
    let gap = px(SPACING.at("s").f());
    let small = px(SPACING.at("xs").f());
    let (pad, left, mark, most) = (px(13.), px(16.), px(14.), px(360.));
    let line = |role: &str, s: &str| m.size(role, s, 100000, false);
    let (title_width, title_h) = line("name", &p.title);
    let chip = !p.edition.is_empty();
    let (chip_width, chip_text_h) = if chip {
        line("chip", &p.edition)
    } else {
        (0, 0)
    };
    let chip_pad = px(LAYOUT.at("chip_pad_x").f());
    let chip_h = chip_text_h.max(px(LAYOUT.at("chip_height").f()));
    let chip_w = chip_width + 2 * chip_pad;
    let dot = 4.5;
    let lead = round(f64::from(mark) / 2. + dot * scale) + gap;
    let (a, b) = m.ink("name", &p.title);
    let after = (gap + if rtl { b - a } else { a - b }).max(0);
    let head_need = lead + title_width + if chip { after + chip_w } else { 0 };

    let room = most - 2 * left - lead;
    let join = " · ";
    let (join_w, line_h) = line("body", join);
    let mut lines = vec![];
    let mut runs = Vec::new();
    let mut used = 0;
    let mut widest = 0;
    for (s, counts) in &p.line {
        let w = line("body", s).0;
        if !runs.is_empty() && used + join_w + w > room {
            lines.push(std::mem::take(&mut runs));
            used = 0
        }
        if !runs.is_empty() {
            runs.push(Run {
                words: join,
                colour: "ink",
                width: join_w,
            });
            used += join_w
        }
        runs.push(Run {
            words: s,
            colour: if *counts { "accent" } else { "ink" },
            width: w,
        });
        used += w;
        widest = widest.max(used.min(room))
    }
    if !runs.is_empty() {
        lines.push(runs)
    }
    let label_w = p
        .meter
        .iter()
        .map(|r| line("small", &r.label).0)
        .max()
        .unwrap_or(0);
    let share_w = p
        .meter
        .iter()
        .map(|r| line("small", &r.percent).0)
        .max()
        .unwrap_or(0);
    let meter_need = if p.meter.is_empty() {
        0
    } else {
        label_w + share_w + 2 * gap + px(72.)
    };
    let mut width = most.min(head_need.max(lead + widest).max(meter_need) + 2 * left);
    let right = width - left;
    let inner = right - left;
    let start = left + lead;
    let chip_w = chip_w.min(inner / 2);
    let title_w = title_width.min(right - start - if chip { after + chip_w } else { 0 });
    let (baseline, x_height) = m.metrics("name");
    let middle = baseline - x_height / 2.;
    let mut low = 0.min(round(middle - f64::from(mark) / 2.));
    let mut high = title_h.max(round(middle + f64::from(mark) / 2.));
    let chip_top = round(middle - f64::from(chip_h) / 2.);
    let mut words_top = 0;
    if chip {
        words_top = round(baseline - m.metrics("chip").0);
        low = low.min(chip_top).min(words_top);
        high = high.max(chip_top + chip_h).max(words_top + chip_text_h);
    }
    let top = pad - low;
    let mut items = vec![
        object([
            ("kind", "halo".into()),
            ("cx", (f64::from(left) + f64::from(mark) / 2.).into()),
            ("cy", (f64::from(top) + middle).into()),
            ("state", light.into()),
            (
                "radius",
                ((dot + GLOW.at("reach_of_radius").f() * dot) * scale).into(),
            ),
            ("sweep_reach", 0.0.into()),
        ]),
        label(
            [start, top, start + title_w, top + title_h],
            "name",
            &p.title,
            "ink",
            false,
            "left",
        ),
    ];
    if chip {
        let x = start + title_w + after;
        let r = [x, top + chip_top, x + chip_w, top + chip_top + chip_h];
        items.push(object([
            ("kind", "chip".into()),
            ("rect", array(r)),
            ("tone", "accent".into()),
        ]));
        let y = top + words_top;
        items.push(label(
            [x + chip_pad, y, x + chip_w - chip_pad, y + chip_text_h],
            "chip",
            &p.edition,
            "accent",
            false,
            "center",
        ));
    }
    let mut y = top + high;
    if !lines.is_empty() {
        y += small
    }
    for line in lines {
        if line.len() == 1 && line[0].width > right - start {
            let run = &line[0];
            let h = m.size("body", run.words, right - start, true).1;
            items.push(label(
                [start, y, right, y + h],
                "body",
                run.words,
                run.colour,
                true,
                "left",
            ));
            y += h;
            continue;
        }
        let mut x = start;
        for run in line {
            items.push(label(
                [x, y, right.min(x + run.width), y + line_h],
                "body",
                run.words,
                run.colour,
                false,
                "left",
            ));
            x += run.width
        }
        y += line_h;
    }
    if !p.meter.is_empty() {
        let h = line("small", "Ag").1;
        let col = label_w.min(label_limit(inner, gap, px(72.), share_w));
        let bar = px(6.).max(2);
        for (i, row) in p.meter.iter().enumerate() {
            y += if i == 0 { gap } else { small };
            items.push(label(
                [left, y, left + col, y + h],
                "small",
                &row.label,
                "muted",
                false,
                "left",
            ));
            let t = y + (h - bar).div_euclid(2);
            items.push(object([
                ("kind", "meter".into()),
                (
                    "rect",
                    array([left + col + gap, t, right - share_w - gap, t + bar]),
                ),
                ("fraction", row.fraction.into()),
                ("low", row.low.into()),
            ]));
            items.push(label(
                [right - share_w, y, right, y + h],
                "small",
                &row.percent,
                if row.low { "warning" } else { "ink" },
                false,
                "right",
            ));
            y += h;
        }
    }
    y += pad;
    if let Some(look) = day
        && let Some(focus) = SCENE_FOCUS.find(look)
    {
        let edge = 1.max(px(1.));
        let unit = f64::from(y - 2 * edge) / SCENE_HEIGHT.f();
        let focal = SCENE_WIDTH.f() - focus.f();
        width = right
            + px(WIDE.at("gap").f())
            + px(2.)
            + px(WIDE.at("fade").f()) / 2
            + (focal * unit).ceil() as i32
            + edge;
        let band = [edge, edge, width - edge, y - edge].map(|n| Num::I(n.into()));
        if let Ok(Some(b)) = days::day_band(
            look,
            &|n| Num::I(px(n.f()).into()),
            band,
            Num::I(right.into()),
        ) {
            items.push(object([
                ("kind", "scene".into()),
                ("scene", look.into()),
                ("rect", array(b.rect.map(|n| n.f() as i32))),
                ("unit", b.unit.into()),
                ("scene_shown", b.scene_shown.into()),
                ("fade", array([b.fade.0.f() as i32, b.fade.1.f() as i32])),
            ]));
        }
    }
    let card = [0, 0, width, y];
    items.insert(
        0,
        object([
            ("kind", "card".into()),
            ("rect", array(card)),
            ("radius", px(RADII.at("card").f()).into()),
            ("corner", "card".into()),
        ]),
    );
    if rtl {
        for item in &mut items {
            set(item, "mirrored", true);
            let r = rect(item, "rect");
            if matches!(get(item, "rect"), Value::Array(_)) {
                set(item, "rect", array(across(r, width)))
            }
            if let Some(cx) = number(get(item, "cx")) {
                set(item, "cx", f64::from(width) - cx)
            }
            match text(item, "align") {
                "left" => set(item, "align", "right"),
                "right" => set(item, "align", "left"),
                _ => {}
            }
        }
    }
    Plan {
        scale,
        rtl,
        size: [width, y],
        card,
        items,
        targets: vec![],
    }
}

fn label_limit(inner: i32, gap: i32, bar: i32, share: i32) -> i32 {
    let third = inner / 3;
    if crate::words::tip_pools() {
        let room = inner
            .saturating_sub(gap.saturating_mul(2))
            .saturating_sub(bar)
            .saturating_sub(share);
        third.max(room)
    } else {
        third
    }
}

#[test]
fn product_tip_label_space() {
    let enabled = matches!(car_brand::product_text!(tip_pools, ""), "yes");
    assert_eq!(label_limit(300, 8, 72, 62), if enabled { 150 } else { 100 });
    assert_eq!(label_limit(180, 8, 72, 62), 60);
}
