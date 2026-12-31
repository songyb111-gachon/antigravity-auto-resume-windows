//! Replay the equal stretches 2N..4N, 4N..6N and 6N..8N without starting a window.
#[path = "../../car-harness/tests/repeat/recorded.rs"]
mod meter;
#[path = "../../car-harness/tests/repeat/windows.rs"]
mod windows;

use std::collections::BTreeMap;
use windows::{NAMES, ROOMS, Room};

fn kept(rooms: &[Room; 10], name: &str, changes: [i64; 3]) -> bool {
    let at = NAMES.iter().position(|&each| each == name).unwrap();
    let mut row = [0; 10];
    // Flat through 2N. Even a leak starting in the second interval must be found.
    let mut readings = vec![row, row];
    for change in changes {
        row[at] += change;
        readings.push(row);
    }
    let more = readings.split_off(3);
    let (kept, once) = windows::judge(
        6,
        rooms,
        &mut readings,
        &BTreeMap::new(),
        |rows| rows.extend(more),
        BTreeMap::new,
    );
    assert_eq!(readings.len(), 5);
    assert_eq!(kept.len() + once.len(), 1);
    assert!(kept.iter().chain(&once).all(|line| line.starts_with(name)));
    !kept.is_empty()
}

#[test]
fn software_drawing_gives_back_memory() {
    let rooms = windows::drawn(true);
    for (run, changes) in [
        ("52155075803 waits", [27, -53, 92]),
        ("52127071599 days", [27, 32, -3]),
        ("c60ab9543 pages", [81, 32, -3]),
    ] {
        assert!(
            !kept(&rooms, "native", changes.map(|n| n * 100_000)),
            "{run}"
        );
    }
}

#[test]
fn only_drawing_memory_needs_three_rises_past_its_room() {
    for rooms in [ROOMS, windows::drawn(true)] {
        for (at, &name) in NAMES.iter().enumerate().take(9) {
            let limit = rooms[at].floor;
            let leak = limit + 1;
            assert!(kept(&rooms, name, [leak; 3]), "{name}");
            for changes in [[leak, limit, leak], [leak, 2 * leak, -1]] {
                assert_eq!(
                    kept(&rooms, name, changes),
                    !matches!(name, "native" | "committed"),
                    "{name}"
                );
            }
        }
    }
    assert!(kept(&ROOMS, "native", [100_000; 3]));
    assert!(kept(&ROOMS, "outside", [4 << 20; 3]));
}
