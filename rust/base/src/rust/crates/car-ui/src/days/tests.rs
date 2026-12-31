use super::*;
use crate::{
    clock::Quiet,
    controls::mark::day_icon,
    layout::Flow,
    theme::{Appearance, Design, TextSize, tests::SYSTEM},
};
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};
use std::time::Duration;

mod held;

#[test]
fn a_day_changes_only_the_canvas_and_keeps_the_words_readable() {
    for design in Design::ALL {
        for appearance in [
            Appearance::Light,
            Appearance::Dark,
            Appearance::Contrast(SYSTEM),
        ] {
            let old = Theme::new(appearance, design, None);
            for day in Day::ALL {
                let now = Theme::new(appearance, design, Some(day));
                let (a, b) = (old.colour(Token::Canvas), now.colour(Token::Canvas));
                if old.is_contrast() || old.accent_bar() {
                    assert_eq!(a, b);
                    continue;
                }
                assert_ne!(a, b);
                for token in Token::ALL {
                    if token != Token::Canvas {
                        assert_eq!(now.colour(token), old.colour(token))
                    }
                }
                for ink in [Token::Muted, Token::Ink, Token::Accent].map(|t| now.colour(t)) {
                    assert!(contrast(ink, b).unwrap() >= contrast(ink, a).unwrap().min(4.5));
                }
            }
        }
    }
}

#[test]
fn the_clock_holds_and_resumes_without_a_jump() {
    for quiet in [
        Quiet {
            battery_saver: true,
            ..Default::default()
        },
        Quiet {
            locked: true,
            ..Default::default()
        },
    ] {
        let clock = Clock::new(Motion::of(quiet));
        clock.tick(Duration::from_secs(1));
        assert_eq!(moment(&clock), 0.);
        assert_eq!(clock.take_pace(), Pace::Still);
        clock.set_motion(Motion::All);
        clock.tick(Duration::from_millis(1250));
        assert_eq!(moment(&clock), 250.);
        assert_eq!(clock.take_pace(), Pace::Breath);
        clock.set_motion(Motion::of(quiet));
        clock.tick(Duration::from_secs(4));
        assert_eq!(moment(&clock), 250.);
        assert_eq!(clock.take_pace(), Pace::Still);
        clock.set_motion(Motion::All);
        clock.tick(Duration::from_millis(4250));
        assert_eq!(moment(&clock), 500.);
        assert_eq!(clock.take_pace(), Pace::Breath);
        for still in [
            Quiet {
                unseen: true,
                ..Default::default()
            },
            Quiet {
                reduced: true,
                ..Default::default()
            },
            Quiet {
                animations_off: true,
                ..Default::default()
            },
        ] {
            clock.set_motion(Motion::of(still));
            assert_eq!(moment(&clock), 0.);
            assert_eq!(clock.take_pace(), Pace::Still);
        }
    }
    let pinned = Clock::at_moment(Duration::from_millis(375));
    assert_eq!(moment(&pinned), 375.);
    assert_eq!(pinned.take_pace(), Pace::Still);
}

#[test]
fn both_icons_follow_the_date_once_and_restore() {
    let mut icons = Icons::default();
    let mut dates = vec![];
    icons.follow(None, |_| panic!("no change")).unwrap();
    for day in Day::ALL {
        let name = Some(day.name());
        assert_eq!(icons.follow(name, |_| None), None);
        icons
            .follow(name, |d| {
                for size in [16, 24, 48] {
                    let bytes = day_icon(size, d?)?;
                    assert_eq!(bytes.len(), (size * size * 4) as usize);
                    assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
                }
                dates.push(d);
                Some(())
            })
            .unwrap();
        icons.follow(name, |_| panic!("unchanged")).unwrap();
        icons
            .follow(None, |d| {
                dates.push(d);
                Some(())
            })
            .unwrap();
    }
    assert_eq!(
        dates,
        Day::ALL
            .into_iter()
            .flat_map(|day| [Some(day.name()), None])
            .collect::<Vec<_>>()
    );
}

fn drawn(flow: Flow, scale: f32, clock: &Clock, draw: impl FnOnce(&Paint<'_, '_>)) -> Picture {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let width = (scale * 640.) as u32;
    let height = (scale * 360.) as u32;
    let mut bitmap = Bitmap::new(&drawing, width, height, scale, Ground::Clear).unwrap();
    bitmap
        .draw(|painter| {
            painter.clear(Colour::default());
            draw(&Paint {
                painter,
                clock,
                flow,
                skin: &skin,
                setter: &setter,
                text: TextSize::default(),
                ground: skin.colour(Token::Card),
            });
        })
        .unwrap();
    Picture {
        bytes: bitmap.pixels().unwrap(),
        width,
        height,
    }
}

thread_local! {
    pub(super) static FILLED:std::cell::Cell<usize>=const {std::cell::Cell::new(0)};
}

