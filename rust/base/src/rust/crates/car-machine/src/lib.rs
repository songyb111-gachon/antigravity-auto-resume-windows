//! car-machine: the domain's values (states, ids, errors, vocabularies, usage), the compatibility registry's data
//! types and format, and the Python-compatible JSON writer. Pure: no file, no process, no clock, no Windows call.
//!
//! Each module says which Python module it replaces, and `tests/rustdiff/diffs_leaves_machine.py` holds it to the
//! reference tag's own answers.

// The table of names as literals, for this crate and for every one above it that has no nearer copy.
#[macro_use]
#[path = "../../car-brand/src/literal.rs"]
mod literal;

pub mod app;
pub mod caught;
pub mod compat;
pub mod domain;
pub mod hash;
pub mod json;
pub mod lax;
pub mod localclock;
pub mod pybytes;
pub mod pyfile;
pub mod pytext;
#[rustfmt::skip]
mod alpha_gen;
#[rustfmt::skip]
mod pytext_tables;
pub mod pyval;
pub mod stack;
pub mod textset;
pub mod vocab;
pub mod vocab_beta;
pub mod winpath;
#[rustfmt::skip]
pub mod vocab_gen;
