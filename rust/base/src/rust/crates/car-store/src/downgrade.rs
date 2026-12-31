//! Putting the state back for an older release: schema 4 for v0.6.11 to v0.6.14, schema 3 for v0.6.0 to
//! v0.6.10, schema 2 for v0.5 (store/downgrade.py). Asked for by hand, never done on its own.
//!
//! Opened as Python opens it - `timeout=10`, `trusted_schema=OFF`, `foreign_keys` OFF (Python's default) -
//! and done in one `BEGIN IMMEDIATE` transaction after a forensic copy.

use std::collections::BTreeSet;
use std::path::Path;

use car_machine::json::Str;
use car_machine::json::Value;
use rusqlite::Connection;

use crate::columns::{SCHEMA_4_COLUMNS, SCHEMA_5_COLUMNS, V2_COLUMNS};
use crate::errors::{Error, Result};
use crate::machine::ids;
use crate::machine::vocab::{CLAIMED, IN_FLIGHT, OBSERVING, V2_STATES, WAITING, WATCHED};
use crate::schema::{
    MARK, SCHEMA_VERSION, TABLES_V4, TABLES_V5, create_interruptions_named, table_set, tables,
};
use crate::session::{Links, connect, utc_stamp, wall_clock};
use crate::tx::{Begin, Tx};
use crate::validate::validated_record;
use crate::value::{
    Row, execute, get, int, integer, key, marks, number, rows, set_lit, string, text, text_of,
    words,
};

/// What each schema-3 state means to a schema-2 reader.
const DOWNGRADE_STATES: &[(&str, &str)] = &[
    ("completed_no_progress", "resumed"),
    ("handed_over", "superseded_by_user"),
    ("outcome_unverified", "resumed"),
    ("recovered", "resumed"),
    ("recovery_turn_failed", "resumed"),
    ("stopped_by_user", "resumed"),
    ("turn_completed", "resumed"),
    ("turn_started", "resumed"),
    ("withdrawn_unconfirmed", "submission_unknown"),
];

/// None where the product's first release wrote the schema of today.
pub const TARGETS: &[i64] = if SCHEMA_VERSION == 5 { &[2, 3, 4] } else { &[] };

/// Withdrawal reasons a schema-4 reader does not know, as the one it settles the same way (sorted).
const NEW_WITHDRAWALS: &[(&str, &str)] = &[
    ("not_delivered_on_open", "not_loaded"),
    ("window_ended", "expired"),
];

/// A withdrawal for Observe only, as the Pause's v0.6.10 knows.
const OBSERVE_WITHDRAWALS: &[(&str, &str)] = &[
    ("observe_only", "paused"),
    ("observe_only_unknown", "paused_unknown"),
];

fn observed(value: &Value) -> Option<&'static str> {
    let word = text(value)?;
    OBSERVE_WITHDRAWALS
        .iter()
        .find(|(from, _)| *from == word)
        .map(|(_, to)| *to)
}

/// `downgrade_state(state_dir, target)`: a newer state rewritten as schema `target`; the report.
pub fn downgrade_state(state_dir: &Path, target: i64, links: &dyn Links) -> Result<Row> {
    downgrade_state_at(state_dir, target, wall_clock(), links)
}

/// `downgrade_state` with `time.time()` given: `now` is what a record made final is stamped with.
pub fn downgrade_state_at(
    state_dir: &Path,
    target: i64,
    now: f64,
    links: &dyn Links,
) -> Result<Row> {
    downgrade_after(state_dir, target, now, links, false, || true)
}

