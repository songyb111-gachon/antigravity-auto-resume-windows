//! The application boundary is shared with the engine.
//!
//! ```compile_fail
//! use app_contract::error::{Answer, Reason};
//! // Two accounts nobody could read are not the same account.
//! let (a, b): (Answer<u8>, Answer<u8>) = (Answer::Unknown(Reason::new("unread")), Answer::Unknown(Reason::new("unread")));
//! assert!(a == b);
//! ```
//! ```compile_fail
//! use app_contract::error::{Answer, Reason};
//! let left: bool = Answer::<bool>::Unknown(Reason::new("unread")).unwrap_or(true);
//! ```
//! ```compile_fail
//! use app_contract::ids::{EventId, ProductId, TurnId};
//! fn failed(_: &EventId) {}
//! failed(&TurnId::read(ProductId::Codex, "00000000-0000-4000-8000-000000000001").unwrap());
//! ```
pub use car_machine::app::{error, evidence, ids, kit, model, spec, traits};
