//! Feed the native verdict a mixed round with one planted keeper, without starting any windows.
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../car-harness/tests/repeat/windows.rs"]
mod windows;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

#[test]
fn a_mixed_round_names_only_the_planted_resource() {
    check_exact_messages();
    for plant in [None, Some(0), Some(1), Some(2), Some(3)] {
        check_resources(plant);
    }
}

fn check_exact_messages() {
    use std::collections::BTreeMap;
    for (plant, expected) in [
        (
            "names",
            "blocks grew by 12 over 12 repetitions and then by 12 and 12 (room 4)",
        ),
        (
            "brush",
            "gdi grew by 12 over 12 repetitions and then by 12 and 12 (room 0)",
        ),
        (
            "popup",
            "user grew by 12 over 12 repetitions and then by 12 and 12 (room 2)",
        ),
    ] {
        let mut reading = [0; 10];
        let mut rounds = 0;
        let mut sample = |end| {
            while rounds < end {
                for (action, index) in [("names", 0), ("brush", 2), ("popup", 3)] {
                    reading[index] += 1;
                    if action != plant {
                        reading[index] -= 1;
                    }
                }
                rounds += 1;
            }
            reading
        };
        let mut readings = vec![sample(6), sample(12), sample(24)];
        let (kept, once) = windows::judge(
            6,
            &windows::ROOMS,
            &mut readings,
            &BTreeMap::from([("Popup".into(), 6)]),
            |r| r.extend([sample(36), sample(48)]),
            || BTreeMap::from([("Popup".into(), if plant == "popup" { 48 } else { 6 })]),
        );
        assert!(once.is_empty());
        if plant == "popup" {
            assert_eq!(kept, [expected, "windows of class Popup: 6, now 48"]);
        } else {
            assert_eq!(kept, [expected]);
        }
    }
}

/// Each round does all five things in a different replayable order. Hold
/// one kind until the end of this check, then release it before the next.
fn check_resources(plant: Option<usize>) {
    use car_platform::ui::{edge::layer::Picture, taskbar::Icon};
    let mut seed = meter::Seeded(8341);
    let mut names = Vec::with_capacity(48);
    let mut pictures = Vec::with_capacity(48);
    let mut icons = Vec::with_capacity(48);
    let path = std::env::current_exe().unwrap();
    let mut handles = Vec::with_capacity(48);
    let mut reached = [0; 5];
    let mut act = |i: usize| {
        assert!(i < 48);
        for action in seed.order(5) {
            reached[action] += 1;
            let hold = plant == Some(action);
            match action {
                0 => {
                    let name = format!("entry {i}");
                    if hold {
                        names.push(name);
                    }
                }
                1 => {
                    let picture = Picture::new((10, 10)).unwrap();
                    if hold {
                        pictures.push(picture);
                    }
                }
                2 => {
                    let icon = Icon::new(10, &[255; 400]).unwrap();
                    if hold {
                        icons.push(icon);
                    }
                }
                3 => {
                    let handle = std::fs::File::open(&path).unwrap();
                    if hold {
                        handles.push(handle);
                    }
                }
                4 => open_and_dismiss_tips(),
                _ => unreachable!(),
            }
        }
    };
    let found = windows::check("mixed", 4, &windows::ROOMS, &[], &mut act, &mut || {});
    assert!(reached[0] >= 16);
    assert_eq!(reached, [reached[0]; 5]);
    let actual: Vec<_> = found
        .kept
        .iter()
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    let expected: &[&str] = match plant {
        None => &[],
        Some(0) => &["blocks"],
        Some(1) => &["gdi"],
        // Windows keeps the icon and its GDI bitmaps together.
        Some(2) => &["gdi", "user"],
        Some(3) => &["handles"],
        _ => unreachable!(),
    };
    assert_eq!(actual, expected, "{}", found.told());
}

fn open_and_dismiss_tips() {
    use car_ui::{
        clock::{Clock, Motion},
        tip::{DELAY, Event, Tip},
    };
    use std::time::Duration;
    let ms = Duration::from_millis;
    let before = meter::held();
    for (caption, mut tip) in [
        (true, Tip::caption("Close")),
        (false, Tip::new("Full line", ms(5000))),
    ] {
        let clock = Clock::new(Motion::All);
        tip.enter(&clock, DELAY);
        assert_eq!(tip.deadline(), Some(ms(500)));
        clock.tick(ms(499));
        assert_eq!(tip.tick(&clock), None);
        clock.tick(ms(500));
        assert_eq!(tip.tick(&clock), Some(Event::Opened));
        clock.tick(ms(660));
        assert_eq!(tip.alpha(&clock), 255);
        if caption {
            assert_eq!(tip.deadline(), None);
            assert_eq!(tip.leave(&clock), Some(Event::Closed));
            assert_eq!(tip.alpha(&clock), 0);
        } else {
            assert_eq!(tip.deadline(), Some(ms(5500)));
            clock.tick(ms(5500));
            assert_eq!(tip.tick(&clock), Some(Event::Closed));
            clock.tick(ms(5580));
        }
        assert_eq!(clock.asks(|| tip.alpha(&clock)), (0, false));
        assert!(!tip.is_open());
        assert_eq!(tip.deadline(), None);
    }
    assert_eq!(meter::held(), before);
}
