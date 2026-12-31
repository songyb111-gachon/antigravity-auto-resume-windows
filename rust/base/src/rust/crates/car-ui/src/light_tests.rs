use super::*;
use crate::clock::Pace;
use crate::theme::tests::SYSTEM;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn every_state_has_its_colour_in_every_design_and_theme() {
    for design in [Design::Soft, Design::Classic, Design::Plain] {
        for (appearance, name) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            let theme = Theme::new(appearance, design, None);
            for state in State::ALL {
                let wanted = car_brand::light::status_colour(
                    Some(state.name()),
                    Some(name),
                    Some(design.name()),
                );
                assert_eq!(state.colour(&theme), read(wanted.unwrap()), "{state:?}");
                assert_eq!(State::named(state.name()), state);
            }
        }
    }
    assert_eq!(State::named("something new"), State::Idle);
}

#[test]
fn the_clock_wakes_for_a_light_that_breathes_and_for_no_other() {
    for (motion, moves) in [
        (Motion::All, true),
        (Motion::OnceOnly, false),
        (Motion::Nothing, false),
    ] {
        for state in State::ALL {
            let clock = Clock::new(motion);
            let light = Light::new("", state);
            light.shares(&clock);
            let breath = light.breath(&clock, Design::Soft);
            let still = matches!(state, State::Paused | State::Idle);
            assert_eq!(breath.is_none(), still, "{state:?}");
            let wanted = if moves && !still {
                Pace::Breath
            } else {
                Pace::Still
            };
            assert_eq!(clock.take_pace(), wanted, "{state:?} {motion:?}");
        }
    }
}

#[test]
fn a_new_state_begins_at_its_brightest_and_glides_to_its_colour() {
    let clock = Clock::new(Motion::All);
    let mut light = Light::new("watching", State::Monitoring);
    clock.tick(ms(2200));
    let low = light.breath(&clock, Design::Soft).unwrap();
    assert!(low.dim > 0.3 && low.spread == 0.0, "half way it is dimmest");
    assert_eq!(light.set(&clock, "watching", State::Monitoring), None);
    assert_eq!(
        light.set(&clock, "it needs you", State::Attention),
        Some(Change::Look)
    );
    let top = light.breath(&clock, Design::Soft).unwrap();
    assert_eq!((top.dim, top.spread), (0.0, 1.0));
    assert_eq!(light.shares(&clock), only(State::Monitoring));
    clock.tick(ms(2280));
    let half = light.shares(&clock);
    assert!(half[0] > 0.0 && half[0] < 1.0 && (half[0] + half[4] - 1.0).abs() < 1e-6);
    // Turned round half way it goes on from there.
    light.set(&clock, "", State::Failed);
    assert_eq!(light.shares(&clock), half);
    clock.tick(ms(2440));
    assert_eq!(light.shares(&clock), only(State::Failed));
    // The same state in other words does not begin again.
    let entered = light.entered;
    light.set(&clock, "stopped", State::Failed);
    assert_eq!((light.entered, Widget::name(&light)), (entered, "stopped"));
}

#[test]
fn a_picture_shows_the_breath_of_its_moment() {
    let clock = Clock::at_moment(ms(1100));
    let mut light = Light::new("", State::Idle);
    light.set(&clock, "", State::Monitoring);
    let wanted = glow(Some("monitoring"), 1100.0, false, Some("soft")).unwrap();
    assert_eq!(light.breath(&clock, Design::Soft), wanted);
    assert_eq!(light.shares(&clock), only(State::Monitoring));
}

#[test]
fn the_sweep_is_one_arc_and_two_rings() {
    // The moment, how much of the circle, how opaque, and the two rings.
    for (at, covered, opacity, rings) in [
        (0.0, 0.0, 1.0, [false, false]),
        (735.0, 1.0, 1.0, [false, false]),
        (800.0, 1.0, 0.5, [true, false]),
        (1050.0, 1.0, 0.0, [true, true]),
        (1700.0, 1.0, 0.0, [false, true]),
        (1900.0, 1.0, 0.0, [false, false]),
    ] {
        let (shown, seen) = arc_at(at);
        assert!(
            (shown - covered).abs() < 1e-9 && (seen - opacity).abs() < 0.01,
            "{at}: {seen}"
        );
        let seen = RINGS_AT.map(|start| ring_at(at - start).1 > 0.0);
        assert_eq!(seen, rings, "{at}");
    }
    let clock = Clock::new(Motion::OnceOnly);
    let mut light = Light::new("", State::Idle);
    light.sweep(&clock);
    clock.tick(ms(500));
    assert_eq!(light.sweep.at(&clock), Some(500.0));
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(SWEEP);
    assert_eq!(
        (light.sweep.at(&clock), clock.take_pace()),
        (None, Pace::Still)
    );
    light.sweep(&clock);
    assert_eq!(light.stop_sweep(&clock), Some(Change::Look));
    assert_eq!(light.stop_sweep(&clock), None);
    let still = Clock::new(Motion::Nothing);
    assert_eq!(light.sweep(&still), None);
    assert!(!light.sweeps(&still));
}