/// The caller holds the watcher mutex. Prepare before copying this schema,
/// or before accepting a verified installation with no state to convert.
pub fn downgrade_after(
    state_dir: &Path,
    target: i64,
    now: f64,
    links: &dyn Links,
    installed: bool,
    prepare: impl FnOnce() -> bool,
) -> Result<Row> {
    if !TARGETS.contains(&target) && !(installed && target == SCHEMA_VERSION) {
        return Err(Error::store(
            "A state can be downgraded to schema 4, 3 or 2 only",
        ));
    }
    let path = state_dir.join(include!("../../car-brand/src/product.in").database);
    if links.is_name_surrogate(state_dir) || links.is_name_surrogate(&path) {
        return Err(Error::store("Cannot open valid auto-resume state"));
    }
    if installed && matches!(path.try_exists(), Ok(false)) {
        return prepare()
            .then(unchanged)
            .ok_or_else(|| Error::store("The state could not be downgraded"));
    }
    if !path.is_file() {
        return Err(Error::store("Cannot open valid auto-resume state"));
    }
    let connection = connect(&path)?;
    let outcome = downgrade_open(&connection, state_dir, target, now, links, prepare);
    drop(connection);
    match outcome {
        Err(Error::Sqlite(_)) => Err(Error::store("The state could not be downgraded")),
        other => other,
    }
}

fn unchanged() -> Row {
    Row::from([
        (Str::lit("changed"), Value::Bool(false)),
        (Str::lit("rows"), Value::Null),
    ])
}

fn downgrade_open(
    connection: &Connection,
    state_dir: &Path,
    target: i64,
    now: f64,
    links: &dyn Links,
    prepare: impl FnOnce() -> bool,
) -> Result<Row> {
    execute(connection, "PRAGMA trusted_schema=OFF", &[])?;
    execute(connection, "PRAGMA foreign_keys=OFF", &[])?;
    let version = integer(connection, "PRAGMA user_version", &[])?;
    if (1..=target).contains(&version) {
        return Ok(unchanged());
    }
    let folders =
        version == crate::folders::owners::VERSION && crate::folders::owners::ours(connection)?;
    if !(3..=SCHEMA_VERSION).contains(&version) && !folders {
        return Err(Error::store(
            "Only a schema-5, schema-4 or schema-3 state can be downgraded",
        ));
    }
    if folders {
        crate::schema::validate_schema(connection, true)?;
    }
    if (version == SCHEMA_VERSION || folders) && !prepare() {
        return Err(Error::store("The state could not be downgraded"));
    }
    // A known refusal must not add a backup on each attempt. Recheck
    // under the writer lock below in case a row changes during the copy.
    if folders {
        check_waiting_roles(connection)?;
    }
    let backup = state_dir.join(format!(
        "state.v{version}-backup-{}.sqlite",
        utc_stamp(wall_clock())
    ));
    execute(
        connection,
        "VACUUM INTO ?",
        &[string(&backup.to_string_lossy())],
    )?;
    let tx = Tx::begin(connection, Begin::Immediate)?;
    let outcome = (|| -> Result<Row> {
        if integer(connection, "PRAGMA user_version", &[])? != version {
            return Err(Error::store(
                "The state changed while it was being downgraded",
            ));
        }
        let mut report = Row::new();
        report.insert(Str::lit("changed"), Value::Bool(true));
        if folders {
            // Preparation itself can leave a releasable withdrawal. Check
            // the final rows under the same writer lock as the reduction.
            check_waiting_roles(connection)?;
            // The copy keeps all owners. A returning watcher can also use
            // the ordinary default-home notes when they can be written.
            let _ = crate::Store::keep_waiting_homes(state_dir, links, connection);
            execute(connection, "DROP TABLE record_folders", &[])?;
        }
        if target == SCHEMA_VERSION {
            // The old reader needs the original six tables, not just a different number.
            if tables(connection)? != table_set(TABLES_V5) {
                return Err(Error::store("Unsupported or malformed state schema"));
            }
            crate::schema::validate_schema(connection, false)?;
        } else if version >= 5 {
            for (name, value) in to_v4(connection, now)? {
                report.insert(name, value);
            }
        }
        if version >= 4 && target <= 3 {
            let fours = count(&report, "made_final");
            for (name, value) in to_v3(connection, now)? {
                report.insert(name, value);
            }
            let total = count(&report, "made_final") + fours;
            set_lit(&mut report, "made_final", int(total));
        }
        let kept = if target == 2 {
            to_v2(connection)?
        } else {
            integer(connection, "SELECT count(*) FROM interruptions", &[])?
        };
        report.insert(Str::lit("rows"), int(kept));
        execute(connection, &format!("PRAGMA user_version={target}"), &[])?;
        if target == SCHEMA_VERSION {
            crate::schema::write_mark(connection)?;
        } else if integer(connection, "PRAGMA application_id", &[])? & 0xFFFF_0000 == MARK {
            execute(connection, "PRAGMA application_id=0", &[])?;
        }
        Ok(report)
    })();
    match outcome {
        Ok(report) => {
            tx.commit()?;
            Ok(report)
        }
        Err(error) => {
            tx.rollback()?;
            Err(error)
        }
    }
}

