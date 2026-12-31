//! The adapter over a made-up app: every question under every fault, and the engine's own tick over a real store file.
//! One program, so that a run starts one fresh exe.

mod app;
mod bad;
mod judge;
mod notices;
mod pools;
mod resend;
mod rig;
mod scenes;
mod sends;
#[path = "../../../car-watcher/src/join/store.rs"]
#[allow(dead_code)]
mod store;
mod table;
mod tick;
mod units;
mod world;

mod carried;
