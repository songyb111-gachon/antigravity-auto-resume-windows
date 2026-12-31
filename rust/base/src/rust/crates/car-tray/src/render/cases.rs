use super::*;
use crate::{
    card, menu, popup, tip,
    words::{self, Parts, Row, flag},
};
use car_surface::wire::PopupView;
use car_ui::{
    access::Act,
    clock::{Clock, Motion, PRESS, TRANSITION},
    controls::{Input, Key, Where},
};

pub(super) fn popup_plan(task: &Value, m: &dyn Measure) -> Answer<popup::layout::Layout> {
    let view = PopupView::read(get(task, "vm").clone()).ok_or("popup view")?;
    Ok(popup::layout::layout(
        &view,
        scale(task)?,
        text(task, "locale"),
        m,
    ))
}
fn tray_words(task: &Value) -> Value {
    let edition = text(task, "edition");
    let p = words::parts(
        get(task, "snapshot"),
        get(task, "strings"),
        number(get(task, "now")).unwrap_or_default(),
        edition,
    );
    let meter_line = p
        .meter
        .iter()
        .map(|row| row.text.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let rows = p
        .meter
        .iter()
        .map(|row| {
            object([
                ("label", row.label.as_str().into()),
                ("percent", row.percent.as_str().into()),
                ("text", row.text.as_str().into()),
                ("fraction", row.fraction.into()),
                ("low", row.low.into()),
            ])
        })
        .collect();
    let parts = object([
        ("title", p.title.as_str().into()),
        (
            "edition",
            if matches!(edition, "" | "standard") {
                Value::Null
            } else {
                p.edition.as_str().into()
            },
        ),
        (
            "line",
            Value::Array(
                p.line
                    .iter()
                    .map(|(t, clock)| tuple([t.as_str().into(), (*clock).into()]))
                    .collect(),
            ),
        ),
        ("meter", Value::Array(rows)),
    ]);
    object([
        ("parts", parts),
        ("joined", p.joined().into()),
        ("tooltip", p.tooltip().into()),
        (
            "meter_line",
            if meter_line.is_empty() {
                Value::Null
            } else {
                meter_line.into()
            },
        ),
    ])
}
#[test]
fn tray_words_leave_the_unnamed_edition_and_missing_meter_null() {
    let task = decode(
        r#"{"surface":"tray_words","edition":"standard","snapshot":{"waiting":1,"next_at":61},"now":1}"#,
    );
    let answer = tray_words(&task);
    let parts = get(&answer, "parts");
    assert_eq!(get(parts, "edition"), &Value::Null);
    assert_eq!(get(&answer, "meter_line"), &Value::Null);
    assert_eq!(at(at(get(parts, "line"), 1), 1), &Value::Bool(true));
    assert_eq!(text(&answer, "joined"), text(&answer, "tooltip"));
}
pub(super) fn tip_plan(task: &Value, m: &dyn Measure) -> Answer<Plan> {
    let p = get(task, "parts");
    let day = text(task, "day");
    let parts = Parts {
        title: text(p, "title").into(),
        edition: text(p, "edition").into(),
        line: list(get(p, "line"))
            .iter()
            .map(|pair| {
                (
                    string(at(pair, 0)).into(),
                    car_machine::pyval::truthy(at(pair, 1)),
                )
            })
            .collect(),
        meter: list(get(p, "meter"))
            .iter()
            .map(|r| Row {
                label: text(r, "label").into(),
                percent: text(r, "percent").into(),
                text: text(r, "text").into(),
                fraction: number(get(r, "fraction")).unwrap_or_default(),
                low: flag(r, "low"),
            })
            .collect(),
    };
    Ok(tip::layout(
        &parts,
        text(task, "light"),
        scale(task)?,
        text(task, "locale"),
        (!day.is_empty()).then_some(day),
        m,
    ))
}

pub(super) fn plan(task: &Value, m: &dyn Measure) -> Answer<Value> {
    match text(task, "surface") {
        "host_surfaces" => host_case::plan(task),
        "tray_place" => placement::plan(task),
        "tray_words" => Ok(tray_words(task)),
        "popup" => Ok(popup_plan(task, m)?.json()),
        "card" => Ok(object([(
            "plan",
            card::layout(get(task, "vm"), scale(task)?, m).ok_or("card view")?,
        )])),
        "menu" => menu_case(task, m),
        "tip" => {
            let p = tip_plan(task, m)?;
            let anchors = each(get(task, "anchors"), |a| {
                tip::anchor(bounds(at(a, 0)), point(at(a, 1)), point(at(a, 2)))
                    .map_or(Value::Null, array)
            });
            Ok(object([
                ("plan", p.json(true)),
                ("text", tip::tip_text(&p).into()),
                ("anchors", anchors),
            ]))
        }
        "place" => Ok(place(task)),
        "card_life" => model::life(task),
        "card_room" => model::room(task),
        "icon" => model::icon_case(task),
        "bidi" => Ok(each(get(task, "texts"), |s| {
            if matches!(s, Value::Str(_)) {
                car_words::l10n::first_strong(s).map_or(Value::Null, |c| c.to_string().into())
            } else {
                Value::Null
            }
        })),
        "days" => geometry::day(task),
        "shape" => geometry::corners(task),
        "paint" => geometry::paint(task, m),
        "popup_motion" => Ok(motion(task)),
        other => Err(format!("no surface {other}")),
    }
}
fn place(task: &Value) -> Value {
    let places = each(get(task, "places"), |a| {
        let (w, h) = point(at(a, 0)).unwrap_or_default();
        let (x, y, edge) = car_surface::popup::placement::place(
            (w.into(), h.into()),
            bounds(at(a, 1)).unwrap().map(i64::from),
            bounds(at(a, 2)).unwrap().map(i64::from),
            bounds(at(a, 3)).map(|r| r.map(i64::from)),
            point(at(a, 4)).map(|(x, y)| (x.into(), y.into())),
            n(at(a, 5)).into(),
        );
        tuple([x.into(), y.into(), edge.into()])
    });
    let targets = get(task, "targets");
    let order = each(targets, |pair| at(pair, 0).clone());
    let hits = each(get(task, "points"), |p| {
        list(targets)
            .iter()
            .find(|t| contains(bounds(at(t, 1)).unwrap(), point(p).unwrap()))
            .map_or(Value::Null, |t| at(t, 0).clone())
    });
    let focus = each(get(task, "currents"), |k| {
        tuple(
            [false, true]
                .map(|back| popup::next(list(&order), Some(k), back).unwrap_or(Value::Null)),
        )
    });
    object([
        ("places", places),
        ("hits", hits),
        ("order", order),
        ("focus", focus),
    ])
}
fn idx(i: Option<usize>) -> Value {
    i.map_or(Value::Null, |i| (i as u64).into())
}
fn menu_case(task: &Value, m: &dyn Measure) -> Answer<Value> {
    let mut answer = object([]);
    let raw = list(get(task, "entries"));
    let entries = if flag(task, "numbered") {
        let mut actions = vec![];
        let rows = menu::numbered(raw, &mut actions);
        set(&mut answer, "numbered", Value::Array(rows.clone()));
        set(
            &mut answer,
            "actions",
            Value::Array(
                actions
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| tuple([((i + 1) as u64).into(), a]))
                    .collect(),
            ),
        );
        rows
    } else {
        raw.to_vec()
    };
    let scale = scale(task)?;
    let p = menu::layout(
        &entries,
        scale,
        text(task, "locale"),
        m,
        number(get(task, "max_width")).map(|n| n as i32),
    );
    let mut control = menu::control(&entries, "", m, scale);
    set(&mut answer, "plan", p.json(false));
    for (name, child) in [("places", false), ("besides", true)] {
        let v = each(get(task, name), |a| {
            let r = at(a, 0);
            let anchor = bounds(r)
                .or_else(|| point(r).map(|(x, y)| [x, y, x, y]))
                .unwrap();
            let (x, y) = menu::place(&control, &p, bounds(at(a, 1)).unwrap(), anchor, child);
            array([x, y])
        });
        set(&mut answer, name, v)
    }
    let clock = Clock::new(Motion::Nothing);
    let mut step = |current: &Value, key| {
        control.show(&clock, false);
        if let Some(i) = number(current) {
            control.perform(&clock, i as usize, Act::Focus);
        }
        control.handle(
            Where {
                clock: &clock,
                rect: Default::default(),
                scale: scale as f32,
                flow: menu::flow(&p),
            },
            Input::KeyDown(key),
        );
        idx(control.current())
    };
    set(
        &mut answer,
        "steps",
        each(get(task, "currents"), |c| {
            tuple([step(c, Key::Down), step(c, Key::Up)])
        }),
    );
    set(
        &mut answer,
        "ends",
        tuple([step(&Value::Null, Key::Home), step(&Value::Null, Key::End)]),
    );
    set(
        &mut answer,
        "letters",
        each(get(task, "letters"), |a| {
            let current = number(at(a, 0)).map(|n| n as usize);
            let (i, unique) = string(at(a, 1))
                .chars()
                .next()
                .map_or((current, false), |ch| menu::letter(&control, current, ch));
            tuple([idx(i), unique.into()])
        }),
    );
    let mut items = vec![];
    for i in &p.items {
        let rule = text(i, "kind") == "rule";
        let enabled = flag(i, "enabled");
        let mut states = vec![];
        if flag(i, "checked") {
            states.push("checked")
        }
        if flag(i, "submenu") {
            states.push("haspopup")
        }
        if enabled {
            states.push("focusable");
            if number(get(i, "index")) == number(get(task, "selected")) {
                states.extend(["focused", "hot"])
            }
        } else if !rule {
            states.push("unavailable")
        }
        states.sort_unstable();
        items.push(object([
            ("role", if rule { "separator" } else { "menuitem" }.into()),
            ("name", text(i, "text").into()),
            ("value", Value::Null),
            ("description", Value::Null),
            (
                "states",
                Value::Array(states.into_iter().map(Value::from).collect()),
            ),
            ("rect", get(i, "rect").clone()),
            (
                "target",
                if enabled {
                    get(i, "index").clone()
                } else {
                    Value::Null
                },
            ),
            (
                "action",
                if enabled {
                    words::say(get(task, "strings"), "popup.a11y_press", "").into()
                } else {
                    Value::Null
                },
            ),
        ]))
    }
    set(&mut answer, "accessible", Value::Array(items));
    Ok(answer)
}

