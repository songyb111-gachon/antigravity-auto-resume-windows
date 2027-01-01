//! The base's engine over Antigravity's real reader, meter and sender: files of a made-up Antigravity on disk, the relay's own
//! file protocol, a real store file, and no app, no `agy` and no network.
#[path = "../../../antigravity-io/tests/app/mod.rs"]
mod app;
mod boundary_parity;
mod control;
mod engine_parity;
mod evening;
mod log;
mod native;
mod notices;
mod parts;
mod published;
mod report;
mod rescan;
mod reservation;
mod rules;
mod scenes;
mod state;
#[path = "../../../../base/src/rust/crates/car-watcher/src/join/store.rs"]
#[allow(dead_code)]
mod store;
mod surface_engine;
mod surface_parity;
mod surface_store;
mod tick;
mod upgrade;
#[path = "../../../antigravity-io/tests/world/mod.rs"]
mod world;
