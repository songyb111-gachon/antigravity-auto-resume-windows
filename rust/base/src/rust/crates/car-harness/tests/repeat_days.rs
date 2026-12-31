//! Whole simulated days of the watcher, standard edition (repeat/days.rs).

#[path = "repeat/days.rs"]
mod days;
#[path = "repeat/heap.rs"]
mod heap;
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use std::sync::Arc;

use car_policy::plug::Guarded;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

#[test]
fn twenty_four_days_leave_what_eight_left() {
    days::check("standard", &|_, _, _| Arc::new(Guarded::null()), &LIMITS);
}

// Measured on this PC, 2026-12-21 (fastfull, `days-std`): from day 4 to day 8, a day, blocks +165 and bytes
// +18,848 against 280 new entries of the limited memories (allowance 310 and 41,500), sqlite 0 (163,704 on
// every day from the second: its limit is 200,000), native -3, state.sqlite +48,128 for 16 recoveries (3,008 each),
// committed -22,528 (and +40,960 a day from day 2 to 4), handles 0, threads 0. The same days on Windows' default
// heap (`days-default`): committed +206,848 and +226,304 a day, caught; the most here lies between the two.
const LIMITS: days::Most = days::Most {
    entry: (3, 450),
    blocks: 100,
    bytes: 10_000,
    sqlite: 1_000,
    sqlite_at_rest: 200_000,
    native: 10_000,
    committed: 100_000,
    state: 4_096,
    recovery: 4_096,
    states: &["config/state.sqlite"],
};

#[test]
fn native_growth_alone_over_sixteen_days_is_found() {
    let mut first = days::Day {
        day: 8,
        ..Default::default()
    };
    for log in ["logs/auto-resume.log.1", "logs/numbers.log.1"] {
        first.files.insert(log.into(), 1);
    }
    let mut last = first.clone();
    last.day = 24;
    assert!(days::judge(&first, &last, &LIMITS).is_empty());
    for rate in [10_001, 100_000] {
        last.native = 16 * rate;
        let wrong = days::judge(&first, &last, &LIMITS);
        assert_eq!(wrong.len(), 1);
        assert!(wrong[0].starts_with(&format!("native grew by {rate} a day")));
    }
}
