use super::*;
use screen::Monitor;
use ui::frame::Bounds;

fn monitor(x: i32, dots: u32) -> Monitor {
    Monitor {
        whole: Pixels::new(x, 0, 3840, 2160),
        work: Pixels::new(x, 0, 3840, 2100),
        dpi: Dpi::new(dots),
        first: x == 0,
    }
}

#[test]
fn ordinary_opening_uses_the_pointer_until_the_first_close_then_the_saved_monitor() {
    let root = std::env::temp_dir().join(format!("car-place-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let config = root.join("config");
    std::fs::create_dir(&config).unwrap();
    let file = config.join("dashboard-place.txt");
    let screens = Screens(vec![monitor(0, 96), monitor(-3840, 144)]);
    let mut request = Request::default();
    assert_eq!(restore(&root, &screens, &mut request, false), (true, None));
    assert_eq!(request, Request::default());
    assert_eq!(
        opening(screens.0[0].work, Dpi::PLAIN, &request, 0),
        Pixels::new(1420, 741, 1000, 618)
    );
    assert!(example().write(&root));
    assert!(!example().write(&root));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "-3700 90 1800 1050 144 1\n"
    );
    assert_eq!(restore(&root, &screens, &mut request, true), (false, None));
    assert_eq!(request, Request::default());
    let remaining = Screens(vec![monitor(0, 96), monitor(-1920, 96)]);
    let (_, anchor) = restore(&root, &remaining, &mut request, false);
    assert_eq!(remaining.of(anchor.unwrap()), Some(&remaining.0[1]));
    assert_eq!(request, Request::default());
    let (_, anchor) = restore(&root, &screens, &mut request, false);
    assert_eq!(screens.of(anchor.unwrap()), Some(&screens.0[1]));
    let mut changed = example();
    changed.maximized = false;
    let tmp = config.join("dashboard-place.tmp");
    std::fs::create_dir(&tmp).unwrap();
    assert!(!changed.write(&root));
    assert_eq!(Place::read(&file), Some(example()));
    std::fs::remove_dir(&tmp).unwrap();
    assert!(changed.write(&root));
    assert_eq!(Place::read(&file), Some(changed));
    std::fs::write(&file, [0xff; 200]).unwrap();
    assert_eq!(Place::read(&file), None);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(config).unwrap();
    std::fs::remove_dir(&root).unwrap();
    assert!(!example().write(&root));
    assert_eq!(request.bounds, Some(Pixels::new(-3700, 90, 1800, 1050)));
    assert_eq!(
        presentation(false, request.maximized, true),
        Show::Maximised
    );
}

fn example() -> Place {
    Place {
        bounds: Pixels::new(-3700, 90, 1800, 1050),
        dpi: Dpi::new(144),
        maximized: true,
    }
}

#[test]
fn scale_preserves_dips_and_minimising_keeps_the_previous_stance() {
    let mut p = example();
    for maximized in [false, true] {
        p.resized(if maximized {
            Stance::Maximised
        } else {
            Stance::Normal
        });
        p.resized(Stance::Minimised);
        let mut request = Request::default();
        p.apply(&monitor(-3840, 192), &mut request);
        assert_eq!(request.bounds, Some(Pixels::new(-3700, 90, 2400, 1400)));
        assert_eq!(request.maximized, maximized);
    }
}

#[test]
fn a_maximised_move_to_another_screen_takes_the_restore_size_along() {
    let mut p = example();
    let screens = Screens(vec![monitor(-3840, 144), monitor(0, 192)]);
    p.anchor(&screens, screens.0[1].whole);
    assert_eq!(p.bounds, Pixels::new(720, 350, 2400, 1400));
    assert_eq!(p.dpi, Dpi::new(192));
}

#[test]
fn lost_screen_smaller_work_area_unreachable_title_or_excessive_scale_use_default() {
    let p = example();
    for m in [
        monitor(0, 96),
        Monitor {
            work: Pixels::new(-3840, 0, 1200, 800),
            ..monitor(-3840, 144)
        },
        Monitor {
            work: Pixels::new(-3840, 100, 3840, 2000),
            ..monitor(-3840, 144)
        },
        monitor(-3840, 384),
    ] {
        let mut r = Request::default();
        p.apply(&m, &mut r);
        assert_eq!(r, Request::default());
        let at = opening(m.work, m.dpi, &r, 0);
        assert_eq!(m.work.common(at), at);
        assert_eq!((at.x, at.y), screen::centred(m.work, (at.w, at.h), m.work));
    }
}

#[test]
fn a_damaged_but_numeric_size_cannot_force_a_maximised_opening() {
    let mut request = Request::default();
    let mut saved = example();
    saved.bounds = Pixels::new(0, 0, 1, 1);
    saved.apply(&monitor(0, 144), &mut request);
    assert_eq!(request, Request::default());
}

#[test]
fn malformed_coordinates_and_incomplete_files_are_ignored() {
    for bad in [
        "",
        "1 2 3 4 96",
        "1 2 3 4 96 1 extra",
        "1 2 3 4 96 2",
        "1 2 0 4 96 1",
        "2147483647 2 3 4 96 1",
        "1 2 3 4 0 1",
        "1 2 3 4 -1 1",
    ] {
        assert_eq!(Place::parse(bad), None);
    }
}

#[test]
fn only_ordinary_launches_participate() {
    assert!(ordinary(
        &Request {
            page: Some("pending".into()),
            ..Default::default()
        },
        false
    ));
    assert!(!ordinary(&Request::default(), true));
    for r in [
        Request {
            after_update: true,
            ..Default::default()
        },
        Request {
            generation: 1,
            ..Default::default()
        },
        Request {
            bounds: Some(example().bounds),
            ..Default::default()
        },
        Request {
            maximized: true,
            ..Default::default()
        },
    ] {
        assert!(!ordinary(&r, false));
    }
}
