//! The base's engine over Antigravity's real reader, meter and sender: files of a made-up Antigravity on disk, the relay's own
//! file protocol, a real store file, and no app, no `agy` and no network.
#[path = "../../../antigravity-io/tests/app/mod.rs"]
mod app;
mod evening;
mod native;
mod reservation;
mod parts;
mod published;
mod rules;
mod scenes;
#[path = "../../../../base/src/rust/crates/car-watcher/src/join/store.rs"]
#[allow(dead_code)]
mod store;
mod tick;
#[path = "../../../antigravity-io/tests/world/mod.rs"]
mod world;
