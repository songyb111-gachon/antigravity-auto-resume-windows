//! Dashboard and Settings. All commands go through the bridge.
#![forbid(unsafe_code)]

pub mod actions;
pub mod app;
mod bootstrap;
pub mod bridge;
pub mod compat;
pub mod data;
pub mod day;
pub mod display;
#[cfg(test)]
mod drawn;
mod faults;
pub mod header;
pub mod hero;
#[cfg(test)]
mod lacks_tests;
pub mod maintenance;
pub mod own_report;
pub mod page;
pub mod pages;
pub mod plug;
pub mod prompts;
pub mod reopen;
pub mod start;
pub mod timeline;
pub mod tools;
pub mod versions;
