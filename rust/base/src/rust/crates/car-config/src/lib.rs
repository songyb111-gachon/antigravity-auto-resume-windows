//! car-config: paths, the product version, the one official codex.exe, and the log (PLAN 1.2 row 4).
//!
//! Replaces `config.py` (without its three settings loaders, which read `settings` and so are car-policy's, cut C2),
//! `logbook.py` and the package root's `__version__` (a manifest read, `codex::version`). What only the platform can
//! ask - the registry's long-path switch, the local time zone, whether a build passes the engine checks, which
//! images the app runs - is handed in. Held to the reference tag by `tests/rustdiff/diffs_leaves_config.py`.

#![forbid(unsafe_code)]

// Compile the same table as car-brand without adding an edge to the drawing library.
#[macro_use]
#[path = "../../car-brand/src/literal.rs"]
mod literal;
#[path = "../../car-brand/src/names.rs"]
pub mod names;

/// The application boundary needs only these four facts.
pub const PRODUCT: car_machine::app::spec::ProductSpec = car_machine::app::spec::ProductSpec {
    id: car_machine::app::ids::ProductId::THIS,
    name: names::NAME,
    app: names::APP,
    repository: names::REPO,
};

pub mod codex;
#[cfg(test)]
#[path = "../log_words.rs"]
mod log_words;
pub mod logbook;
mod recorded;
#[rustfmt::skip]
mod logbook_gen;
pub mod paths;
#[rustfmt::skip]
pub mod vocab_gen;
pub mod winpath;

pub use paths::{ConfigError, Links, Os, Paths, Which};
