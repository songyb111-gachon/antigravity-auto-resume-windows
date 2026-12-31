//! The edition's plug's own work, claimed and guarded as core's is (`store/plugclaims.py`, v0.6.14; seat S7.2a).
//!
//! What a plug answers and core carries out of its own is held to the same write lock as core's claims and launches:
//! P8's errand makes its one irrevocable write - a request to Codex - inside [`Store::errand_guard`], which a Pause,
//! Observe only or quiet hours that committed first refuse. The standard edition's plug answers none of it, so none of
//! this runs there.
//!
//! A record of the plug's own (P2, engine/plugrecords.rs) is claimed in [`Store::reserve_record`], which reads consent
//! and quiet hours again and asks the plug's ledger (P11, [`crate::ledger`]), and launched inside
//! [`Store::record_guard`], which reads consent again and asks the ledger once more (seat S7.2a2).

use car_machine::json::Str;
use car_machine::json::{Map, Value};
use car_policy::plug::{Guarded, Point};

use crate::claims::OwnerCheck;
use crate::errors::{Error, Result};
use crate::ledger::ledger_holds;
use crate::machine::policy::gates::HELD;
use crate::policy::thread_enabled;
pub use crate::reservations::carry::reserve_carry;
use crate::session::{Store, read_settings};
use crate::validate::{now as check_now, uuid};
use car_policy::classify::gates::{OBSERVE_ONLY, QUIET_HOURS};

/// (claimed, refusing gate, reason), as `reserve_detailed` answers.
pub type Claimed = (bool, Option<String>, Option<String>);

fn refused(gate: &str, reason: &str) -> Claimed {
    (false, Some(gate.to_owned()), Some(reason.to_owned()))
}

/// `record[name]`: KeyError where the record has none.
fn field<'a>(record: &'a Map, name: &str) -> Result<&'a Value> {
    record
        .get(name)
        .ok_or_else(|| Error::Python("KeyError", format!("'{name}'")))
}

/// `dict(record, phase=phase)`.
fn phased(record: &Map, phase: &str) -> Value {
    let mut told = record.clone();
    told.insert(Str::lit("phase"), Value::from(phase));
    Value::Object(told)
}

impl Store {
    /// `with store.errand_guard(held=held) as permitted:` - `body` runs inside one write transaction with `permitted`:
    /// recovery on and not only observed, read under the lock, and nothing `held` says (asked only where the store
    /// permits). A `held` that raises ends the guard with its exception, as the reference's context manager does.
    ///
    /// Seat fix72 (issue #72, an intended difference from v0.6.26): the transaction reserves core's file alone
    /// ([`Store::transaction_alone`]) - not the plug's advanced.sqlite its ledger attached to this connection in an
    /// earlier claim - so an errand that writes its own state inside the guard (window_anchor's start stamp, the reset
    /// message's launch) never waits on a lock its own thread holds. The permission is read under core's write lock as
    /// before, and a Pause that commits first still refuses it.
    pub fn errand_guard<T>(
        &self,
        held: Option<&mut dyn FnMut() -> std::result::Result<bool, &'static str>>,
        body: impl FnOnce(bool) -> T,
    ) -> Result<T> {
        self.transaction_alone(|connection| {
            let settings = read_settings(connection)?;
            let on = |name: &str| matches!(settings.get(name), Some(Value::Bool(true)));
            let mut permitted = on("enabled") && !on("observe_only");
            if permitted && let Some(held) = held {
                permitted = !held().map_err(|class| Error::Python(class, String::new()))?;
            }
            if permitted && self.indexed {
                crate::reservations::carry::guarded(self, connection, || body(true))
            } else {
                Ok(body(permitted))
            }
        })
    }

    /// `reserve_record(record, now, ledger=ledger, quiet_until=quiet_until)`: claim the right to send a record of the
    /// plug's own - consent read again (recovery on, not only observed, the conversation on), quiet hours, nothing of
    /// core's queued in the conversation, then the plug's ledger with `phase` "claim" and RECORDS carried. Anything
    /// but DEFER, or a ledger that raised, holds it; NULL's plug claims none.
    pub fn reserve_record(
        &self,
        record: &Map,
        now: f64,
        ledger: &Guarded,
        quiet_until: Option<f64>,
    ) -> Result<Claimed> {
        check_now(now)?;
        if ledger.is_null() {
            return Ok(refused("submission_safe", HELD));
        }
        let thread = field(record, "thread_id")?;
        uuid(thread, "thread_id")?;
        let thread = match thread {
            Value::Str(thread) => thread.as_str().unwrap_or_default().to_owned(),
            _ => return Err(Error::store("Invalid thread_id")),
        };
        self.transaction(|connection| {
            let settings = read_settings(connection)?;
            let on = |name: &str| crate::value::truthy(crate::value::get(&settings, name));
            if !on("enabled") {
                return Ok(refused("consent", "paused"));
            }
            if on("observe_only") {
                return Ok(refused("consent", OBSERVE_ONLY));
            }
            if !thread_enabled(connection, &thread)? {
                return Ok(refused("consent", "thread_disabled"));
            }
            if quiet_until.is_some() {
                return Ok(refused("schedule", QUIET_HOURS));
            }
            let exclude = match field(record, "record_id")? {
                Value::Str(id) => id.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            };
            let (others, owner) =
                self.claim_owners(connection, &Value::from(thread.as_str()), Some(&exclude))?;
            if others != 0 {
                return Ok(refused("submission_safe", "other_recovery_in_flight"));
            }
            if ledger_holds(
                connection,
                ledger,
                self.links.as_ref(),
                &phased(record, "claim"),
                now,
                &[Point::Records],
            )? {
                return Ok(refused("submission_safe", HELD));
            }
            if let OwnerCheck::Indexed { plug: busy } = owner {
                crate::reservations::grant_plug(self, connection, &thread, &exclude, busy)?;
            }
            Ok((true, None, None))
        })
    }

