//! One adapter through which the engine and the scheduler run any app that implements the boundary [`car_machine::app`].
//!
//! A product writes its traits and its tables. [`Join`] holds them, [`AppSource`] answers the engine's and the scheduler's
//! `Source` from them, and [`AppBackend`] its `Backend`, the one send included. What a person chose, the store, the
//! budgets and every decision stay the engine's.
//!
//! The one rule of the whole crate: a fact nobody knows is an error the engine holds or refuses at. It is never "nothing",
//! zero, an empty list or "not running". Codex keeps its own join (car-watcher's `join/codex.rs`) and none of this runs
//! for it.

#![forbid(unsafe_code)]

mod backend;
mod fill;
pub mod hands;
mod history;
mod join;
mod memory;
mod rows;
mod rules;
mod steps;
pub use rules::{Rules, WindowLabel};
mod send;
mod source;
mod stops;
mod usage;
mod waiting;

pub use backend::AppBackend;
pub use fill::Filled;
pub use join::{App, Join, NotJoined, Parts};
pub use source::AppSource;
pub use usage::{Stopped, Verdict, decide};

/// The seams this crate fills, for a crate that asks the adapter and names no engine.
pub use car_engine::seam::{Backend, LaunchGuard, Source, UsageImage};
pub use car_scheduler::Source as WatchSource;
