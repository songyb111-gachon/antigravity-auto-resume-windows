//! WindowAudit.OverviewStatesAudit on the same mounted page, then a resize round trip.
use super::*;

fn states() -> Vec<String> {
    let fill = FULL.replace(
        r#""engine_state":"unknown""#,
        r#""engine_state":"verified""#,
    );
    let status = |fields: &str| fill.replace(r#""enabled":true"#, fields);
    let stopped = FULL
        .replace(r#""watcher_running":true"#, r#""watcher_running":false"#)
        .replace("1799999994", "1799740800");
    let ended = |why: &str| {
        stopped.replace(
            r#""last_tick_at""#,
            &format!(r#""ended":"{why}","ended_at":1799740800,"last_tick_at""#),
        )
    };
    vec![
        status(r#""enabled":false"#).replace(r#""engine_state":"verified""#,r#""engine_state":"incompatible","ticking":false"#)
            .replace("1799999994","1799996430"),
        fill.clone(),
        status(r#""enabled":true,"observe_only":true,"managed":["ForceObserveOnly","MaxRecoveryAttempts"]"#),
        status(r#""enabled":true,"managed":["MaxRecoveryAttempts","QuietHours"]"#),
        status(concat!(r#""enabled":false,"managed":[""#, car_brand::product_text!(policy_flag), r#""]"#)),
        stopped.clone(),ended("memory_guard"),ended("unexpected"),
        fill.replace(r#""watcher_running":true"#,r#""watcher_running":null"#).replace("verified","structurally_compatible").replace("1799999994","0"),
        fill.replace(r#""last_tick_at""#,r#""self_check":{"blocked":"recovery_blocked:held_elsewhere"},"last_tick_at""#),
        r#"{"ok":true,"status":{"enabled":true,"watcher_running":true},"pending":[],"history_error":"read","week":{}}"#.into(),
        r#"{"ok":true,"status":{"enabled":true,"watcher_running":true},"pending_error":"read","history":[],"week":{}}"#.into(),
        r#"{"ok":true,"status":{"enabled":true,"watcher_running":true},"pending":[],"history":[],"week":{"success_rate":null}}"#.into(),
    ]
}
fn now(s: &Shell, m: Measuring<'_>) -> (Pixels, i32) {
    let id = s.nodes.id("overview.now").unwrap();
    let face = s.tree.pixels(id);
    (face, s.tree.needed(id, face.w, m))
}
#[test]
fn watcher_changes_and_a_short_window_leave_right_now_in_place() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let states = states();
    let mut issues = Vec::new();
    for &locale in l10n::LOCALES {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let room = Room {
                width: (1000f32 * scale).round_ties_even() as i32,
                height: (618f32 * scale).round_ties_even() as i32,
                scale,
                flow,
            };
            let m = measure(&setter, room);
            let layout = Layout {
                locale,
                room,
                measure: m,
                theme: skin.theme(),
                clock: &clock,
                commands: Default::default(),
                dirty: false,
                note: false,
            };
            let mut d = full();
            d.complete(Read::Dashboard, reply(&states[0]), 0);
            let mut book = Book::default();
            let mut s = layout.mount(&d, &Hero::read(locale, &d, d.now), &NoPlug, &mut book);
            let planned = now(&s, m);
            let change = |s: &mut Shell, b: &mut Book, d: &Data| {
                b.update(&mut View {
                    tree: &mut s.tree,
                    nodes: &mut s.nodes,
                    host: s.page,
                    data: d,
                    locale,
                    theme: skin.theme(),
                    clock: &clock,
                    room,
                    measure: m,
                    plug: &NoPlug,
                });
                s.tree.arrange_slots(room, m, &s.slots);
            };
            for (i, frame) in states.iter().enumerate() {
                d.complete(Read::Dashboard, reply(frame), i as u64);
                change(&mut s, &mut book, &d);
                if frame.contains("recovery_blocked:") {
                    let hero = Hero::read(locale, &d, d.now);
                    assert!(
                        hero.detail
                            .starts_with(&word(locale, "overlay.codex_changed"))
                    );
                    let opened = layout.build(&d, &hero, &NoPlug);
                    assert!(!opened.nodes.tips.contains_key(&opened.labels[1]));
                    assert!(!opened.tree.page(opened.page).unwrap().extents().overflows());
                }
                let size = now(&s, m);
                let scroll = s.tree.page(s.page).unwrap().extents().overflows();
                let lines = audit_cards(&s, m);
                if scroll || size != planned || !lines.is_empty() {
                    issues.push(format!(
                        "{locale} {scale} #{i} {planned:?} -> {size:?} scroll {scroll} {lines:?}"
                    ));
                }
            }
            let short = Layout {
                room: Room {
                    height: (420. * scale).round() as i32,
                    ..room
                },
                commands: Default::default(),
                ..layout
            };
            let hero = Hero::read(locale, &d, d.now);
            let small = short.mount(&d, &hero, &NoPlug, &mut book);
            assert!(small.tree.page(small.page).unwrap().extents().overflows());
            let mut back = layout.mount(&d, &hero, &NoPlug, &mut book);
            assert!(!back.tree.page(back.page).unwrap().extents().overflows());
            assert_eq!(now(&back, m), now(&s, m));
            // The measurement must detect an unplanned engine state and force a scroll.
            let long = FULL.replace("unknown", &"paragraph ".repeat(100));
            d.complete(Read::Dashboard, reply(&long), 100);
            change(&mut back, &mut book, &d);
            assert!(now(&back, m).1 > planned.1);
            assert!(back.tree.page(back.page).unwrap().extents().overflows());
        }
    }
    assert!(
        issues.is_empty(),
        "{} findings: {:#?}",
        issues.len(),
        &issues[..issues.len().min(10)]
    )
}
