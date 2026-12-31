//! A derived index in main, so both processes contend for the same unique key.
//! Schema-5 writers cannot maintain it. Compare a fresh projection on every
//! open and rebuild under BEGIN IMMEDIATE only if it changed. No persisted
//! trigger may change an older writer's behaviour.

use std::collections::BTreeMap;
pub(crate) mod carry;

use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::{Error, Result, Store};

// One unique b-tree is both the table and the conversation index. A separate
// rowid would dirty a second page on every grant and release under the writer.
const TABLE: &str = "CREATE TABLE sqlite5_one_open_reservation (
    thread_id TEXT NOT NULL CONSTRAINT one_open_conversation PRIMARY KEY,
    ledger TEXT NOT NULL CHECK (ledger IN ('core','plug','conflict')),
    owner TEXT NOT NULL,
    generation INTEGER NOT NULL
) WITHOUT ROWID";

// Both old readers filter names with LIKE 'sqlite_%'. The wildcard matches
// the digit in sqlite5, outside SQLite's reserved literal sqlite_ prefix.
// This disposable cache must never change the six application tables.
pub(crate) fn ensure(db: &Connection, writing: bool) -> Result<bool> {
    let actual = db
        .query_row(
            "SELECT sql FROM main.sqlite_master WHERE type='table' AND name='sqlite5_one_open_reservation'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()?;
    if actual.is_none() {
        if writing {
            db.execute(TABLE, [])?;
        }
        return Ok(!writing);
    }
    if actual.as_deref() != Some(TABLE) {
        return Err(Error::store("Malformed open reservation index"));
    }
    Ok(false)
}

fn disagreement() -> Error {
    Error::store("Open reservation disagrees with the claim ledgers")
}

#[derive(Debug, PartialEq)]
struct Owner {
    ledger: String,
    id: String,
    generation: i64,
}

impl Owner {
    fn conflict() -> Self {
        Self {
            ledger: "conflict".into(),
            id: String::new(),
            generation: 0,
        }
    }

    fn core(id: &str) -> Self {
        Self {
            ledger: "core".into(),
            id: id.into(),
            generation: 0,
        }
    }

    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            ledger: row.get(1)?,
            id: row.get(2)?,
            generation: row.get(3)?,
        })
    }

    fn save(&self, db: &Connection, thread: &str) -> Result<()> {
        let mut insert = db.prepare_cached(
            "INSERT INTO main.sqlite5_one_open_reservation (thread_id,ledger,owner,generation) VALUES (?,?,?,?)")?;
        if insert.execute(params![thread, self.ledger, self.id, self.generation])? != 1 {
            return Err(disagreement());
        }
        Ok(())
    }
}

// Kept independent of may_be_queued. The comparison at claim time must catch
// either predicate drifting. An uncertain submission can still own a queue row.
const CORE: &str = "SELECT thread_id,'core',interruption_id,0 FROM main.interruptions
    WHERE (state IN ('submitting','queued','withdrawn_unconfirmed')
           OR (state='submission_unknown' AND queue_id IS NOT NULL))";
const PLUG: &str = "SELECT thread_id,
    CASE WHEN state='in_flight' AND typeof(record_id)='text' AND typeof(claims)='integer' AND claims>=0
         THEN 'plug' ELSE 'conflict' END,
    CASE WHEN typeof(record_id)='text' AND length(CAST(record_id AS blob))<=1024 THEN record_id ELSE '' END,
    CASE WHEN typeof(claims)='integer' THEN claims ELSE -1 END
    FROM main.records WHERE typeof(thread_id)='text' AND length(CAST(thread_id AS blob))<=128
    AND (state IS NULL OR state NOT IN ('waiting','cancelled','finished'))";
const INDEX: &str =
    "SELECT thread_id,ledger,owner,generation FROM main.sqlite5_one_open_reservation";

type Owners = BTreeMap<String, Owner>;

fn collect(db: &Connection, sql: &str, owners: &mut Owners) -> Result<()> {
    let mut statement = db.prepare(sql)?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        // Invalid UTF-8 in a plug key cannot equal any conversation id.
        // A bad record id for a valid thread must still block that thread.
        if sql == PLUG && row.get_ref(0)?.as_str().is_err() {
            continue;
        }
        let thread: String = row.get(0)?;
        let owner = match Owner::read(row) {
            Ok(owner) => owner,
            Err(_) if sql == PLUG => Owner::conflict(),
            Err(error) => return Err(error.into()),
        };
        if thread.len() > 128 || owner.id.len() > 1024 || owners.len() >= 65_536 {
            return Err(Error::store("Open reservation index too large"));
        }
        // Preserve both sources. A pre-existing double owner blocks only its
        // own conversation and can never win by row order.
        owners
            .entry(thread)
            .and_modify(|entry| {
                *entry = Owner::conflict();
            })
            .or_insert(owner);
    }
    Ok(())
}

