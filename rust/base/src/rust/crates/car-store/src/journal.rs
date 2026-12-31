//! What happened to a record, written down as it happens, and the pruning that bounds it (store/journal.py).

use car_machine::json::Str;
use car_machine::json::Value;
use rusqlite::Connection;

use crate::errors::Result;
use crate::machine::vocab::STATES;
use crate::machine::{actor_code, event_code, has, reason_code};
use crate::session::Store;
use crate::value::{Row, float_or_null, get, int, integer, number, optional, rows, string, text};

/// Retain the newest entries within both limits, including those of active records.
pub const EVENT_LIMIT: i64 = 5000;
pub const EVENT_MAX_AGE: f64 = 90.0 * 86400.0;

/// One journal entry's fields beside its time and code (`_event`'s keywords).
#[derive(Clone, Debug)]
pub struct Event<'a> {
    pub record: Option<&'a Row>,
    pub from_state: Option<&'a str>,
    pub to_state: Option<&'a str>,
    /// `reason`: None, or any value (a word outside the list is written "other").
    pub reason: Value,
    pub actor: &'a str,
    pub turn_ref: Option<&'a str>,
    pub flags: i64,
    pub value: Option<f64>,
}

impl Default for Event<'_> {
    fn default() -> Self {
        Event {
            record: None,
            from_state: None,
            to_state: None,
            reason: Value::Null,
            actor: "engine",
            turn_ref: None,
            flags: 0,
            value: None,
        }
    }
}

/// `_finite(value, default)`.
pub fn finite(value: Option<f64>, default: Option<f64>) -> Option<f64> {
    match value {
        Some(value) if value.is_finite() => Some(value),
        _ => default,
    }
}

/// `_finite(value)` of a Python value: a finite int or float as a float, else `default`.
pub fn finite_value(value: &Value, default: Option<f64>) -> Option<f64> {
    match value {
        Value::Int(_) | Value::Float(_) => finite(number(value), default),
        _ => default,
    }
}

/// `_event(connection, at, code, ...)`: one content-free entry inside the caller's transaction. An unknown
/// code or reason is stored as "other"; a journal entry is never why a state change fails to commit.
pub fn event(connection: &Connection, at: f64, code: &str, entry: Event<'_>) -> Result<()> {
    let state = |value: Option<&str>| optional(value.filter(|state| has(STATES, state)));
    let flags = if (0..1 << 31).contains(&entry.flags) {
        entry.flags
    } else {
        0
    };
    let parameters = [
        Value::Float(finite(Some(at), Some(0.0)).unwrap_or(0.0)),
        entry
            .record
            .map_or(Value::Null, |record| get(record, "interruption_id").clone()),
        entry
            .record
            .map_or(Value::Null, |record| get(record, "chain_origin_id").clone()),
        string(&event_code(code)),
        state(entry.from_state),
        state(entry.to_state),
        optional(reason_code(&entry.reason).as_deref()),
        string(&actor_code(entry.actor)),
        optional(
            entry
                .turn_ref
                .filter(|turn| matches!(*turn, "recovery" | "failed")),
        ),
        int(flags),
        float_or_null(finite(entry.value, None)),
    ];
    crate::value::execute(
        connection,
        "INSERT INTO events (at, interruption_id, chain_origin_id, code, from_state, to_state, reason, actor, turn_ref, flags, value) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
        &parameters,
    )?;
    connection.execute(
        "DELETE FROM events WHERE at < ?",
        [finite(Some(at), Some(0.0)).unwrap_or(0.0) - EVENT_MAX_AGE],
    )?;
    connection.execute(
        "DELETE FROM events WHERE event_id <= (SELECT event_id FROM events ORDER BY event_id DESC LIMIT 1 OFFSET ?)",
        [EVENT_LIMIT],
    )?;
    Ok(())
}

