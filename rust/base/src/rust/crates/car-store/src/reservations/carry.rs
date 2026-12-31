//! A reset can replace a forced stop's turn inside errand_guard. The launch
//! callback has no Store argument. Only that callback, on this thread and for
//! this state directory, can use the writer that is already held.
use super::{CORE, Owner, PLUG, advanced, disagreement, indexed, single};
use crate::{Result, Store, policy::thread_enabled};
use rusqlite::{Connection, OpenFlags, params};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
};

struct Permit {
    state: PathBuf,
    claimed: Option<(String, Owner)>,
}

thread_local! {
    static PERMIT: RefCell<Option<Permit>> = const { RefCell::new(None) };
}

struct Scope;
impl Drop for Scope {
    fn drop(&mut self) {
        PERMIT.set(None);
    }
}

pub(crate) fn guarded<T>(store: &Store, db: &Connection, body: impl FnOnce() -> T) -> Result<T> {
    if PERMIT.with_borrow(Option::is_some) {
        return Err(disagreement());
    }
    let _scope = Scope;
    PERMIT.set(Some(Permit {
        state: store.state_dir.clone(),
        claimed: None,
    }));
    let result = body();
    if let Some((thread, owner)) = PERMIT.take().and_then(|p| p.claimed) {
        // The plug must commit its evidence before the IPC request. If it
        // rolled back, never invent an owner. A crash before main commits
        // leaves durable in_flight evidence for the next check and rebuild.
        let source = advanced(store)?.ok_or_else(disagreement)?;
        if let Some(actual) = single(&source, PLUG, &thread)? {
            if actual != owner {
                return Err(disagreement());
            }
            db.execute(
                "DELETE FROM main.sqlite5_one_open_reservation WHERE thread_id=? AND ledger='plug'",
                [&thread],
            )?;
            owner.save(db, &thread)?;
        }
    }
    Ok(result)
}

/// Called with advanced.sqlite's writer, before committing a carried launch.
/// No guard, a different store or a second attempt cannot authorize a send.
pub fn reserve_carry(
    state: &Path,
    plug: &Connection,
    thread: &str,
    id: &str,
    claims: i64,
) -> Result<bool> {
    PERMIT.with_borrow_mut(|slot| {
        let Some(permit) = slot.as_mut() else {
            return Ok(false);
        };
        if permit.state != state
            || permit.claimed.is_some()
            || plug.is_autocommit()
            || thread.is_empty()
            || id.is_empty()
            || claims < 0
        {
            return Ok(false);
        }
        // The outer guard owns BEGIN IMMEDIATE on main throughout this
        // callback. A second reader cannot race a writer or reserve the
        // plug's file again (issue 72).
        let db = Connection::open_with_flags(
            car_machine::pyfile::extended(
                &state.join(include!("../../../car-brand/src/product.in").database),
            ),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
        if !thread_enabled(&db, thread)?
            || single(&db, CORE, thread)?.is_some()
            || single(plug, PLUG, thread)?.is_some()
        {
            return Ok(false);
        }
        if let Some(old) = indexed(&db, thread)? {
            let closed = "SELECT EXISTS(SELECT 1 FROM records WHERE thread_id=?
                AND record_id=? AND claims=? AND state IN ('waiting','cancelled','finished'))";
            let args = params![thread, old.id, old.generation];
            if old.ledger != "plug" || !plug.query_row(closed, args, |row| row.get::<_, bool>(0))? {
                return Err(disagreement());
            }
        }
        let owner = Owner {
            ledger: "plug".into(),
            id: id.to_owned(),
            generation: claims.checked_add(1).ok_or_else(disagreement)?,
        };
        permit.claimed = Some((thread.to_owned(), owner));
        Ok(true)
    })
}
