//! The standard edition's car-core-stub: the program the CODEX_AR_CORE=rust shim starts (tests/rustdiff/shim.py) in
//! the standard lane, with the standard edition's NULL plug. Its body is src/corestub.rs, shared with the advanced
//! edition's stub (the other workspace's example of the same name), which hands that edition's plug instead.

#[path = "../corestub.rs"]
mod corestub;

fn main() {
    corestub::main_with(car_bin::cli::Plugs::null);
}
