//! The repeat check over the Rust engine, standard edition (v0.6.28 stage 3 and 4): every event kind N, 2N and 4N
//! times on a scratch Codex and a clock of its own, what is kept named by the stack that keeps it, each action shown to
//! catch a fault of its own, and all of them in a seeded random order.
//!
//! One test: it reads the process's own heap, so nothing may run beside it. By hand, one action or a long mix:
//! `CAR_REPEAT_ONLY=event-usage-limit cargo test -p car-harness --test repeat_engine -- --nocapture`,
//! `CAR_REPEAT_ONLY=events-mixed CAR_REPEAT_MIX=200 CAR_REPEAT_SEED=7 ...` (the seed is printed and replays the order).

#[path = "repeat/events.rs"]
mod events;
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use std::sync::Arc;

use car_policy::plug::Guarded;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

fn main() {
    if events::helper() {
        return;
    }
    events::all(
        "standard",
        &|_, _, _| Arc::new(Guarded::null()),
        &events::BOUNDED,
        events::ROUNDS,
    );
}
