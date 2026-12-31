//! Shared vocabulary, data helpers and the advanced runtime's reentrant turn.

#![forbid(unsafe_code)]

pub mod contracts;
pub mod jsonx;
pub mod kept;
pub mod pytime;
pub mod raised;
mod turn;
pub mod vocabulary;
#[rustfmt::skip]
mod vocabulary_gen;

pub use turn::{Gil, outside_the_gil};

/// The original measurement list for tests comparing the extended vocabulary to the tag.
pub mod reference {
    pub use crate::vocabulary_gen::Measurement;
}
