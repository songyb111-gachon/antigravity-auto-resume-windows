//! PopupLayout in physical pixels. The same ordered targets drive hit tests,
//! keyboard traversal, accessibility and the surface job.
use crate::{plan::*, tip::label, wire::*};
use car_brand::{
    data::Num,
    days,
    tables_gen::{GLOW, LAYOUT, RADII, SPACING},
};
use car_machine::json::Value;
use car_surface::wire::PopupView;

#[derive(Debug)]
pub struct Layout {
    pub plan: Plan,
    pub keys: Vec<Value>,
    pub rows: Vec<(Value, BoxPx)>,
}
impl Layout {
    pub fn json(&self) -> Value {
        let mut v = self.plan.json(true);
        let pair = |(k, r): (&Value, BoxPx)| Value::Array(vec![k.clone(), array(r)]);
        set(
            &mut v,
            "targets",
            Value::Array(
                self.plan
                    .targets
                    .iter()
                    .map(|&(i, r)| pair((&self.keys[i], r)))
                    .collect(),
            ),
        );
        set(
            &mut v,
            "rows",
            Value::Array(self.rows.iter().map(|(k, r)| pair((k, *r))).collect()),
        );
        v
    }
    pub fn hit(&self, point: (i32, i32)) -> Option<Value> {
        self.plan.hit(point).map(|i| self.keys[i].clone())
    }
}
fn item(kind: &str, r: BoxPx) -> Value {
    object([("kind", kind.into()), ("rect", array(r))])
}
fn string(v: &Value) -> &str {
    if let Value::Str(s) = v {
        s.as_str().unwrap_or("")
    } else {
        ""
    }
}
fn share(room: i32, needs: &[i32]) -> Vec<i32> {
    let sum: i32 = needs.iter().sum();
    if sum > room {
        return needs.iter().map(|n| room * n / sum).collect();
    }
    let mut out = needs.to_vec();
    let mut left = room;
    let mut free = needs.len() as i32;
    let mut sorted = needs.to_vec();
    sorted.sort_unstable();
    for &n in sorted.iter().rev() {
        if n <= left / free {
            for w in &mut out {
                *w = (*w).max(left / free)
            }
            break;
        }
        left -= n;
        free -= 1;
    }
    out
}
fn pieces(s: &str) -> Vec<&str> {
    let mut out = vec![];
    for w in s
        .split(car_machine::pytext::is_space)
        .filter(|s| !s.is_empty())
    {
        if w.chars()
            .any(|c| matches!(c as u32,0x2e80..=0x9fff|0xf900..=0xfaff|0xff00..=0xffef))
        {
            for (i, c) in w.char_indices() {
                out.push(&w[i..i + c.len_utf8()])
            }
        } else {
            out.push(w)
        }
    }
    if out.is_empty() {
        out.push("")
    }
    out
}
pub(crate) fn lines(m: &dyn Measure, role: &str, s: &str, width: i32) -> String {
    let mut out = vec![];
    let mut line = String::new();
    for w in s.split(' ') {
        if line.is_empty() {
            line.push_str(w);
            continue;
        }
        let next = format!("{line} {w}");
        if m.size(role, &next, width, false).0 <= width {
            line = next
        } else {
            out.push(line);
            line = w.to_owned()
        }
    }
    out.push(line);
    if out.iter().any(|l| m.size(role, l, width, false).0 > width) {
        s.to_owned()
    } else {
        out.join("\n")
    }
}
pub fn layout(view: &PopupView, scale: f64, locale: &str, m: &dyn Measure) -> Layout {
    let size = |role: &str, s: &str, width: i32, wrap: bool| {
        if wrap && locale == "ko" {
            m.size(role, &lines(m, role, s, width), width, true)
        } else {
            m.size(role, s, width, wrap)
        }
    };
    let px = |n: f64| round(scale * n);
    let sp = |k| px(SPACING.at(k).f());
    let dim = |k| px(LAYOUT.at(k).f());
    let (pad, mid, gap, margin) = (sp("l"), sp("m"), sp("s"), px(20.));
    let width = px(360.) - 2 * mid + 2 * margin;
    let left = margin + pad;
    let right = width - left;
    let inner = right - left;
    let mut y = left;
    let mark = px(22.);
    let start = left + mark + px(SPACING.at("s").f() + 2.);
    let word = |key: &str| view.as_map().get(key).map(string).unwrap_or("");
    let title = word("title");
    let state = word("state_text");
    let (tw, th) = size("title", title, right - start, false);
    let (sw, sh) = size("state", state, right - start, true);
    let h = mark.max(th + sh);
    let top = y + (h - th - sh) / 2;
    let tone = match word("state") {
        "monitoring" | "checking" | "recovering" => "accent",
        "waiting" => "waiting",
        "paused" => "paused",
        "attention" => "warning",
        _ => "ink",
    };
    let mut items = vec![
        object([
            ("kind", "halo".into()),
            ("cx", (left as f64 + mark as f64 / 2.).into()),
            ("cy", (y as f64 + h as f64 / 2.).into()),
            ("state", word("light").into()),
            (
                "radius",
                ((4.5 + GLOW.at("reach_of_radius").f() * 4.5) * scale).into(),
            ),
            (
                "sweep_reach",
                (mark as f64 / 2. + gap as f64).min(h as f64 / 2.).into(),
            ),
        ]),
        item("title_press", [start, top, start + tw, top + th]),
        label(
            [start, top, right, top + th],
            "title",
            title,
            "ink",
            false,
            "left",
        ),
        label(
            [start, top + th, right, top + th + sh],
            "state",
            state,
            tone,
            true,
            "left",
        ),
    ];
    y += h + mid;
    let scene = word("scene");
    let edge = px(1.).max(1);
    if !scene.is_empty()
        && let Ok(Some(b)) = days::day_band(
            scene,
            &|n| Num::I(px(n.f()).into()),
            [
                margin + edge,
                margin + edge,
                width - margin - edge,
                y - px(2.),
            ]
            .map(|n| Num::I(n.into())),
            Num::I((start + tw.max(sw)).into()),
        )
    {
        items.push(object([
            ("kind", "scene".into()),
            ("scene", scene.into()),
            ("rect", array(b.rect.map(|n| n.f() as i32))),
            ("unit", b.unit.into()),
            ("scene_shown", b.scene_shown.into()),
            ("fade", array([b.fade.0.f() as i32, b.fade.1.f() as i32])),
        ]));
    }
    let available = inner - 4 * mid;
    let pairs: Vec<_> = view
        .counts()
        .unwrap_or_default()
        .iter()
        .filter_map(|pair| match list(pair) {
            [a, b] => Some((string(a), string(b))),
            _ => None,
        })
        .collect();
    let needs: Vec<_> = pairs
        .iter()
        .map(|&(a, b)| {
            pieces(a)
                .into_iter()
                .map(|w| size("label", w, available, false).0)
                .fold(size("value", b, available, false).0, i32::max)
        })
        .collect();
    let cols = share(available, &needs);
    let (mut lh, mut vh) = (0, 0);
    for (&(a, b), &w) in pairs.iter().zip(&cols) {
        lh = lh.max(size("label", a, w, true).1);
        vh = vh.max(size("value", b, w, false).1)
    }
    let mut x = left + mid;
    let bottom = y + mid * 2 + lh + px(2.) + vh;
    items.push(item("well", [left, y, right, bottom]));
    y += mid;
    for (i, (&(a, b), w)) in pairs.iter().zip(cols).enumerate() {
        if i > 0 {
            let rule = x - mid / 2;
            items.push(item("rule", [rule, y + px(2.), rule + edge, y + lh + vh]))
        }
        items.push(label(
            [x, y, x + w, y + lh],
            "label",
            a,
            "muted",
            true,
            "left",
        ));
        let t = y + lh + px(2.);
        items.push(label(
            [x, t, x + w, t + vh],
            "value",
            b,
            "ink",
            false,
            "left",
        ));
        x += w + mid;
    }
    y = bottom + mid;
    let mut targets = vec![];
    let mut keys = vec![];
    let mut rows = vec![];
    let focus = |r, key: &Value, corner: &str| {
        let mut f = item("focusable", r);
        set(&mut f, "target", key.clone());
        set(&mut f, "radius", px(RADII.at(corner).f()));
        set(&mut f, "corner", corner);
        f
    };
    for task in view.tasks().unwrap_or_default() {
        let id = get(task, "interruption_id");
        let key = Value::Array(vec!["check".into(), id.clone()]);
        let (x0, x1) = (left + mid, right - mid);
        let content = x1 - x0;
        let reason = text(task, "reason");
        let name = text(task, "name");
        let tone = text(task, "tone");
        let (cw, ch) = size("chip", reason, content, false);
        let cp = dim("chip_pad_x");
        let cw = (cw + 2 * cp).min(content / 2);
        let ch = ch.max(dim("chip_height"));
        let nw = content - cw - gap;
        let nh = size("name", name, nw, false).1;
        let line = nh.max(ch);
        let nt = y + mid + (line - nh) / 2;
        let ct = y + mid + (line - ch) / 2;
        let status = text(task, "status");
        let st = y + mid + line + px(2.);
        let sh = size("small", status, content, true).1;
        let t = st + sh + gap + px(2.);
        let tx = x1 - dim("switch_width");
        let height = dim("switch_height");
        let end = tx - px(10.);
        let check = text(task, "check_label");
        let h = size("body", check, end - x0, true).1;
        let body = size("body", "Ag", content, false).1;
        let lt = t + ((height - body) / 2).max(0);
        let tt = t + (h - body).max(0) + ((body - height) / 2).max(0);
        let end_y = (tt + height).max(lt + h);
        let d = px(4.);
        let hit = [x0 - d, t - d, x1 + d, end_y + d];
        let row = [left, y, right, end_y + mid];
        items.push(item("panel", row));
        items.push(label(
            [x0, nt, x0 + nw, nt + nh],
            "name",
            name,
            "ink",
            false,
            "left",
        ));
        let mut chip = item("chip", [x1 - cw, ct, x1, ct + ch]);
        set(&mut chip, "tone", tone);
        items.push(chip);
        items.push(label(
            [x1 - cw + cp, ct, x1 - cp, ct + ch],
            "chip",
            reason,
            tone,
            false,
            "center",
        ));
        items.push(label(
            [x0, st, x1, st + sh],
            "small",
            status,
            "muted",
            true,
            "left",
        ));
        let mut body = label([x0, lt, end, lt + h], "body", check, "ink", true, "left");
        set(&mut body, "target", key.clone());
        items.push(body);
        let mut track = item("switch", [tx, tt, x1, tt + height]);
        for k in ["checked", "busy"] {
            set(&mut track, k, get(task, k).clone())
        }
        set(&mut track, "target", key.clone());
        items.push(track);
        items.push(focus(hit, &key, "small"));
        targets.push((keys.len(), hit));
        keys.push(key);
        rows.push((id.clone(), row));
        y = row[3] + gap;
    }
    let quiet = if word("error").is_empty() {
        word("empty")
    } else {
        word("error")
    };
    for (s, role, inset, align, bg) in [
        (word("more"), "small", 0, "center", ""),
        (quiet, "body", pad, "center", "well"),
        (word("zero_note"), "small", 0, "left", ""),
        (word("observe_note"), "small", 0, "left", ""),
        (word("usage_note"), "small", 0, "left", ""),
        (word("notice"), "small", gap, "left", "note"),
    ] {
        if s.is_empty() {
            continue;
        }
        let h = size(role, s, inner - 2 * inset, true).1;
        let bottom = y + h + 2 * inset;
        let warning = bg == "note";
        if !bg.is_empty() {
            let mut b = item(bg, [left, y, right, bottom]);
            if warning {
                set(&mut b, "tone", "warning")
            }
            items.push(b)
        }
        items.push(label(
            [left + inset, y + inset, right - inset, bottom - inset],
            role,
            s,
            if warning { "warning" } else { "muted" },
            true,
            align,
        ));
        y = bottom + gap;
    }
    y += sp("xs");
    let half = (inner - gap) / 2;
    let labels = [word("toggle_text"), word("dashboard_text")];
    let wrap = labels
        .iter()
        .map(|s| size("button", s, inner, false).0)
        .max()
        .unwrap()
        + 2 * mid
        > half;
    for (i, s) in labels.into_iter().enumerate() {
        let primary = i == 1;
        let key = Value::Array(vec![if primary { "dashboard" } else { "toggle" }.into()]);
        let (x, r) = if wrap {
            (left, right)
        } else if primary {
            (right - half, right)
        } else {
            (left, left + half)
        };
        let bh = dim("button_height");
        let (h, lh) = if wrap {
            let h = size("button", s, inner - 2 * mid, true).1;
            (bh.max(h + 2 * gap), h)
        } else {
            (bh, bh)
        };
        let bounds = [x, y, r, y + h];
        let mut b = item("button", bounds);
        set(&mut b, "primary", primary);
        set(&mut b, "busy", !primary && view.toggle_busy() == Some(true));
        set(&mut b, "target", key.clone());
        items.push(b);
        let t = y + (h - lh) / 2;
        let mut l = label(
            [x + mid, t, r - mid, t + lh],
            "button",
            s,
            if primary { "on_accent" } else { "ink" },
            wrap,
            "center",
        );
        set(&mut l, "target", key.clone());
        items.push(l);
        items.push(focus(bounds, &key, "control"));
        targets.push((keys.len(), bounds));
        keys.push(key);
        if primary {
            y += h
        } else if wrap {
            y += h + gap
        }
    }
    y += pad;
    let card = [margin, margin, width - margin, y];
    let mut base = item("card", card);
    set(&mut base, "radius", px(RADII.at("card").f()));
    set(&mut base, "corner", "card");
    items.insert(0, base);
    let rtl = car_words::l10n::right_to_left(locale);
    if rtl {
        for i in &mut items {
            set(i, "mirrored", true);
            if let Some(cx) = number(get(i, "cx")) {
                set(i, "cx", width as f64 - cx)
            } else {
                let r = rect(i, "rect");
                set(i, "rect", array(across(r, width)))
            }
            if text(i, "align") == "left" {
                set(i, "align", "right")
            }
        }
        for (_, r) in &mut targets {
            *r = across(*r, width)
        }
        for (_, r) in &mut rows {
            *r = across(*r, width)
        }
    }
    Layout {
        plan: Plan {
            scale,
            rtl,
            size: [width, y + margin],
            card,
            items,
            targets,
        },
        keys,
        rows,
    }
}

/// Keep the opening scale until a larger view would put controls out of reach.
pub(super) fn fitted(
    fit: &mut Option<f64>,
    base: f64,
    text: f64,
    room: [i32; 2],
    make: impl Fn(f64) -> Layout,
) -> Layout {
    let mut scale = fit.unwrap_or(base);
    let mut layout = make(scale);
    let ratio = |[w, h]: [i32; 2]| (room[0] as f64 / w as f64).min(room[1] as f64 / h as f64);
    if fit.is_none() {
        scale = base * text.min(ratio(layout.plan.size)).max(1.);
        if scale > base {
            layout = make(scale);
        }
    }
    let floor = base * 0.25;
    while scale > floor && ratio(layout.plan.size) < 1. {
        scale = (scale * ratio(layout.plan.size))
            .min(scale - 0.01)
            .max(floor);
        layout = make(scale);
    }
    *fit = Some(scale);
    layout
}
