//! Antigravity's files, databases and one program, opened for the pure part (`app_antigravity`) and answered in the words of
//! the boundary (`app_contract`). What anything means is the part's to say; here it is opened, bounded, read and handed over,
//! and the steps of a send are done in the part's order.
//!
//! Every path is an argument. Nothing here looks for a folder, and no default is a real one.

pub mod clock;
pub mod compat;
pub mod data;
pub mod files;
pub mod home;
pub mod meter;
pub mod reader;
pub mod relay;
pub mod sender;
mod win;

/// 32 fresh hex digits, for a request's ID (`uuid4().hex`).
pub use win::nonce;
