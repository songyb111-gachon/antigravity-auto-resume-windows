//! The version pill's hint as it is drawn: ledger LED6, tests/test_gui_pill_hint.py.
use super::*;
use crate::{controls::pill::Pill, tree::Widget};

const REST: Rect = Rect {
    x: 40.,
    y: 40.,
    w: 60.,
    h: 24.,
};
fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}
fn light(day: Day) -> Theme {
    Theme::new(Appearance::Light, Design::Soft, Some(day))
}
fn picture(pill: &Pill, clock: &Clock) -> Picture {
    drawn(Flow::LeftToRight, 1., clock, |w| pill.paint(w, REST))
}
fn at(p: &Picture, x: usize, y: usize) -> [f64; 3] {
    let i = (y * p.width as usize + x) * 4;
    [2, 1, 0].map(|c| f64::from(p.bytes[i + c]))
}

#[test]
fn the_ring_is_the_days_colour_just_inside_the_edge() {
    for day in Day::ALL {
        let mut pill = Pill::new("0.6.29", None);
        let clock = Clock::new(Motion::All);
        pill.follow(&clock, &light(day), Some(day));
        let rest = picture(&pill, &clock);
        clock.tick(ms(2000));
        let full = picture(&pill, &clock);
        let ring = colour(car_brand::days::DAY_RINGS.at(day.name()).s());
        let ring = [ring.r, ring.g, ring.b].map(f64::from);
        let far = |c: [f64; 3]| -> f64 { c.iter().zip(ring).map(|(a, b)| (a - b).abs()).sum() };
        // Halfway along its top and its bottom, where the edge is straight.
        for y in [40, 63] {
            let (a, b) = (at(&rest, 70, y), at(&full, 70, y));
            assert!(far(b) < far(a) * 0.8, "{day:?} {y}: {a:?} {b:?}");
        }
        // Outside it, and between it and the number, nothing is coloured.
        for y in [38, 44, 66] {
            assert_eq!(at(&rest, 70, y), at(&full, 70, y), "{day:?} {y}");
        }
    }
}

#[test]
fn battery_saver_holds_it_and_letting_go_moves_it_again() {
    let day = Day::Christmas;
    let theme = light(day);
    let mut pill = Pill::new("0.6.29", None);
    let clock = Clock::new(Motion::All);
    let mut frame = |clock: &Clock, to: u64, motion| {
        clock.set_motion(motion);
        clock.tick(ms(to));
        pill.follow(clock, &theme, Some(day));
        clock.take_pace();
        let picture = picture(&pill, clock).bytes;
        (picture, clock.take_pace())
    };
    frame(&clock, 0, Motion::All);
    let (one, pace) = frame(&clock, 1000, Motion::All);
    assert_eq!(pace, Pace::Breath);
    let (held, pace) = frame(&clock, 1000, Motion::OnceOnly);
    assert!(held == one && pace == Pace::Still);
    let (later, pace) = frame(&clock, 9000, Motion::OnceOnly);
    assert!(later == held && pace == Pace::Still);
    let (again, pace) = frame(&clock, 9000, Motion::All);
    assert_eq!(pace, Pace::Breath);
    let (moved, pace) = frame(&clock, 9700, Motion::All);
    assert!(again != moved && pace == Pace::Breath);
}

// It lifts by the exact part of a pixel, not from one whole pixel to the next.
#[test]
fn the_pill_is_drawn_at_each_part_of_a_pixel_it_is_lifted_by() {
    let day = Day::NewYear;
    let mut pill = Pill::new("0.6.29", None);
    let clock = Clock::new(Motion::All);
    pill.follow(&clock, &light(day), Some(day));
    // The top row of its edge, where it is straight, as the pill comes up through one pixel.
    let mut seen = vec![];
    let mut last = -1.;
    for at_ms in 6000..6200 {
        clock.tick(ms(at_ms));
        let up = pill.nudge(&clock);
        if up - last < 0.2 {
            continue;
        }
        last = up;
        if up > 1.01 {
            break;
        }
        let p = picture(&pill, &clock);
        let i = (39 * p.width as usize + 70) * 4;
        seen.push((up, p.bytes[i + 3]));
    }
    assert!(seen.len() >= 4, "{seen:?}");
    assert!(seen.windows(2).all(|two| two[1].1 > two[0].1), "{seen:?}");
}