pub(crate) fn possible_waits() -> (String, Vec<Value>) {
    use crate::machine::vocab::RELEASABLE_WITHDRAWALS;
    let clause = format!(
        "(state IN ({}) OR (state='withdrawn_unconfirmed'
        AND withdraw_deleted=1 AND withdraw_reason IN ({})))",
        marks(WAITING.len()),
        marks(RELEASABLE_WITHDRAWALS.len())
    );
    let mut args = words(WAITING);
    args.extend(words(RELEASABLE_WITHDRAWALS));
    (clause, args)
}

// A promoted or demoted wait keeps its original id. Earlier watchers
// recompute it from today's home_key, then reject a replacement as drift.
// Never rewrite an id that may also name a marker, draft or receipt.
fn check_waiting_roles(connection: &Connection) -> Result<()> {
    let (clause, waiting) = possible_waits();
    let mut compatible = true;
    crate::value::each_row(
        connection,
        &format!(
            "SELECT interruption_id,thread_id,turn_id,completed_at,ordinal,home_key
         FROM interruptions WHERE {clause}"
        ),
        &waiting,
        |row| {
            compatible = compatible
                && car_machine::domain::ids::interruption_id(
                    get(&row, "thread_id"),
                    get(&row, "turn_id"),
                    get(&row, "completed_at"),
                    get(&row, "ordinal"),
                    get(&row, "home_key"),
                )
                .as_deref()
                .ok()
                    == text_of(&row, "interruption_id");
        },
    )?;
    if !compatible {
        return Err(Error::store("The state could not be downgraded"));
    }
    Ok(())
}

fn count(report: &Row, name: &str) -> i64 {
    match get(report, name) {
        Value::Int(found) => found.as_i64().unwrap_or(0),
        _ => 0,
    }
}

/// `downgrade_to_v3(state_dir)`.
pub fn downgrade_to_v3(state_dir: &Path, links: &dyn Links) -> Result<Row> {
    downgrade_state(state_dir, 3, links)
}

/// `downgrade_to_v2(state_dir)`.
pub fn downgrade_to_v2(state_dir: &Path, links: &dyn Links) -> Result<Row> {
    downgrade_state(state_dir, 2, links)
}

/// `_to_v4(connection, now)`: schema 5 as schema 4, inside the caller's transaction.
fn to_v4(connection: &Connection, now: f64) -> Result<Row> {
    if tables(connection)? != table_set(TABLES_V5) {
        return Err(Error::store("Unsupported or malformed state schema"));
    }
    let watched = words(WATCHED);
    let mut outstanding = false;
    // The watcher's default reconciliation window. The engine boundary
    // is exercised against Options::default in setup_forms.
    let window = Value::Float(24. * 3600.);
    crate::value::each_row(
        connection,
        &format!(
            "SELECT state, queue_id, submitted_at, detected_at FROM interruptions WHERE home_key<>'' AND state IN ({})",
            marks(watched.len())
        ),
        &watched,
        |row| {
            outstanding |= text_of(&row, "state") != Some("submission_unknown")
                || car_machine::domain::states::still_followed(
                    &Value::Object(row),
                    &Value::Float(now),
                    &window,
                ) != Ok(false);
        },
    )?;
    if outstanding {
        return Err(Error::store(
            "A continuation sent to another Codex home may still be in its queue; let it settle first",
        ));
    }
    let extra = integer(
        connection,
        "SELECT count(*) FROM interruptions WHERE home_key<>''",
        &[],
    )?;
    let mut report = Row::new();
    report.insert(Str::lit("made_final"), int(0));
    if extra != 0 {
        report.insert(Str::lit("extra_home_rows"), int(extra));
    }
    let (waiting, mut observing) = (words(WAITING), words(OBSERVING));
    // A live one would have refused the transaction above.
    observing.push(string("submission_unknown"));
    let mut made = 0;
    let mut parameters = vec![Value::Float(now)];
    parameters.extend(waiting.iter().cloned());
    made += execute(
        connection,
        &format!(
            "UPDATE interruptions SET state='cancelled', last_error='home_not_watched', cancel_requested=1, outcome_at=? WHERE home_key<>'' AND state IN ({})",
            marks(waiting.len())
        ),
        &parameters,
    )?;
    let mut parameters = vec![Value::Float(now)];
    parameters.extend(observing.iter().cloned());
    made += execute(
        connection,
        &format!(
            "UPDATE interruptions SET state='outcome_unverified', outcome_at=? WHERE home_key<>'' AND state IN ({})",
            marks(observing.len())
        ),
        &parameters,
    )?;
    set_lit(&mut report, "made_final", int(made as i64));
    for (new, old) in NEW_WITHDRAWALS {
        execute(
            connection,
            "UPDATE interruptions SET withdraw_reason=? WHERE withdraw_reason=?",
            &[string(old), string(new)],
        )?;
    }
    for (table, name, _) in SCHEMA_5_COLUMNS.iter().rev() {
        execute(
            connection,
            &format!("ALTER TABLE {table} DROP COLUMN {name}"),
            &[],
        )?;
    }
    execute(connection, "PRAGMA user_version=4", &[])?;
    Ok(report)
}