// AdvancedState is not constructed on every Store open. Look only at the
// records projection. In particular never create, upgrade or follow a link
// to the plug's database. Its writer takes main first for every P11 claim.
fn advanced(store: &Store) -> Result<Option<Connection>> {
    let directory = store
        .state_dir
        .join(include!("../../car-brand/src/product.in").advanced_dir);
    let path = directory.join(include!("../../car-brand/src/product.in").advanced_db);
    // A dangling link must never count as an absent ledger. Check the
    // directory before consulting any name below it.
    for (name, folder) in [(&directory, true), (&path, false)] {
        let metadata = match std::fs::symlink_metadata(name) {
            Ok(found) => found,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(disagreement()),
        };
        if store.links.is_name_surrogate(name)
            || (folder && !metadata.is_dir())
            || (!folder && !metadata.is_file())
        {
            return Err(disagreement());
        }
    }
    let db = Connection::open_with_flags(
        car_machine::pyfile::extended(&path),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    // The second handle is only a probe. Do not wait out a second busy
    // timeout while the consent transaction already owns the main writer.
    db.busy_timeout(std::time::Duration::ZERO)?;
    crate::session::cap_page_cache(&db, "main")?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN")?;
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM main.sqlite_master WHERE name='records' AND type='table')",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(disagreement());
    }
    Ok(Some(db))
}

pub(crate) fn rebuild(store: &Store, db: &Connection, writing: bool) -> Result<bool> {
    if !store.indexed {
        return Ok(false);
    }
    if ensure(db, writing)? {
        return Ok(true);
    }
    let mut expected = Owners::new();
    collect(db, CORE, &mut expected)?;
    let plug = advanced(store)?;
    if let Some(plug) = &plug {
        collect(plug, PLUG, &mut expected)?;
    }
    let mut found = Owners::new();
    collect(db, INDEX, &mut found)?;
    if found == expected {
        return Ok(false);
    }
    if !writing {
        return Ok(true);
    }
    db.execute("DELETE FROM main.sqlite5_one_open_reservation", [])?;
    for (thread, owner) in expected {
        owner.save(db, &thread)?;
    }
    Ok(false)
}

// A damaged conversation must not pick a winner by row order.
fn single(db: &Connection, base: &str, thread: &str) -> Result<Option<Owner>> {
    let sql = format!("{base} AND thread_id=? LIMIT 2");
    single_query(db, &sql, thread)
}

fn single_query(db: &Connection, sql: &str, thread: &str) -> Result<Option<Owner>> {
    let mut statement = db.prepare_cached(sql)?;
    let mut rows = statement.query([thread])?;
    let owner = rows.next()?.map(Owner::read).transpose()?;
    if rows.next()?.is_some() {
        return Err(disagreement());
    }
    Ok(owner)
}

fn indexed(db: &Connection, thread: &str) -> Result<Option<Owner>> {
    Ok(db.prepare_cached("SELECT thread_id,ledger,owner,generation FROM main.sqlite5_one_open_reservation INDEXED BY sqlite_autoindex_sqlite5_one_open_reservation_1 WHERE thread_id=?")?
        .query_row([thread], Owner::read).optional()?)
}

fn attached(db: &Connection) -> Result<bool> {
    let mut query = db.prepare_cached("PRAGMA database_list")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(1)? == "advanced" {
            return Ok(true);
        }
    }
    Ok(false)
}

fn plug_owner(db: &Connection, thread: &str) -> Result<Option<Owner>> {
    // Reuse the same indexed lookup on either side of the ledger call.
    static SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let projection = PLUG.replace("main.records", "advanced.records");
        format!("{projection} AND thread_id=? LIMIT 2")
    });
    single_query(db, &SQL, thread)
}

