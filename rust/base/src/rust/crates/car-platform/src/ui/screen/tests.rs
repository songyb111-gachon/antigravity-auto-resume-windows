//! Where a window goes on every arrangement of monitors: beside, above and below the first, of three scales, with the
//! taskbar on each side.

use super::*;
use crate::ui::frame;

const FRAME: Edges = Edges {
    left: 11,
    top: 0,
    right: 11,
    bottom: 11,
};

fn monitor(x: i32, y: i32, w: i32, h: i32, bar: Edges, dots: u32) -> Monitor {
    let whole = Pixels::new(x, y, w, h);
    Monitor {
        whole,
        work: whole.inside(bar),
        dpi: Dpi::new(dots),
        first: (x, y) == (0, 0),
    }
}

fn bars() -> [Edges; 5] {
    let none = Edges::default();
    [
        none,
        Edges { left: 72, ..none },
        Edges { top: 48, ..none },
        Edges { right: 72, ..none },
        Edges { bottom: 48, ..none },
    ]
}

/// A first monitor and another at each place round it, each with the taskbar at each side.
fn arrangements() -> Vec<Screens> {
    let mut all = Vec::new();
    for bar in bars() {
        for (x, y) in [
            (2880, 0),
            (-3840, 0),
            (0, -2160),
            (0, 1800),
            (-3840, -2160),
            (2880, -700),
        ] {
            all.push(Screens(vec![
                monitor(0, 0, 2880, 1800, bar, 192),
                monitor(x, y, 3840, 2160, bar, 144),
            ]));
        }
    }
    all
}

/// Windows maximises a window with a frame past the edges of the work area by that frame; what is left as the client
/// is the work area to the pixel, and restoring changes nothing of the size (defect D).
#[test]
fn a_maximised_window_fills_the_work_area_of_whichever_monitor_it_is_on() {
    for screens in arrangements() {
        for monitor in &screens.0 {
            let whole = monitor.work.outside(Edges { top: 11, ..FRAME });
            let computed = whole.inside(Edges { top: 45, ..FRAME });
            let client = frame::client(whole, computed, true);
            assert_eq!(client, monitor.work, "{monitor:?}");
            assert_eq!(screens.of(whole), Some(monitor));
            // A bar that hides itself leaves the work area whole, and is left two pixels of it.
            for (edge, wanted) in [
                (
                    1,
                    Edges {
                        left: 2,
                        ..Edges::default()
                    },
                ),
                (
                    2,
                    Edges {
                        top: 2,
                        ..Edges::default()
                    },
                ),
                (
                    4,
                    Edges {
                        right: 2,
                        ..Edges::default()
                    },
                ),
                (
                    8,
                    Edges {
                        bottom: 2,
                        ..Edges::default()
                    },
                ),
            ] {
                let free = Bars(edge).left_free(monitor.whole, monitor.whole);
                assert_eq!(free, monitor.whole.inside(wanted));
                // Where the client stops short of the edge already, nothing more is taken.
                let short = monitor.whole.inside(Edges {
                    left: 30,
                    top: 30,
                    right: 30,
                    bottom: 30,
                });
                assert_eq!(Bars(edge).left_free(short, monitor.whole), short);
            }
        }
    }
}

#[test]
fn a_window_is_put_whole_inside_the_work_area_and_no_smaller_than_its_least() {
    for screens in arrangements() {
        for monitor in &screens.0 {
            let work = monitor.work;
            for wanted in [
                Pixels::new(work.x - 500, work.y - 500, 1522, 893),
                Pixels::new(work.right() - 50, work.bottom() - 50, 1522, 893),
                Pixels::new(work.x + 100, work.y + 100, 1522, 893),
                Pixels::new(work.x, work.y, 9000, 9000),
                Pixels::new(work.x + 300, work.y + 200, 40, 40),
            ] {
                let put = placed(wanted, (1222, 641), FRAME, work);
                let seen = put.inside(FRAME);
                assert_eq!(seen.common(work), seen, "{wanted:?} on {monitor:?}");
                assert!(put.w >= 1222 && put.h >= 641);
                if wanted.w == 1522 {
                    assert_eq!((put.w, put.h), (1522, 893), "its size is kept");
                }
            }
            let there = Pixels::new(work.x + 100, work.y + 100, 1522, 893);
            assert_eq!(placed(there, (1222, 641), FRAME, work), there);
        }
    }
}

#[test]
fn a_dialog_is_centred_on_its_owner_and_held_inside_the_owners_monitor() {
    for screens in arrangements() {
        for monitor in &screens.0 {
            let work = monitor.work;
            let owner = Pixels::new(work.x + 400, work.y + 300, 1500, 882);
            let (x, y) = centred(owner, (900, 600), work);
            assert_eq!((x, y), (owner.x + 300, owner.y + 141));
            let past = Pixels::new(work.right() - 200, work.y - 600, 1500, 882);
            let (x, y) = centred(past, (900, 600), work);
            assert_eq!((x, y), (work.right() - 900, work.y));
            assert_eq!(centred(owner, (9000, 9000), work), (work.x, work.y));
        }
    }
}

#[test]
fn a_window_whose_monitor_went_away_comes_to_the_nearest_one() {
    for screens in arrangements() {
        let [first, second] = screens.0[..] else {
            panic!("two monitors")
        };
        let window = Pixels::new(second.work.x + 900, second.work.y + 600, 1522, 893);
        assert_eq!(screens.rescued(window, 48, FRAME), None, "it is there");
        let left = Screens(vec![first]);
        let come = left
            .rescued(window, 48, FRAME)
            .expect("nobody could reach it");
        let seen = come.inside(FRAME);
        assert_eq!(seen.common(first.work), seen);
        assert_eq!((come.w, come.h), (1522, 893));
        assert_eq!(left.rescued(come, 48, FRAME), None, "once");
    }
    // Hanging out at a side or below is a person's own doing; its header under the top edge cannot be reached.
    let one = Screens(vec![monitor(0, 0, 2880, 1800, bars()[4], 192)]);
    for (x, y, reached) in [
        (2700, 300, true),
        (-1400, 300, true),
        (300, 1700, true),
        (300, -60, false),
        (2880, 300, false),
        (300, 1752, false),
    ] {
        let window = Pixels::new(x, y, 1522, 893);
        assert_eq!(
            one.rescued(window, 48, FRAME).is_none(),
            reached,
            "({x}, {y})"
        );
    }
}

#[test]
fn a_window_on_two_monitors_is_of_the_one_it_is_mostly_on() {
    let screens = &arrangements()[0];
    let on = |x| {
        screens
            .of(Pixels::new(x, 100, 1000, 500))
            .expect("one")
            .whole
            .x
    };
    assert_eq!(on(2300), 0);
    assert_eq!(on(2500), 2880);
    assert_eq!(on(-4000), 0, "on none: the nearest");
    assert_eq!(on(9000), 2880);
    assert_eq!(Screens::default().of(Pixels::new(0, 0, 9, 9)), None);
}

#[test]
fn windows_says_which_monitors_there_are() {
    let _scope = crate::ui::dpi::PerMonitor::enter();
    let screens = Screens::now();
    assert_eq!(screens.0.iter().filter(|monitor| monitor.first).count(), 1);
    for monitor in &screens.0 {
        assert_eq!(monitor.work.common(monitor.whole), monitor.work);
        assert!(monitor.dpi.dots() >= 96 && monitor.whole.w > 0);
        assert!(Bars::of(monitor.whole).0 < 16);
    }
}
