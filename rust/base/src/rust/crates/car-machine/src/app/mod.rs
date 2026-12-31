//! The boundary between the shared core and one application (contract steps B1 and B2).
//!
//!
//! An application part says what it saw. It never says that something may be sent: nothing here stands for a permission,
//! and an answer it cannot give is [`error::Answer::Unknown`], which no method turns into a value.
//!
//! * [`ids`] - the validated names: which conversation, which event, which quota.
//! * [`error`] - an answer, a failed read, and a list that knows whether it is whole.
//! * [`evidence`] - what a part reports: a failure, a second look, what came after, usage, pending messages.
//! * [`traits`] - the five traits an application implements, and [`traits::Application`].
//! * [`spec`] - the eight tables a product is built with, and the check that they agree.
//! * [`kit`] - test support: the checks every application part is run through.

pub mod error;
pub mod evidence;
pub mod ids;
pub mod kit;
pub mod model;
pub mod spec;
mod this_product;
pub mod traits;