// SurfaceRender's four sample switches include a new switch and
// a stale glide. The result describes segments, even if time has passed.
fn next_glides(ms: f64, animate: bool, opened: bool) -> Value {
    let mut out = object([]);
    if !animate {
        return out;
    }
    let previous = [("a", false), ("b", false), ("c", true)];
    let running = [("a", [0., 0., 1.]), ("c", [0., 1., 0.])];
    for (key, checked) in [("a", true), ("b", false), ("c", true), ("d", false)] {
        let end = if checked { 1. } else { 0. };
        let old = running.iter().find(|r| r.0 == key).map(|r| r.1);
        let segment = if let Some(seg) = old.filter(|s| s[2] == end) {
            seg
        } else if opened && previous.contains(&(key, !checked)) {
            let begin = old.map_or(1. - end, |[start, from, to]| {
                from + (to - from) * car_brand::ease((ms - start) / TRANSITION.as_millis() as f64)
            });
            [ms, begin, end]
        } else {
            continue;
        };
        set(&mut out, key, tuple(segment.map(Value::from)))
    }
    out
}
fn motion(task: &Value) -> Value {
    let moments = list(get(task, "moments"));
    let mut halos = vec![];
    for state in list(get(task, "states")) {
        for design in list(get(task, "designs")) {
            for held in [false, true] {
                for t in moments {
                    let g = car_brand::light::glow(
                        Some(string(state)),
                        number(t).unwrap(),
                        held,
                        Some(string(design)),
                    )
                    .ok()
                    .flatten();
                    halos.push(g.map_or(Value::Null, |g| {
                        object([
                            ("dim", g.dim.into()),
                            ("opacity", g.opacity.into()),
                            ("spread", g.spread.into()),
                            ("arc", g.arc.map_or(Value::Null, |a| a.f().into())),
                        ])
                    }))
                }
            }
        }
    }
    let mut openings = vec![];
    let mut closings = vec![];
    let mut faces = vec![];
    let mut glides = vec![];
    let mut next = vec![];
    for v in moments {
        let ms = number(v).unwrap();
        let (alpha, y, moving) = popup::opening(
            std::time::Duration::from_secs_f64(ms.max(0.) / 1000.),
            2.,
            false,
        );
        openings.push(tuple([i32::from(alpha).into(), y.into(), (!moving).into()]));
        let press = PRESS.as_millis() as f64;
        let length = TRANSITION.as_millis() as f64;
        closings.push(tuple([
            round(200. * (1. - car_brand::ease(ms / press))).into(),
            (ms >= press).into(),
        ]));
        faces.push(tuple([
            car_brand::ease((ms - 5.) / press).into(),
            (ms >= 5. + press).into(),
        ]));
        glides.push(tuple([
            (0.25 + 0.75 * car_brand::ease((ms - 10.) / length)).into(),
            (ms >= 10. + length).into(),
        ]));
        for animate in [true, false] {
            for opened in [true, false] {
                next.push(next_glides(ms, animate, opened));
            }
        }
    }
    let lengths = Value::Array(
        (0..16)
            .map(|i| {
                Value::from(crate::draw::face_length(i / 4 == 2, i % 4 == 2).as_millis() as u64)
            })
            .collect(),
    );
    object([
        ("halos", Value::Array(halos)),
        ("openings", Value::Array(openings)),
        ("closings", Value::Array(closings)),
        ("faces", Value::Array(faces)),
        ("glides", Value::Array(glides)),
        ("next", Value::Array(next)),
        ("lengths", lengths),
    ])
}