#[test]
fn all_days_move_and_a_clipped_caption_sees_its_own_patch() {
    for day in Day::ALL {
        for rtl in [false, true] {
            let flow = if rtl {
                Flow::RightToLeft
            } else {
                Flow::LeftToRight
            };
            let band = Rect::new(20., 20., 600., 66.);
            let x = if rtl { 40. } else { 560. };
            let rect = Rect::new(x, 30., 40., 28.);
            let picture = |ms| {
                let clock = Clock::at_moment(Duration::from_millis(ms));
                let frame = Frame::window(day, moment(&clock), true);
                let mut patch = None;
                let whole = drawn(flow, 1., &clock, |p| {
                    let scene = Scene {
                        band,
                        rtl,
                        unit: 1.,
                        shown: true,
                        keep: 128.,
                        surface: false,
                        ground: p.ground,
                        fade: if rtl { [618., 522.] } else { [22., 118.] },
                    };
                    FILLED.set(0);
                    scene.render(p, &frame, band, 12., band);
                    let full = FILLED.replace(0);
                    patch = Some(scene.sample(p, &frame, band, 12., rect).unwrap());
                    let under = FILLED.get();
                    assert!(
                        full > 10 && under * 3 < full,
                        "{day:?} {under} under button, {full} whole"
                    );
                });
                let patch = patch.unwrap();
                for y in 0..28 {
                    for col in 0..40 {
                        let a = patch.pixel(col, y);
                        let b = whole.pixel(x as u32 + col, 30 + y);
                        for i in 0..3 {
                            assert!(
                                a[i].abs_diff(b[i]) <= 1,
                                "{day:?} {rtl} {ms} {col} {y} {a:?} {b:?}"
                            )
                        }
                    }
                }
                assert_eq!(whole.pixel(20, 20)[3], 0);
                assert_ne!(whole.pixel(300, 40)[3], 0);
                whole.bytes
            };
            assert!(picture(0) != picture(710));
        }
    }
}

#[test]
fn the_hidden_ones() {
    let clock = Clock::new(Motion::Nothing);
    let pill = Rect::new(534., 118., 52., 24.);
    assert!(!start(Burst::Confetti, &clock, pill));
    assert!(!start(
        Burst::Confetti,
        &Clock::at_moment(Duration::ZERO),
        pill
    ));
    let client = Rect::new(0., 0., 640., 360.);
    assert_eq!(damage(&clock, 1., client, || 0.), None);
    for kind in Day::ALL
        .into_iter()
        .map(Burst::Day)
        .chain([Burst::Confetti])
    {
        let end = match kind {
            Burst::Day(_) => 2700,
            Burst::Confetti => 1200,
        };
        for (flow, x) in [(Flow::LeftToRight, 534.), (Flow::RightToLeft, 54.)] {
            let clock = Clock::new(Motion::All);
            assert!(start(kind, &clock, Rect { x, ..pill }));
            let mut last = None;
            let mut frames = std::collections::HashSet::new();
            let mut offset = 0i64;
            for ms in [
                100,
                300,
                650,
                700,
                1060,
                1100,
                1450,
                1500,
                1800,
                1900,
                2300,
                2370,
                end - 50,
                end,
            ]
            .into_iter()
            .filter(|&ms| ms <= end)
            {
                clock.tick(Duration::from_millis(ms));
                let area = damage(&clock, 1., client, || 0.).unwrap();
                assert_eq!(
                    clock.take_pace(),
                    if ms < end { Pace::Frame } else { Pace::Still }
                );
                let picture = drawn(flow, 1., &clock, paint);
                let mut any = false;
                for (i, pixel) in picture.bytes.as_chunks::<4>().0.iter().enumerate() {
                    if pixel[3] > 0 {
                        if matches!(kind, Burst::Day(_)) {
                            let dx = (i % 640) as f32 - (x + pill.w * 0.5);
                            assert!(dx.abs() <= 260., "{kind:?} {ms} {dx}");
                            assert!((i / 640) as f32 >= pill.y + 0.5 * pill.h - 130.);
                        }
                        any = true;
                        offset += (i % 640) as i64 - (x + pill.w * 0.5) as i64;
                        assert!(area.contains(Point::new((i % 640) as f32, (i / 640) as f32)));
                    }
                }
                assert_eq!(any, ms < end, "{kind:?} {ms}");
                if matches!(kind, Burst::Day(_)) && (300..=2300).contains(&ms) {
                    use std::hash::{DefaultHasher, Hash, Hasher};
                    let mut hash = DefaultHasher::new();
                    picture.bytes.hash(&mut hash);
                    assert!(frames.insert(hash.finish()), "{kind:?} {ms}");
                }
                if let Some(prev) = last {
                    assert!(prev != picture.bytes, "{kind:?} {ms}")
                }
                last = Some(picture.bytes);
            }
            if matches!(kind, Burst::Day(_)) {
                assert_eq!(
                    offset.signum(),
                    if flow == Flow::LeftToRight { -1 } else { 1 }
                );
            }
            assert!(damage(&clock, 1., client, || 0.).is_none());
            assert!(start(kind, &clock, pill));
            clock.set_motion(Motion::Nothing);
            clock.set_motion(Motion::All);
            assert!(damage(&clock, 1., client, || 0.).is_some());
            assert!(damage(&clock, 1., client, || 0.).is_none());
        }
    }
}

