//! The installer window shared by setup, maintenance and the Dashboard.
//! Only the carrier and its live adapters perform setup work.
#![forbid(unsafe_code)]
pub mod archive;
pub mod carrier;
#[cfg(test)]
mod contracts;
pub mod dashboard;
pub mod flow;
mod folder;
pub mod handover;
mod inflate;
pub mod input;
mod install;
mod language;
pub mod lines;
pub mod live;
mod log;
pub mod look;
pub mod native;
pub mod notes;
mod pages;
pub mod progress;
pub mod remove;
#[cfg(any(test, feature = "render-job"))]
pub mod render_job;
mod reveal;
pub mod runner;
mod sheet;
pub mod start;
pub mod view;
pub mod window;
pub mod words;
pub use flow::*;
pub use words::Words;