/// One entry as `events()` gives it.
fn coerced(row: &Row) -> Row {
    let key = get(row, "interruption_id");
    let state = |name: &str| {
        let value = get(row, name);
        if crate::value::is_in(value, STATES) {
            value.clone()
        } else {
            Value::Null
        }
    };
    let turn = get(row, "turn_ref");
    let flags = match get(row, "flags") {
        Value::Int(flags) => Value::Int(flags.clone()),
        _ => int(0),
    };
    let mut out = Row::new();
    let mut put = |name: &str, value: Value| {
        out.insert(crate::value::key(name), value);
    };
    put(
        "event_id",
        match get(row, "event_id") {
            Value::Int(id) => Value::Int(id.clone()),
            _ => Value::Null,
        },
    );
    put(
        "at",
        Value::Float(finite_value(get(row, "at"), Some(0.0)).unwrap_or(0.0)),
    );
    put(
        "interruption_id",
        if crate::machine::ids::is_interruption_id(key, true) {
            key.clone()
        } else {
            Value::Null
        },
    );
    put(
        "code",
        string(&match get(row, "code") {
            Value::Str(code) => event_code(code.as_str().unwrap_or("")),
            _ => "other".to_owned(),
        }),
    );
    put("from_state", state("from_state"));
    put("to_state", state("to_state"));
    put(
        "reason",
        optional(reason_code(get(row, "reason")).as_deref()),
    );
    put(
        "actor",
        string(&match text(get(row, "actor")) {
            Some(actor) => actor_code(actor),
            None => "engine".to_owned(),
        }),
    );
    put(
        "turn_ref",
        if matches!(text(turn), Some("recovery" | "failed")) {
            turn.clone()
        } else {
            Value::Null
        },
    );
    put("flags", flags);
    put(
        "value",
        float_or_null(finite_value(get(row, "value"), None)),
    );
    out
}

impl Store {
    // One optional receipt per result and interruption, outside the versioned state.
    pub(crate) fn remember_entry(&self, id: &str, row: &Row) -> Result<()> {
        let Some(state) = car_machine::pyval::text(get(row, "state")) else {
            return Ok(());
        };
        if !matches!(
            state,
            "submission_unknown"
                | "turn_started"
                | "failed"
                | "retry_budget_exhausted"
                | "no_progress_exhausted"
                | "terminal_failure"
        ) {
            return Ok(());
        }
        let mut db =
            crate::session::connect_with_timeout(&self.receipts()?, std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF; CREATE TABLE IF NOT EXISTS notices (id TEXT,state TEXT,generation TEXT NOT NULL,PRIMARY KEY(id,state))")?;
        let tx = db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO notices VALUES (?,?,?)",
            [id, state, &generation(row)],
        )?;
        tx.execute("DELETE FROM notices WHERE rowid <= (SELECT rowid FROM notices ORDER BY rowid DESC LIMIT 1 OFFSET ?)",[EVENT_LIMIT])?;
        tx.commit()?;
        Ok(())
    }

    fn receipt_seen(&self, id: &str, state: &str, row: &Row) -> Result<bool> {
        let path = self.receipts()?;
        if !path.exists() {
            return Ok(false);
        }
        let db = crate::session::connect_with_timeout(&path, std::time::Duration::ZERO)?;
        db.execute_batch("PRAGMA trusted_schema=OFF")?;
        Ok(db.query_row(
            "SELECT EXISTS(SELECT 1 FROM notices WHERE id=? AND state=? AND generation=?)",
            [id, state, &generation(row)],
            |row| row.get(0),
        )?)
    }

    pub fn entered_before(&self, id: &str, state: &str) -> Result<bool> {
        let in_journal=self.read(|connection| {
            Ok(integer(connection,
                "SELECT EXISTS(SELECT 1 FROM events WHERE interruption_id=?1 AND to_state=?2 AND from_state IS NOT to_state AND event_id > coalesce((SELECT max(event_id) FROM events WHERE interruption_id=?1 AND code IN ('claim','reset_budget')),0))",
                &[string(id), string(state)],
            )? != 0)
        })?;
        if in_journal {
            return Ok(true);
        }
        Ok(self
            .get(id)?
            .is_some_and(|row| self.receipt_seen(id, state, &row).unwrap_or(false)))
    }