impl Store {
    // A positive answer means the plug's old checks must also hold the claim.
    pub(crate) fn check_open(
        &self,
        db: &Connection,
        thread: &str,
        exclude: &str,
        others: i64,
    ) -> Result<bool> {
        let core = single(db, CORE, thread)?;
        if i64::from(core.as_ref().is_some_and(|owner| owner.id != exclude)) != others {
            return Err(disagreement());
        }
        let saved = indexed(db, thread)?;
        let reader;
        let (source, prefix, plug) = if attached(db)? {
            (db, "advanced", plug_owner(db, thread)?)
        } else {
            reader = advanced(self)?;
            match reader.as_ref() {
                Some(reader) => (reader, "main", single(reader, PLUG, thread)?),
                None if saved == core => return Ok(false),
                None => return Err(disagreement()),
            }
        };
        if plug
            .as_ref()
            .is_some_and(|p| p.ledger != "plug" || p.id.is_empty())
            || (core.is_some() && plug.is_some())
        {
            return Err(disagreement());
        }
        // The plug finishes on its own connection, sometimes inside an
        // errand which deliberately detaches it from main. Consume that
        // receipt only for the very same claim, before comparing the sets.
        if let Some(old) = &saved
            && old.ledger == "plug"
            && core.is_none()
            && plug.is_none()
            && source.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM {prefix}.records WHERE thread_id=? AND record_id=?
                 AND claims=? AND state IN ('waiting','cancelled','finished'))"
                ),
                params![thread, old.id, old.generation],
                |r| r.get::<_, bool>(0),
            )?
        {
            db.execute(
                "DELETE FROM main.sqlite5_one_open_reservation WHERE thread_id=?",
                [thread],
            )?;
            return Ok(false);
        }
        if saved.as_ref() != core.as_ref().or(plug.as_ref()) {
            return Err(disagreement());
        }
        Ok(plug.is_some())
    }
}

pub(crate) fn grant_core(db: &Connection, row: &crate::Row, plug: bool) -> Result<()> {
    let (thread, id) = identity(row)?;
    if plug || (attached(db)? && plug_owner(db, thread)?.is_some()) {
        return Err(disagreement());
    }
    // Both a normal claim and an eligible resend start without an owner.
    Owner::core(id).save(db, thread)
}

pub(crate) fn grant_plug(
    store: &Store,
    db: &Connection,
    thread: &str,
    id: &str,
    busy: bool,
) -> Result<()> {
    if busy || single(db, CORE, thread)?.is_some() {
        return Err(disagreement());
    }
    let owner = if attached(db)? {
        plug_owner(db, thread)?
            .filter(|owner| owner.id == id && owner.ledger == "plug" && owner.generation > 0)
            .ok_or_else(disagreement)?
    } else {
        // A real edition with a records file must have used the attachment.
        // A generic plug may keep its own ledger outside SQLite.
        if advanced(store)?.is_some() || id.is_empty() {
            return Err(disagreement());
        }
        Owner {
            ledger: "plug".into(),
            id: id.into(),
            generation: 0,
        }
    };
    owner.save(db, thread)
}

fn identity(row: &crate::Row) -> Result<(&str, &str)> {
    use crate::value::text_of;
    Ok((
        text_of(row, "thread_id").ok_or_else(disagreement)?,
        text_of(row, "interruption_id").ok_or_else(disagreement)?,
    ))
}

fn open(row: &crate::Row) -> Result<bool> {
    use crate::value::get;
    crate::machine::may_be_queued(get(row, "state"), get(row, "queue_id"))
}

impl Store {
    pub(crate) fn close_reservation(&self, db: &Connection, row: &crate::Row) -> Result<()> {
        if !self.indexed {
            return Ok(());
        }
        let (thread, id) = identity(row)?;
        db.execute(
            "DELETE FROM main.sqlite5_one_open_reservation WHERE thread_id=? AND ledger='core' AND owner=?",
            [thread, id],
        )?;
        Ok(())
    }

    pub(crate) fn reservation_changed(
        &self,
        db: &Connection,
        before: &crate::Row,
        after: &crate::Row,
    ) -> Result<()> {
        if !self.indexed {
            return Ok(());
        }
        match (open(before)?, open(after)?) {
            (true, false) => self.close_reservation(db, before),
            (false, true) => {
                let (thread, id) = identity(after)?;
                Owner::core(id).save(db, thread)
            }
            _ => Ok(()),
        }
    }
}

pub(crate) fn owns_core(store: &Store, db: &Connection, row: &crate::Row) -> Result<bool> {
    let (thread, id) = identity(row)?;
    Ok(indexed(db, thread)? == Some(Owner::core(id)) && !store.check_open(db, thread, id, 0)?)
}

pub(crate) fn owns_plug(store: &Store, db: &Connection, thread: &str, id: &str) -> Result<bool> {
    Ok(
        indexed(db, thread)?.is_some_and(|owner| owner.ledger == "plug" && owner.id == id)
            && store.check_open(db, thread, id, 0)?,
    )
}