#[test]
fn the_hidden_ones_at_each_scale() {
    use crate::controls::{
        Control,
        pill::{Pill, nudge_at, ring_at},
    };
    let ms = Duration::from_millis;
    for rest in [0, 3000, 6020, 6580, 7000] {
        assert!(nudge_at(ms(rest)).abs() < 1e-6, "{rest}");
    }
    assert!(nudge_at(ms(6160)) > 0.);
    assert!(ring_at(ms(0)).abs() < 1e-6);
    assert!((nudge_at(ms(6300)) - 3.).abs() < 1e-6);
    assert!((nudge_at(ms(6790)) - 1.).abs() < 1e-6);
    assert_eq!(nudge_at(ms(7000)), 0.);
    assert_eq!(ring_at(ms(2000)), 1.);
    assert_eq!(ring_at(ms(4000)), 0.);
    for day in Day::ALL {
        let theme = Theme::new(Appearance::Dark, Design::Soft, Some(day));
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let mut pill = Pill::new("0.6.29", None);
            let clock = Clock::new(Motion::All);
            pill.follow(&clock, &theme, None);
            assert!(!pill.hand());
            pill.follow(&clock, &theme, Some(day));
            assert!(pill.hand());
            clock.tick(ms(6277));
            let n = pill.nudge(&clock) * scale;
            assert!(n > 2. && n <= 3. * scale);
            clock.set_motion(Motion::OnceOnly);
            pill.follow(&clock, &theme, Some(day));
            assert_eq!(pill.nudge(&clock) * scale, n);
            clock.tick(ms(6620));
            assert!(pill.nudge(&clock) * scale < 0.001);
            clock.tick(ms(13277));
            assert!(pill.nudge(&clock) * scale < 0.001);
            clock.set_motion(Motion::Nothing);
            pill.follow(&clock, &theme, Some(day));
            assert_eq!(pill.nudge(&clock), 0.);
            assert!(!pill.hand());
            clock.set_motion(Motion::All);
            pill.follow(
                &clock,
                &Theme::new(Appearance::Contrast(SYSTEM), Design::Soft, Some(day)),
                Some(day),
            );
            assert!(!pill.hand());
        }
    }
}

#[test]
fn a_band_frame_costs_less_than_two_scenes() {
    // DayHeaderSceneAlone. Both draw into the same WIC bitmap, including
    // EndDraw, so the work cannot slip past the stopwatch.
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let day = Day::NewYear;
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::Soft, Some(day)),
    );
    let clock = Clock::at_moment(Duration::ZERO);
    let band = Rect::new(0., 0., 640., 74.);
    let mut bitmap = Bitmap::new(&drawing, 960, 111, 1.5, Ground::Opaque).unwrap();
    let scene = Scene {
        band,
        unit: band.h / SCENE_HEIGHT.f() as f32,
        shown: true,
        keep: 128.,
        surface: false,
        rtl: false,
        ground: skin.colour(Token::Card),
        fade: [2., 98.],
    };
    let mut draw = |alone| {
        bitmap
            .draw(|painter| {
                if alone {
                    painter.clear(colour(DAY_LOOKS.at(day.name()).list()[2].s()));
                    let u = scene.unit;
                    for shape in scene_frame(day.name(), 0.).unwrap() {
                        piece(&skin, painter, &shape, u, band, false, |x, y| {
                            Point::new(band.w - (SCENE_WIDTH.f() as f32 - x) * u, y * u)
                        });
                    }
                } else {
                    let paint = Paint {
                        painter,
                        clock: &clock,
                        flow: Flow::LeftToRight,
                        skin: &skin,
                        setter: &setter,
                        text: TextSize::default(),
                        ground: scene.ground,
                    };
                    scene.draw(&paint, day.name(), 0., band, 12.);
                }
            })
            .unwrap();
    };
    draw(false);
    draw(true);
    // Both are drawn in turn, either first, and the quickest batch of each is judged: other work on the machine only ever
    // adds time, so the quickest is the nearest to what the drawing itself costs. A middle of the rounds' ratios stood at
    // 2.02 on a busy runner where the cost is 1.7. Other work can outlast forty rounds (2.28 stood once), so a ratio over
    // the bound is measured on, up to ten times as long; a band that really costs two scenes stays over it.
    let mut batch = |alone| {
        let start = std::time::Instant::now();
        for _ in 0..10 {
            draw(alone);
        }
        start.elapsed().as_secs_f64()
    };
    let (mut band, mut alone) = (f64::INFINITY, f64::INFINITY);
    for round in 0..410 {
        if round > 40 && band / alone < 2. {
            break;
        }
        for one in [round % 2 == 1, round % 2 == 0] {
            let took = batch(one);
            let quickest = if one { &mut alone } else { &mut band };
            *quickest = quickest.min(took);
        }
    }
    assert!(
        band / alone < 2.,
        "a band costs {:.2} scenes: {band:.5} s against {alone:.5} s",
        band / alone
    );
}
