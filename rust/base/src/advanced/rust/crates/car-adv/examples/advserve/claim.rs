//! P11 over the proxy (seat proxy3): the plug's ledger asked inside core's claim, answered by car-adv's ledger.
//!
//! Core's claim runs in the test's process (the scenario proxy's store is the test's own), inside its
//! `BEGIN IMMEDIATE` and under a savepoint (`store/ledger.py` `_ledger_holds`); there `Runtime.claim` (advproxy
//! runtime.py) reads the file of the claim's connection (`PRAGMA database_list`, which the ledger's authorizer lets
//! through) and sends it here. car-adv's `Runtime::claim` then runs on a connection of this process's own to that
//! file, in a deferred transaction: it reads core's rows under the shared lock the claim's reserved lock allows (core
//! writes nothing of its own before it asks the ledger - `reserve_record`, `record_guard`, `reserve_detailed`), and
//! writes only into the advanced file it attaches itself, as on core's connection. What it wrote commits when it
//! defers and is taken back when it holds or raises - the reference's savepoint, whose `ROLLBACK TO` the claim takes
//! on the same answers. Nothing of core's file is written here, and no file is made: a path that is not there is no
//! connection, as a ledger handed none.

use car_policy::plug::{Alternative, Ledger};
use rusqlite::{Connection, OpenFlags};

use crate::Fault;

/// The claim's file as car-adv's ledger reads it: this process's connection to it.
struct OnFile<'a> {
    connection: Option<&'a Connection>,
}

impl Ledger for OnFile<'_> {
    fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        let Some(connection) = self.connection else {
            return false;
        };
        with(connection);
        true
    }
}

type Answered = Result<Option<Alternative>, car_adv::runtime::Raise>;

/// `body` asked with a ledger over `file` (None: no connection); its writes committed when it answers DEFER (None),
/// taken back otherwise.
pub fn on_file(
    file: Option<&str>,
    body: impl FnOnce(&mut dyn Ledger) -> Answered,
) -> Result<Option<Alternative>, Fault> {
    let opened = file
        .filter(|file| !file.is_empty())
        .and_then(|file| Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE).ok());
    let Some(connection) = opened else {
        return Ok(body(&mut OnFile { connection: None })?);
    };
    let begun = connection
        .busy_timeout(std::time::Duration::from_secs(10))
        .and_then(|()| connection.execute_batch("BEGIN"));
    if begun.is_err() {
        return Ok(body(&mut OnFile { connection: None })?);
    }
    let answered = body(&mut OnFile {
        connection: Some(&connection),
    });
    let ending = if matches!(answered, Ok(None)) {
        "COMMIT"
    } else {
        "ROLLBACK"
    };
    if connection.execute_batch(ending).is_err() {
        let _ = connection.execute_batch("ROLLBACK");
        if ending == "COMMIT" {
            return Err(Fault::class("OperationalError"));
        }
    }
    Ok(answered?)
}
