//! Whole simulated days of the watcher, advanced edition (v0.6.28): the standard edition's
//! (src/rust/crates/car-harness/tests/repeat/days.rs) over this edition's plug, with the soak's capabilities on.

mod armed;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/days.rs"]
mod days;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/heap.rs"]
mod heap;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/meter.rs"]
mod meter;
#[path = "armed/plugged.rs"]
mod plugged;
#[path = "../../../../../rust/crates/car-harness/tests/repeat/world.rs"]
mod world;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

#[test]
fn twenty_four_days_leave_what_eight_left() {
    days::check(
        "advanced",
        // Every capability the soak arms, but the two that read every conversation's newest turn at each look
        // (armed::LOOKING): on the days' turned clock every tick is a look, and a day took more than ten minutes here
        // with them on (2026-12-21). The whole watcher's check (repeat_host.rs) has them on.
        &|base, codex, clock| plugged::plug(base, codex, clock, armed::LOOKING),
        // Measured on this PC, 2026-12-21 (fastfull, `days-adv3`, 3,303 s): from day 4 to day 8, a day, blocks +146 and
        // bytes +18,346 (allowance 304 and 40,600), native 0, committed +43,008, handles 0, threads 0; config/advanced/
        // advanced.sqlite +3,072 and state.sqlite +48,128 for 16 recoveries. SQLite held 826,480 on day 1 and 844,520 on
        // day 8, rising more slowly each day as its connections' page caches of 256 KiB each fill: its limit here is
        // 1 MiB, and a cache with no limit (part A, 4 and 5) holds 2 MiB alone.
        &days::Most {
            entry: (3, 450),
            blocks: 100,
            bytes: 10_000,
            sqlite: 1_000,
            sqlite_at_rest: 1 << 20,
            native: 10_000,
            committed: 100_000,
            state: 4_096,
            recovery: 4_096,
            // The journal and samples have their own limits (state/journal.rs, 5,000 entries and 90 days).
            states: &["config/state.sqlite", "config/advanced/advanced.sqlite"],
        },
    );
}
