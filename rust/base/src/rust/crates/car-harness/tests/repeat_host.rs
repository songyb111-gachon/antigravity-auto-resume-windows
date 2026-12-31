//! The repeat check over a whole Rust watcher, standard edition (v0.6.28 stages 3 and 4): see repeat/host.rs.
//!
//! Its own harness (`harness = false`): it reads the process's own heap, so nothing may run beside it, and a copy of it
//! is the scratch Codex. It opens no window and takes no argument of its own; `CAR_REPEAT_ONLY=bridge-status`,
//! `CAR_REPEAT_ONLY=host-mixed CAR_REPEAT_MIX=100 CAR_REPEAT_SEED=7` ask for a part.

#[path = "../../car-host/tests/common/mod.rs"]
mod common;
#[path = "repeat/host.rs"]
mod host;
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;

fn main() {
    if let Some(code) = host::as_codex() {
        std::process::exit(code);
    }
    host::all("standard", &[], &[], &|| {});
}