#[test]
fn it_goes_through_its_colours_and_back() {
    let own = only(State::Checking);
    for (at, shown) in [
        (0.0, State::Checking),
        (300.0, State::Monitoring),
        (700.0, State::Attention),
        (1200.0, State::Paused),
        (1600.0, State::Failed),
        (2000.0, State::Checking),
        (2100.0, State::Checking),
    ] {
        assert_eq!(run_at(at, own), only(shown), "{at}");
    }
    let between = run_at(500.0, own);
    assert!(between[0] > 0.0 && between[4] > 0.0);
    let clock = Clock::new(Motion::All);
    let mut light = Light::new("", State::Checking);
    let contrast = Theme::new(Appearance::Contrast(SYSTEM), Design::Soft, None);
    assert_eq!(light.colours(&clock, &contrast), None);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    assert_eq!(light.colours(&clock, &theme), Some(Change::Look));
    clock.tick(ms(300));
    assert_eq!(light.shares(&clock), only(State::Monitoring));
    clock.tick(COLOURS);
    assert_eq!(light.shares(&clock), own);
}

#[test]
fn the_discs_add_up_to_the_brands_glow() {
    for scale in [1.0, 1.5, 2.25] {
        let laid = discs(8.0, 0.5, scale);
        assert!(laid.windows(2).all(|two| two[0].0 > two[1].0));
        for at in 0..80 {
            let radius = at as f32 / 10.0;
            let over = laid.iter().filter(|(out, _)| *out > radius);
            let clear = over.fold(1.0, |left, (_, alpha)| left * (1.0 - alpha));
            let wanted = falloff(f64::from(radius) / 8.0) * 0.5;
            assert!(
                (1.0 - clear - wanted).abs() < 0.07 / f64::from(scale),
                "{scale} at {radius}: {} {wanted}",
                1.0 - clear
            );
        }
        let whole = laid
            .iter()
            .fold(1.0, |left, (_, alpha)| left * (1.0 - alpha));
        assert!((1.0 - whole - part("edge_alpha") * 0.5).abs() < 0.004);
    }
}

#[test]
fn an_arc_is_the_part_of_the_circle_it_says() {
    let quarter = arc(Point::new(0.0, 0.0), 10.0, -90.0, 90.0);
    assert!((quarter.start.x).abs() < 1e-5 && (quarter.start.y + 10.0).abs() < 1e-5);
    let [Piece::Arc { to, .. }] = quarter.pieces[..] else {
        panic!("one piece")
    };
    assert!((to.x - 10.0).abs() < 1e-5 && to.y.abs() < 1e-5);
    assert_eq!(arc(Point::new(0.0, 0.0), 10.0, 0.0, 360.0).pieces.len(), 4);
}

// tests/test_gui_v0623_days.py, PressAndLightTests.
#[test]
fn a_ring_spreads_and_fades_in_nine_tenths_of_a_second() {
    assert_eq!(ring_at(0.0), (0.0, 0.65));
    let mut before = ring_at(0.0);
    for at in [225.0, 450.0, 675.0, 899.0] {
        let now = ring_at(at);
        assert!(now.0 > before.0 && now.1 < before.1, "{at}");
        before = now;
    }
    let (out, opacity) = ring_at(450.0);
    assert!(out > 0.5 && opacity > 0.0 && opacity < 0.65);
    assert!(before.0 > 0.99 && before.1 < 0.01);
    assert_eq!(ring_at(900.0), (0.0, 0.0));
}

#[test]
fn the_light_keeps_its_colour_while_it_is_swept() {
    use car_platform::ui::{
        Drawing,
        painter::{Bitmap, Ground},
        text::{Reading, Typesetter},
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let skin = crate::paint::Skin::new(&drawing, theme);
    // One that is out does not breathe: what changes is the sweep.
    let clock = Clock::new(Motion::All);
    let mut light = Light::new("", State::Paused);
    let picture = |light: &Light| {
        let mut bitmap = Bitmap::new(&drawing, 60, 60, 1., Ground::Opaque).unwrap();
        bitmap
            .draw(|painter| {
                let ground = skin.colour(crate::theme::Token::Card);
                painter.clear(ground);
                let with = Paint {
                    painter,
                    skin: &skin,
                    setter: &setter,
                    clock: &clock,
                    flow: crate::layout::Flow::LeftToRight,
                    text: Default::default(),
                    ground,
                };
                light.paint(&with, Rect::new(0., 0., 60., 60.))
            })
            .unwrap();
        bitmap.pixels().unwrap()
    };
    let rest = picture(&light);
    light.sweep(&clock);
    clock.tick(ms(400));
    let swept = picture(&light);
    assert!(rest != swept && light.sweeps(&clock));
    assert_eq!(light.state(), State::Paused);
    let dot = dot() as usize - 1;
    for y in 30 - dot..30 + dot {
        for x in 30 - dot..30 + dot {
            if (x as f32 + 0.5 - 30.).hypot(y as f32 + 0.5 - 30.) < dot as f32 - 0.5 {
                let at = (y * 60 + x) * 4;
                assert_eq!(rest[at..at + 4], swept[at..at + 4], "{x} {y}");
            }
        }
    }
}