    /// `events(interruption_id=None, chain_origin_id=None, limit=500)`: journal entries, oldest first, each
    /// coerced to the vocabulary - never trusted, never a failed read.
    pub fn events(
        &self,
        interruption_id: Option<&str>,
        chain_origin_id: Option<&str>,
        limit: i64,
    ) -> Result<Vec<Row>> {
        let limit = limit.clamp(1, EVENT_LIMIT);
        let (filter, mut parameters) = match (interruption_id, chain_origin_id) {
            (Some(key), _) => ("WHERE interruption_id=?", vec![string(key)]),
            (None, Some(origin)) => ("WHERE chain_origin_id=?", vec![string(origin)]),
            _ => ("", Vec::new()),
        };
        parameters.push(int(limit));
        let found = self.read(|connection| {
            Ok(rows(
                connection,
                &format!("SELECT * FROM (SELECT * FROM events {filter} ORDER BY event_id DESC LIMIT ?) ORDER BY event_id"),
                &parameters,
            )?)
        })?;
        Ok(found.iter().map(coerced).collect())
    }

    /// `usage_checks_shown(since)`: what the last usage reading a person asked for said of each record.
    pub fn usage_checks_shown(&self, since: f64) -> Result<Row> {
        let found = self.read(|connection| {
            Ok(crate::value::tuples(
                connection,
                "SELECT interruption_id, at, reason, flags, value FROM events WHERE event_id IN (SELECT max(event_id) FROM events WHERE code='usage_checked' AND interruption_id IS NOT NULL AND at >= ? GROUP BY interruption_id)",
                &[Value::Float(finite(Some(since), Some(0.0)).unwrap_or(0.0))],
            )?)
        })?;
        let mut shown = Row::new();
        for row in found {
            let [key, at, reason, flags, value] =
                <[Value; 5]>::try_from(row).expect("five columns");
            let flags = match &flags {
                Value::Int(flags) => flags.as_i64().unwrap_or(0),
                _ => 0,
            };
            let (read, why) = if flags & 2 != 0 {
                let index = match number(&value) {
                    Some(index)
                        if (0.0..crate::schedule::NOT_CHECKED.len() as f64).contains(&index) =>
                    {
                        index as usize
                    }
                    _ => crate::schedule::NOT_CHECKED.len() - 1,
                };
                ("not_checked", string(crate::schedule::NOT_CHECKED[index]))
            } else {
                let read = match &reason {
                    Value::Null => "available",
                    other if text(other) == Some("usage_unavailable") => "still_limited",
                    _ => "unknown",
                };
                (read, Value::Null)
            };
            let source = if flags & crate::schedule::USAGE_RESCAN_FLAG != 0 {
                crate::schedule::USAGE_BY_RESCAN
            } else {
                crate::schedule::USAGE_BY_RETRY
            };
            let mut entry = Row::new();
            entry.insert(
                Str::lit("at"),
                Value::Float(finite_value(&at, Some(0.0)).unwrap_or(0.0)),
            );
            entry.insert(Str::lit("read"), string(read));
            entry.insert(Str::lit("lifted"), Value::Bool(flags & 1 != 0));
            entry.insert(Str::lit("why"), why);
            entry.insert(Str::lit("source"), string(source));
            let Ok(name) = key.into_text() else {
                continue;
            };
            shown.insert(name, Value::Object(entry));
        }
        Ok(shown)
    }
}

fn generation(row: &Row) -> String {
    format!(
        "{:?}/{:?}/{:?}",
        get(row, "detected_at"),
        get(row, "attempt_count"),
        get(row, "budget_resets")
    )
}
