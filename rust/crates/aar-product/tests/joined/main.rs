//! The base's engine over Antigravity's real reader, meter and sender: files of a made-up Antigravity on disk, the relay's own
//! file protocol, a real store file, and no app, no `agy` and no network.
#[path = "../../../antigravity-io/tests/app/mod.rs"]
mod app;
mod control;
mod evening;
mod log;
mod native;
mod notices;
mod parity;
mod parity_engine;
mod parity_store;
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
mod tick;
mod upgrade;
#[path = "../../../antigravity-io/tests/world/mod.rs"]
mod world;