    /// `with store.record_guard(record, ledger, now) as permitted:` - the launch guard of a record of the plug's own:
    /// consent read under the write lock, and the ledger asked in the same transaction with `phase` "launch".
    pub fn record_guard<T>(
        &self,
        record: &Map,
        ledger: &Guarded,
        now: f64,
        body: impl FnOnce(bool) -> T,
    ) -> Result<T> {
        let consent = |connection: &rusqlite::Connection| {
            let settings = read_settings(connection)?;
            let on = |name: &str| crate::value::truthy(crate::value::get(&settings, name));
            let mut permitted = !ledger.is_null() && on("enabled") && !on("observe_only");
            if permitted {
                permitted = match field(record, "thread_id")? {
                    Value::Str(thread) => {
                        thread_enabled(connection, thread.as_str().unwrap_or_default())?
                    }
                    _ => true, // no row is found for an id that is not text
                };
            }
            if permitted && self.indexed {
                let thread = crate::value::text_of(record, "thread_id");
                let id = crate::value::text_of(record, "record_id");
                permitted = match (thread, id) {
                    (Some(thread), Some(id)) => {
                        crate::reservations::owns_plug(self, connection, thread, id)?
                    }
                    _ => false,
                };
            }
            if permitted {
                permitted = !ledger_holds(
                    connection,
                    ledger,
                    self.links.as_ref(),
                    &phased(record, "launch"),
                    now,
                    &[Point::Records],
                )?;
            }
            Ok(permitted)
        };
        self.launch_guard(consent, |answer| body(answer == Some(true)))
    }
}

#[cfg(test)]
mod fix72 {
    //! Seat fix72 (issue #72): core's errand guard reserves core's file alone, whatever a plug's ledger attached.
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use crate::session::{Links, Store};

    struct NoLinks;

    impl Links for NoLinks {
        fn is_symlink(&self, _path: &std::path::Path) -> bool {
            false
        }
    }

    #[test]
    fn the_errand_guard_reserves_cores_file_alone() {
        let folder =
            std::env::temp_dir().join(format!("car-v0627-fix72-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let store = Store::open(&folder, Arc::new(NoLinks)).expect("a store");
        store
            .set_enabled(true, 1_800_000_000.0)
            .expect("recovery on");
        let thread = "0a1b2c3d-0006-7000-8000-000000000042";
        store
            .set_thread_enabled(thread, false, "gui", Some(1_800_000_001.0))
            .unwrap();
        let file = folder.join("plugged.sqlite");
        let own = rusqlite::Connection::open(&file).expect("the plug's own connection");
        own.busy_timeout(Duration::from_millis(1500))
            .expect("a short busy time");
        own.execute_batch("CREATE TABLE t (x INTEGER)")
            .expect("the plug's table");
        let attach = format!(
            "ATTACH DATABASE '{}' AS plugged",
            file.to_string_lossy().replace('\'', "''")
        );
        // A claim's ledger attached the plug's file to core's connection (P11), and left it there.
        store.connection().execute_batch(&attach).expect("attached");
        let started = Instant::now();
        let written = store
            .errand_guard(None, |permitted| {
                assert!(permitted, "recovery is on");
                assert!(!store.thread_enabled(thread).unwrap());
                assert!(!store.connection().is_autocommit());
                own.execute_batch("INSERT INTO t VALUES (1)")
                    .map_err(|error| error.to_string())
            })
            .expect("the guard");
        assert_eq!(
            written,
            Ok(()),
            "the plug's own write inside the errand guard"
        );
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
        // Attached again, as the next claim's ledger attaches it: core's other transactions reserve it as before.
        store
            .connection()
            .execute_batch(&attach)
            .expect("attached again");
        let refused = store
            .transaction(|_| Ok(own.execute_batch("INSERT INTO t VALUES (2)").is_err()))
            .expect("a transaction");
        assert!(refused, "only the errand guard lets the plug's file go");
        drop(own);
        drop(store);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
