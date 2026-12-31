//! Tray commands, MenuPlan and the adapter shared with row menus.
use crate::{
    plan::*,
    wire::{Action, get, number, object, text},
    words::{self, flag, paused, say},
};
use car_brand::{elevation, tables_gen::SPACING};
use car_machine::json::Value;
use car_ui::{
    layout::Flow,
    menu::{Action as Command, Item, Menu},
};

pub fn items(
    snapshot: &Value,
    catalog: &Value,
    now: f64,
    pending: bool,
    popup: bool,
) -> Vec<Value> {
    let tip = words::parts(snapshot, catalog, now, "").tooltip();
    let status = tip.split_once('\n').map_or(tip.as_str(), |(_, s)| s);
    let item = |id: i32, s: String| {
        object([
            ("id", id.into()),
            ("text", s.into()),
            ("enabled", (id != 0).into()),
            ("checked", false.into()),
        ])
    };
    let word = |key, fallback| say(catalog, key, fallback);
    let mut result = vec![
        item(0, status.into()),
        Value::Null,
        item(1, word("menu.open", "Open Dashboard")),
    ];
    if popup {
        result.push(item(6, word("menu.open_popup", "Open the popup")))
    }
    let count = |k| match get(snapshot, k) {
        Value::Bool(b) => i64::from(*b),
        Value::Str(s) => s
            .as_str()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or_default(),
        n => number(n).unwrap_or_default() as i64,
    };
    let waiting = count("waiting").saturating_add(count("running"));
    if pending && waiting != 0 {
        result.push(item(
            4,
            word("menu.pending", "Show what is waiting ({n})").replace("{n}", &waiting.to_string()),
        ))
    }
    // Before the first reading, and while the state cannot be read, there is nothing to pause or resume. A reading that
    // does not name it is of a watcher that is on.
    let known = match snapshot {
        Value::Object(read) => read
            .get("enabled")
            .is_none_or(|enabled| matches!(enabled, Value::Bool(_))),
        _ => false,
    };
    if known && !flag(snapshot, "unavailable") && !flag(snapshot, "unread") {
        result.push(item(
            2,
            if paused(snapshot) {
                word("menu.resume", "Resume recovery")
            } else {
                word("menu.pause", "Pause recovery")
            },
        ));
    }
    let armed = match get(snapshot, "power_armed") {
        old @ Value::Object(_) => text(old, "action"),
        _ => text(snapshot, "power_armed"),
    };
    let fallback = match armed {
        "sleep" => "Don't sleep after recoveries",
        "hibernate" => "Don't hibernate after recoveries",
        "shut_down" => "Don't shut down after recoveries",
        _ => "",
    };
    if !fallback.is_empty() {
        result.push(item(
            5,
            say(catalog, &format!("menu.power_off.{armed}"), fallback),
        ))
    }
    result.extend([Value::Null, item(3, word("menu.stop", "Stop the watcher"))]);
    result
}

