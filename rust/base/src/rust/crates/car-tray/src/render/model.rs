//! The comparison tasks call the same card and icon models as the host.
use super::*;
use car_brand::tray_motion as icon;
use car_surface::notice_card as card;
fn pos(v: &Value) -> Option<Vec<i64>> {
    point(v).map(|(x, y)| vec![x.into(), y.into()])
}
fn t(v: &Value) -> f64 {
    number(v).unwrap_or_default()
}
pub(super) fn life(task: &Value) -> Answer<Value> {
    let mut running = None;
    let mut rows = vec![];
    for step in list(get(task, "steps")) {
        let cmd = string(at(step, 0));
        let now = t(at(step, 1));
        let arg = at(step, 2);
        let yes = |i| at(step, i) == &Value::Bool(true);
        let mut value = Value::Null;
        match cmd {
            "new" => {
                running = Some(card::CardMotion::new(
                    now,
                    if string(arg) == "inf" {
                        card::UNTIL_CLICKED
                    } else {
                        t(arg)
                    },
                    yes(3),
                    pos(at(step, 4)),
                ))
            }
            "entrance" => value = session::frame(card::entrance(now, yes(2))),
            "leaving" => value = card::leaving(now, t(arg), yes(3), t(at(step, 4)))?.into(),
            _ => {
                let m = running.as_mut().ok_or("card not started")?;
                match cmd {
                    "frame" => value = session::frame(m.frame(now)?),
                    "pause" => m.pause(now, yes(2))?,
                    "retire" => m.retire(now, yes(2))?,
                    "move" => m.move_to(now, pos(arg).ok_or("position")?, t(at(step, 3))),
                    "place" => {
                        value = m.place(now).map_or(Value::Null, |v| {
                            Value::Array(v.into_iter().map(Value::from).collect())
                        })
                    }
                    "moving" => value = m.moving(now).into(),
                    "wait" => value = m.wait_ms(now).map_or(Value::Null, Value::from),
                    "restart" => m.restart(now),
                    "delay" => m.delay(now),
                    _ => return Err(cmd.into()),
                }
            }
        }
        let mut row = vec![value];
        if let Some(m) = &running {
            row.extend([
                m.phase.into(),
                m.since.into(),
                if m.hold_left.is_infinite() {
                    "inf".into()
                } else {
                    m.hold_left.into()
                },
                m.from_alpha.into(),
                m.exit_ms.into(),
                m.paused.into(),
                m.is_final.into(),
            ])
        } else {
            row.resize(8, Value::Null)
        }
        rows.push(Value::Array(row))
    }
    Ok(Value::Array(rows))
}
fn shadows(s: &[card::FloatShadow]) -> Value {
    Value::Array(
        s.iter()
            .map(|v| {
                tuple([
                    v.dx.f().into(),
                    v.dy.f().into(),
                    v.blur.f().into(),
                    v.colour.clone().into(),
                    v.alpha.f().into(),
                ])
            })
            .collect(),
    )
}
pub(super) fn room(task: &Value) -> Answer<Value> {
    let depths = get(task, "depths");
    let mut looks = vec![];
    for theme in list(get(task, "themes")) {
        for design in list(get(task, "designs")) {
            let found = card::float_shadows(Some(string(theme)), Some(string(design)))?;
            looks.push(object([
                ("shadows", shadows(&found)),
                (
                    "at",
                    each(depths, |d| shadows(&card::shadow_at(&found, t(d)))),
                ),
                (
                    "margins",
                    each(get(task, "scales"), |s| {
                        card::shadow_margin(&found, t(s)).into()
                    }),
                ),
            ]));
        }
    }
    let stacks = each(get(task, "stacks"), |row| {
        let sizes: Vec<_> = list(at(row, 0))
            .iter()
            .filter_map(point)
            .map(|(x, y)| (x.into(), y.into()))
            .collect();
        let r = |i| bounds(at(row, i)).map(|b| b.map(i64::from));
        let (positions, edge) =
            card::stack_positions(&sizes, r(1).unwrap(), r(2).unwrap(), r(3), 12, 10);
        tuple([
            Value::Array(
                positions
                    .into_iter()
                    .map(|(x, y)| tuple([x.into(), y.into()]))
                    .collect(),
            ),
            edge.into(),
        ])
    });
    let fits = each(get(task, "fits"), |row| {
        let dpi = t(at(row, 0));
        let size = t(at(row, 2));
        let Some(work) = bounds(at(row, 1)) else {
            return 1.0.into();
        };
        let screen = crate::card::Screen {
            work,
            whole: work,
            dpi,
            anchor: None,
        };
        (screen.scale(size) / (dpi / 96.)).into()
    });
    let holds = each(get(task, "holds"), |v| {
        card::hold_ms(v).unwrap_or(card::HOLD_MS).into()
    });
    let rises = each(get(task, "edges"), |v| {
        let (x, y) = card::rise_vector(v).unwrap_or((0, 1));
        tuple([x.into(), y.into()])
    });
    Ok(object([
        ("shadows", Value::Array(looks)),
        ("levels", each(depths, |v| card::depth_level(t(v)).into())),
        ("stacks", stacks),
        ("fits", fits),
        ("holds", holds),
        ("rises", rises),
    ]))
}
pub(super) fn icon_case(task: &Value) -> Answer<Value> {
    use car_platform::paths::sha256_hex;
    let mut frames = vec![];
    let mut colours = vec![];
    let mut pictures = vec![];
    let states = list(get(task, "states"));
    let fines = list(get(task, "fines"));
    let colour = |c: [i64; 3]| tuple(c.map(Value::from));
    let levels = icon::ICON_MOTION.at("levels").f() as i64;
    for word in states {
        let s = Some(string(word));
        for fine in fines {
            let fine = n(fine) as i64;
            if !(1..=16).contains(&fine) {
                return Err("fine".into());
            }
            for held in [false, true] {
                for ms in list(get(task, "moments")) {
                    let ms = t(ms);
                    let (x, y) = icon::icon_frame(s, ms, held, fine)?;
                    frames.push(tuple([
                        tuple([x.into(), y.into()]),
                        icon::icon_frame_ms(s, ms, held, fine)?.map_or(Value::Null, Value::from),
                        icon::icon_turn(s, ms)?.map_or(Value::Null, Value::from),
                    ]))
                }
            }
        }
        let head = icon::icon_head_colour(s)?;
        let mut tones = vec![];
        for level in -1..=levels {
            tones.push(colour(icon::icon_level_colour(head, level as f64)?))
        }
        colours.push(tuple([
            colour(head),
            Value::Array(tones),
            icon::icon_brand_state(s).into(),
        ]))
    }
    let look = text(task, "look");
    for size in list(get(task, "sizes")) {
        let size = n(size) as i64;
        let stride = n(get(task, "stride"));
        if !(1..=256).contains(&size) || stride <= 0 {
            return Err("size or stride".into());
        }
        for fine in fines {
            let fine = n(fine) as i64;
            if !(1..=16).contains(&fine) {
                return Err("fine".into());
            }
            let made = icon::IconFrames::new(size, fine, (!look.is_empty()).then_some(look))?;
            let mut composed = vec![];
            for state in states {
                for position in (0..made.heads.len()).step_by(stride as usize) {
                    let head = icon::position_colour(Some(string(state)), position as i64, fine)?;
                    let pixels = made.compose(
                        position as i64,
                        icon::icon_level_colour(head, (position % 24) as f64)?,
                    )?;
                    composed.push(sha256_hex(&pixels).into())
                }
            }
            pictures.push(tuple([
                sha256_hex(&made.ground).into(),
                Value::Array(composed),
            ]))
        }
    }
    let allowed = Value::Array(
        (0..64)
            .map(|i| {
                icon::icon_motion_allowed(
                    i & 1 != 0,
                    i & 2 != 0,
                    i & 4 != 0,
                    i & 8 != 0,
                    i & 16 != 0,
                    i & 32 == 0,
                )
                .into()
            })
            .collect(),
    );
    let lights = each(get(task, "words"), |v| {
        icon::ICON_FOR_LIGHT
            .find(string(v))
            .map_or("idle", |v| v.s())
            .into()
    });
    Ok(object([
        ("frames", Value::Array(frames)),
        ("colours", Value::Array(colours)),
        ("pictures", Value::Array(pictures)),
        ("allowed", allowed),
        ("lights", lights),
    ]))
}

#[test]
fn product_look_render() {
    let task =
        decode(r#"{"states":["watching"],"fines":[1],"sizes":[24],"stride":7,"look":"birthday"}"#);
    let answer = icon_case(&task).unwrap();
    let pictures = get(&answer, "pictures");
    let frames = icon::IconFrames::new(24, 1, Some("birthday")).unwrap();
    let head = icon::position_colour(Some("watching"), 7, 1).unwrap();
    let pixels = frames
        .compose(7, icon::icon_level_colour(head, 7.).unwrap())
        .unwrap();
    assert_eq!(
        string(at(at(at(pictures, 0), 1), 1)),
        car_platform::paths::sha256_hex(&pixels)
    );
}