/// `_to_v3(connection, now)`: schema 4 as schema 3, inside the caller's transaction.
fn to_v3(connection: &Connection, now: f64) -> Result<Row> {
    if tables(connection)? != table_set(TABLES_V4) {
        return Err(Error::store("Unsupported or malformed state schema"));
    }
    let mut report = Row::new();
    for (name, value) in [
        ("short_markers", int(0)),
        ("made_final", int(0)),
        ("postponed", int(0)),
        ("conversations_off", int(0)),
        ("unfollowed_off", int(0)),
        ("observe_only_paused", Value::Bool(false)),
    ] {
        report.insert(key(name), value);
    }
    let (mut short, mut made, mut postponed) = (0i64, 0i64, 0i64);
    let found: Vec<Row> = rows(connection, "SELECT * FROM interruptions", &[])?
        .into_iter()
        .map(|mut row| {
            set_lit(&mut row, "home_key", string(""));
            validated_record(row)
        })
        .collect::<Result<_>>()?;
    let (mut held, mut unfollowed) = (BTreeSet::new(), BTreeSet::new());
    let thread = |row: &Row| text_of(row, "thread_id").unwrap_or_default().to_string();
    for row in &found {
        let record_key = text_of(row, "interruption_id").unwrap_or_default();
        let state = text_of(row, "state").unwrap_or_default();
        let mut changes: Vec<(&str, Value)> = Vec::new();
        let whole = ids::marker(record_key);
        if text_of(row, "marker") != Some(whole.as_str()) {
            short += 1;
            changes.push(("marker", string(&whole)));
            if WATCHED.contains(&state) {
                unfollowed.insert(thread(row));
            }
            if CLAIMED.contains(&state) || IN_FLIGHT.contains(&state) {
                changes.push(("state", string("submission_unknown")));
                changes.push(("queue_id", Value::Null));
                changes.push(("last_error", string("queue_result_unknown_do_not_resend")));
            } else if OBSERVING.contains(&state) {
                changes.push(("state", string("outcome_unverified")));
                changes.push(("outcome_at", Value::Float(now)));
            } else if state == "submission_unknown" {
                changes.push(("queue_id", Value::Null));
            }
            if changes.iter().any(|(name, _)| *name == "state") {
                made += 1;
            }
        }
        if let Some(word) = observed(get(row, "withdraw_reason")) {
            changes.push(("withdraw_reason", string(word)));
            if let Some(error) = observed(get(row, "last_error"))
                && !changes.iter().any(|(name, _)| *name == "last_error")
            {
                changes.push(("last_error", string(error)));
            }
        }
        if WAITING.contains(&state) {
            let not_before = get(row, "not_before");
            if let (Some(before), Some(next)) =
                (number(not_before), number(get(row, "next_retry_at")))
                && before > next
            {
                changes.push(("next_retry_at", not_before.clone()));
                postponed += 1;
            }
            if !matches!(get(row, "hold"), Value::Null) {
                held.insert(thread(row));
            }
        }
        if !changes.is_empty() {
            changes.sort_by(|a, b| a.0.cmp(b.0));
            let assignments = changes
                .iter()
                .map(|(name, _)| format!("{name}=?"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut values: Vec<Value> = changes.into_iter().map(|(_, value)| value).collect();
            values.push(string(record_key));
            execute(
                connection,
                &format!("UPDATE interruptions SET {assignments} WHERE interruption_id=?"),
                &values,
            )?;
        }
    }
    for row in crate::value::tuples(
        connection,
        "SELECT thread_id FROM threads WHERE tier IS NOT NULL AND tier<>'automatic'",
        &[],
    )? {
        held.insert(text(&row[0]).unwrap_or_default().to_string());
    }
    let every: BTreeSet<&String> = held.iter().chain(unfollowed.iter()).collect();
    for thread in every {
        execute(
            connection,
            "INSERT INTO threads (thread_id, enabled) VALUES (?,0) ON CONFLICT(thread_id) DO UPDATE SET enabled=0",
            &[string(thread)],
        )?;
    }
    set_lit(&mut report, "short_markers", int(short));
    set_lit(&mut report, "made_final", int(made));
    set_lit(&mut report, "postponed", int(postponed));
    set_lit(&mut report, "conversations_off", int(held.len() as i64));
    set_lit(&mut report, "unfollowed_off", int(unfollowed.len() as i64));
    if crate::value::truthy(&crate::value::scalar(
        connection,
        "SELECT observe_only FROM settings WHERE singleton=1",
        &[],
    )?) {
        execute(
            connection,
            "UPDATE settings SET enabled=0 WHERE singleton=1",
            &[],
        )?;
        set_lit(&mut report, "observe_only_paused", Value::Bool(true));
    }
    execute(connection, "DROP TABLE notices", &[])?;
    for (table, name, _) in SCHEMA_4_COLUMNS.iter().rev() {
        execute(
            connection,
            &format!("ALTER TABLE {table} DROP COLUMN {name}"),
            &[],
        )?;
    }
    execute(connection, "PRAGMA user_version=3", &[])?;
    Ok(report)
}

/// `_to_v2(connection)`: schema 3 as schema 2, inside the caller's transaction; the rows kept.
fn to_v2(connection: &Connection) -> Result<i64> {
    let mapping = DOWNGRADE_STATES
        .iter()
        .map(|(from, to)| format!("WHEN '{from}' THEN '{to}'"))
        .collect::<Vec<_>>()
        .join(" ");
    let columns = V2_COLUMNS.join(",");
    let selected = V2_COLUMNS
        .iter()
        .map(|name| {
            if *name == "state" {
                format!("CASE state {mapping} ELSE state END")
            } else {
                (*name).to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    create_interruptions_named(connection, "interruptions_v2")?;
    execute(
        connection,
        &format!("INSERT INTO interruptions_v2 ({columns}) SELECT {selected} FROM interruptions"),
        &[],
    )?;
    let kept = integer(connection, "SELECT count(*) FROM interruptions_v2", &[])?;
    execute(connection, "DROP TABLE interruptions", &[])?;
    execute(connection, "DROP TABLE events", &[])?;
    execute(connection, "DROP TABLE watcher_status", &[])?;
    execute(
        connection,
        "ALTER TABLE interruptions_v2 RENAME TO interruptions",
        &[],
    )?;
    execute(
        connection,
        "CREATE INDEX interruptions_thread ON interruptions(thread_id)",
        &[],
    )?;
    let v2 = words(V2_STATES);
    if integer(
        connection,
        &format!(
            "SELECT count(*) FROM interruptions WHERE state NOT IN ({})",
            marks(v2.len())
        ),
        &v2,
    )? != 0
    {
        return Err(Error::store("A state has no schema-2 meaning"));
    }
    execute(connection, "PRAGMA user_version=2", &[])?;
    Ok(kept)
}

#[derive(Debug, Eq, PartialEq)]
pub enum Outgoing {
    Idle,
    InFlight,
    Blocked,
}

/// The outgoing edition's ledger, read without opening it for migration. The plug's
/// watch-only batch is bounded, and an unavailable plug can return no batch at all.
/// Older installations without the handover command can only pass this read-only check.
pub fn outgoing(state: &Path, links: &dyn Links, older: bool) -> Result<Outgoing> {
    let folder = state.join(include!("../../car-brand/src/product.in").advanced_dir);
    let path = folder.join(include!("../../car-brand/src/product.in").advanced_db);
    if [state, &folder, &path]
        .into_iter()
        .any(|p| links.is_name_surrogate(p))
    {
        return Ok(Outgoing::Blocked);
    }
    match path.try_exists() {
        Ok(false) => return Ok(Outgoing::Idle),
        Err(_) => return Ok(Outgoing::Blocked),
        Ok(true) => {}
    }
    let db = Connection::open_with_flags(
        car_machine::pyfile::extended(&path),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    db.execute_batch("PRAGMA trusted_schema=OFF")?;
    // Forms 1 through 3 predate prompts. They must still have a readable
    // records table and may still own an in-flight message.
    let legacy = matches!(integer(&db, "PRAGMA user_version", &[])?, 1..=3);
    if legacy {
        db.prepare("SELECT record_id, capability, thread_id, state, created_at, claimed_at, claims, finished_at FROM records")?;
    }
    if older
        && !legacy
        && db.query_row(
            "SELECT EXISTS(SELECT 1 FROM prompts WHERE state='held' AND reason IS NULL)",
            [],
            |r| r.get(0),
        )?
    {
        return Ok(Outgoing::Blocked);
    }
    let active = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM records WHERE state='in_flight')",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    Ok(if active {
        Outgoing::InFlight
    } else {
        Outgoing::Idle
    })
}

impl crate::Store {
    /// An older watcher sees only the current list. It can release a
    /// withdrawal or send a wait even if removal won before a later Add.
    pub fn removals_clear(&self) -> Result<bool> {
        let (clause, mut args) = possible_waits();
        // A first withdrawal during handover can itself create a wait.
        let sql = format!(
            "SELECT 1 FROM interruptions WHERE home_key<>''
            AND ({clause} OR state IN ('queued','submitting'))"
        );
        self.read(|db| {
            if crate::value::first(db, &sql, &args)?.is_none() {
                return Ok(true);
            }
            let before = args.len();
            for (key, _, removing) in self.watched_folders()? {
                if removing {
                    args.push(string(&key));
                }
            }
            let count = args.len() - before;
            Ok(count == 0
                || crate::value::first(
                    db,
                    &format!("{sql} AND home_key IN ({})", marks(count)),
                    &args,
                )?
                .is_none())
        })
    }

    /// A bounded receipt for the words sent, never the words. This is outside
    /// the versioned state so older readers can still open it unchanged.
    pub fn queue_digest(&self, id: &str, save: Option<&str>) -> Result<Option<String>> {
        use rusqlite::{OpenFlags, OptionalExtension};
        let path = self.receipts()?;
        let mut db = if save.is_some() {
            connect(&path)?
        } else {
            Connection::open_with_flags(
                car_machine::pyfile::extended(&path),
                OpenFlags::SQLITE_OPEN_READ_ONLY,
            )?
        };
        db.busy_timeout(std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        if let Some(hash) = save {
            let tx = db.transaction()?;
            tx.execute_batch("CREATE TABLE IF NOT EXISTS queued_words (id TEXT PRIMARY KEY, digest TEXT NOT NULL)")?;
            tx.execute(
                "INSERT OR REPLACE INTO queued_words VALUES (?,?)",
                [id, hash],
            )?;
            tx.execute_batch("DELETE FROM queued_words WHERE rowid <= (SELECT max(rowid)-1024 FROM queued_words)")?;
            tx.commit()?;
            return Ok(None);
        }
        Ok(db
            .query_row("SELECT digest FROM queued_words WHERE id=?", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }
}
