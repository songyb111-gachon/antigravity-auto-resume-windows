//! car-store: the state this product keeps - one SQLite file, `state.sqlite`, and the rules for writing it.
//!
//! The record layout matches the schema-5 Python store. A disposable table holds a derived index for
//! core and advanced claims. An older writer can ignore it, so every open checks it again.
//!
//! | Python | here |
//! |---|---|
//! | `store/session.py` | [`session`]: the connection, its PRAGMAs, `BEGIN IMMEDIATE` / `BEGIN`, the busy timeout |
//! | `store/schema.py`, `store/columns.py` | [`schema`], [`columns`] (schema 5, the mark) |
//! | `store/migrations.py` | [`migrations`] (1 -> 2 -> 3 -> 4 -> 5) |
//! | `store/validate.py`, `store/errors.py` | [`validate`], [`errors`] |
//! | `store/journal.py` | [`journal`] |
//! | `store/policy.py`, `records.py`, `claims.py`, `actions.py`, `schedule.py` | [`policy`], [`records`], [`claims`], [`actions`], [`schedule`] |
//! | `store/watcher.py`, `notices.py`, `reporting.py` | [`watcher`] |
//! | `store/legacy.py`, `store/downgrade.py` | [`legacy`], [`downgrade`] |
//! | `openstate.py` | [`open`] (cut C3: the Windows calls come in as a trait) |
//!
//! The edition supplies P11 through car-policy's Plug. The ledger savepoint protects main.
//! After P11 answers, core writes the reservation before releasing the consent transaction.
//!
//! Values are Python's: a row is car-machine's [`Value`](car_machine::json::Value) map, so the store's checks
//! keep their dynamic meaning (a REAL column holding text fails its check, `1 == 1.0`). Times passed in are
//! `f64`, as `time.time()` gives them.

#![deny(unsafe_code, unsafe_op_in_unsafe_fn)]

pub mod actions;
pub mod claims;
pub mod codec;
pub mod columns;
pub mod downgrade;
pub mod errors;
mod folders;
// SQLite memory counters are FFI, as is the claim ledger's scoped SQLite callback.
#[allow(unsafe_code)]
pub mod heldmemory;
pub mod journal;
#[allow(unsafe_code)]
pub mod ledger;
pub mod legacy;
pub mod machine;
#[cfg(feature = "soak-probe")]
#[allow(unsafe_code)]
pub mod memprobe;
pub mod migrations;
pub mod open;
pub mod pick;
pub mod plugclaims;
pub mod policy;
pub mod read_batch;
pub mod records;
mod reservations;
pub mod schedule;
pub mod schema;
pub mod session;
mod tx;
pub mod validate;
pub mod value;
pub mod watcher;

pub use errors::{Error, Kind, Result};
pub use legacy::LegacyStore;
pub use schema::{READABLE_FROM, SCHEMA_VERSION};
pub use session::{Options, Store};
pub use value::Row;

/// The bundled SQLite's version (D4 pins it at or above the bundled Python's).
pub fn sqlite_version() -> &'static str {
    rusqlite::version()
}