pub fn action(id: u32, was_paused: bool, nonce: &Value) -> Option<Action> {
    Some(match id {
        1 | 4 => Action::Dashboard {
            page: if id == 4 {
                "pending".into()
            } else {
                Value::Null
            },
            row: Value::Null,
        },
        2 => Action::Toggle(was_paused),
        3 => Action::Stop,
        5 => Action::DisarmPower(nonce.clone()),
        _ => return None, // 6 opens locally. Zero and other ids do nothing.
    })
}
pub fn numbered(entries: &[Value], actions: &mut Vec<Value>) -> Vec<Value> {
    entries
        .iter()
        .map(|raw| {
            let mut entry = raw.clone();
            if matches!(raw, Value::Null) {
                return entry;
            }
            if flag(raw, "items") {
                set(&mut entry, "id", Value::Null);
                set(
                    &mut entry,
                    "items",
                    numbered(list(get(raw, "items")), actions),
                );
            } else {
                actions.push(if flag(raw, "enabled") {
                    get(raw, "action").clone()
                } else {
                    Value::Null
                });
                set(&mut entry, "id", actions.len() as u64);
                set(&mut entry, "items", Value::Null);
            }
            entry
        })
        .collect()
}
fn to_item(v: &Value) -> Item {
    if matches!(v, Value::Null) {
        return Item::rule();
    }
    let label = text(v, "text");
    let mut item = Item::new(
        label,
        number(get(v, "id")).map(|id| Command::Command(id as u32)),
    );
    item.enabled = flag(v, "enabled");
    item.marked = flag(v, "checked");
    item.children = list(get(v, "items")).iter().map(to_item).collect();
    item
}
pub fn control(entries: &[Value], title: &str, measure: &dyn Measure, scale: f64) -> Menu {
    let line = measure.size("body", "Ag", 10000, false).1;
    Menu::tray(
        title,
        entries.iter().map(to_item).collect(),
        line as f32 / scale as f32,
    )
}
fn reach() -> f64 {
    ["light", "dark"]
        .into_iter()
        .flat_map(|theme| elevation::listed(theme, "card").unwrap_or_default())
        .filter(|s| !s.inset)
        .map(|s| s.dx.f().abs().max(s.dy.f().abs()) + 1.5 * s.blur.f())
        .fold(0., f64::max)
        + 2.
}
pub fn layout(
    entries: &[Value],
    scale: f64,
    locale: &str,
    m: &dyn Measure,
    maximum: Option<i32>,
) -> Plan {
    let rtl = car_words::l10n::right_to_left(locale);
    let px = |dip: f64| round(scale * dip);
    let margin = px(reach());
    let pad = px(SPACING.at("xs").f());
    let gap = px(1.).max(1);
    let check = px(24.);
    let after = px(SPACING.at("l").f());
    let inset = px(SPACING.at("s").f());
    let rule = inset + gap;
    let measure = |s: &str| m.size("body", s, 10000, false);
    let h = measure("Ag").1 + 2 * pad;
    let widest = entries
        .iter()
        .filter(|v| !matches!(v, Value::Null))
        .map(|v| measure(text(v, "text")).0)
        .max()
        .unwrap_or(0);
    let mut inner = (px(160.) - 2 * pad).max(check + widest + after);
    if let Some(max) = maximum {
        inner = inner.min(max - 2 * margin - 2 * pad).max(check + 2 * after)
    }
    let left = margin + pad;
    let right = left + inner;
    let width = right + left;
    let turn = |r| if rtl { across(r, width) } else { r };
    let mut y = left;
    let mut items = Vec::new();
    let mut targets = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let index = Value::from(i as u64);
        if matches!(e, Value::Null) {
            let middle = y + inset / 2;
            let r = turn([left + inset, middle, right - inset, middle + gap]);
            items.push(object([
                ("kind", "rule".into()),
                ("index", index),
                ("rect", array(r)),
            ]));
            y += rule;
            continue;
        }
        y += gap;
        let r = turn([left, y, right, y + h]);
        let d = px(6.).max(check / 4);
        let (x, top) = (left + check / 2 - d / 2, y + h / 2 - d / 2);
        let mut row = object([
            ("kind", "item".into()),
            ("index", index),
            ("id", get(e, "id").clone()),
            ("text", get(e, "text").clone()),
            ("enabled", flag(e, "enabled").into()),
            ("checked", flag(e, "checked").into()),
            ("rect", array(r)),
            (
                "text_rect",
                array(turn([left + check, y, right - after, y + h])),
            ),
            ("dot", array(turn([x, top, x + d, top + d]))),
            ("align", if rtl { "right" } else { "left" }.into()),
            ("submenu", flag(e, "items").into()),
        ]);
        if flag(e, "items") {
            set(
                &mut row,
                "arrow",
                array(turn([right - after, y, right - pad, y + h])),
            )
        }
        if flag(e, "enabled") {
            targets.push((i, r))
        }
        items.push(row);
        y += h + gap;
    }
    Plan {
        rtl,
        scale,
        items,
        targets,
        size: [width, y + pad + margin],
        card: [margin, margin, right + pad, y + pad],
    }
}
pub fn flow(plan: &Plan) -> Flow {
    if plan.rtl {
        Flow::RightToLeft
    } else {
        Flow::LeftToRight
    }
}
/// W1c returns the card position. The layered window includes the shadow.
pub fn place(menu: &Menu, plan: &Plan, work: BoxPx, anchor: BoxPx, child: bool) -> (i32, i32) {
    let c = pixels(plan.card);
    let size = (c.w, c.h);
    let s = plan.scale as f32;
    let at = if child {
        menu.beside(pixels(work), pixels(anchor), size, flow(plan), s)
    } else {
        car_ui::menu::place(pixels(work), pixels(anchor), size, None, flow(plan), s)
    };
    (at.x - c.x, at.y - c.y)
}

/// A row menu can be remeasured while its old index is now a separator.
/// Start after that index even though the separator cannot itself receive focus.
pub fn letter(menu: &Menu, current: Option<usize>, key: char) -> (Option<usize>, bool) {
    if key.is_whitespace() {
        return (current, false);
    }
    let fold = |c: char| c.to_lowercase().collect::<String>().replace('\u{df}', "ss");
    let wanted = fold(key);
    let hits: Vec<_> = menu
        .items()
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            v.usable()
                && v.label
                    .trim_start()
                    .chars()
                    .next()
                    .is_some_and(|c| fold(c) == wanted)
        })
        .map(|(i, _)| i)
        .collect();
    match hits.as_slice() {
        [] => (current, false),
        [i] => (Some(*i), true),
        _ => (
            hits.iter()
                .copied()
                .find(|i| current.is_none_or(|x| *i > x))
                .or(Some(hits[0])),
            false,
        ),
    }
}
