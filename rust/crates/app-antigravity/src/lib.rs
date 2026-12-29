//! What Antigravity Auto Resume needs to know about Antigravity. Pure: no file, no process, no clock, no Windows call.

mod casefold;
pub mod cli;
pub mod delivery;
mod delivery_budget;
mod digest;
mod error_detail;
mod error_kind;
pub mod errors;
pub mod folder;
pub mod forbidden;
mod json_input;
pub mod listing;
pub mod models;
pub mod passed;
pub mod proof;
pub mod quota;
mod quota_parse;
pub mod readiness;
pub mod relay;
mod step_id;
pub mod steps;
pub mod task;
pub mod text;
mod time;
mod version_word;
pub mod wire;
