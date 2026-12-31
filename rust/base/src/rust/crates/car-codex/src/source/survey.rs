//! Whole-home queries require a database. A failure scan still counts as a
//! look at history, so a waiting recovery need not trigger the switch itself.
use super::*;

impl LocalSource {
    pub(super) fn scan<T>(
        &self,
        kind: &str,
        body: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.with_db(kind, About::DatabaseOnly, body)
    }
}

use crate::documented::{self, After, Need};
use std::collections::BTreeMap;

const MAX_THREADS: usize = 1024;
// A 512-page walk cannot include more than 480 distinct turns.
const MAX_ANCHORS: usize = 480;

#[derive(PartialEq)]
struct Anchor {
    turn: String,
    ordinal: i64,
    completed: Value,
}

#[derive(Default)]
pub(super) struct Records {
    entries: BTreeMap<String, Option<Vec<Anchor>>>,
    cursor: [String; 2],
    lane: usize,
    omitted: bool,
    used: bool,
}

impl LocalSource {
    pub(super) fn recorded(&self, id: &str, row: &Row) -> bool {
        matches!(row.get("rollout_ordinal"), Cell::Int(_))
            && self
                .fallback
                .as_ref()
                .and_then(|m| m.records.lock().ok())
                .is_some_and(|r| r.contains(id))
    }

    /// Borrow this home's existing store read. Never collect a position from Codex.
    pub fn recorded_turns(&self, rows: &mut dyn Iterator<Item = &Map>) {
        let Some(memory) = self.fallback.as_ref().filter(|_| documented::on()) else {
            return;
        };
        for row in rows {
            let text = |name: &str| {
                row.get(name)
                    .and_then(pyval::text)
                    .unwrap_or_default()
                    .to_owned()
            };
            let thread = text("thread_id");
            let anchor = Anchor {
                turn: text("turn_id"),
                ordinal: row
                    .get("ordinal")
                    .and_then(whole)
                    .and_then(|n| i64::try_from(n).ok())
                    .unwrap_or(-1),
                completed: row.get("completed_at").cloned().unwrap_or(Value::Null),
            };
            let mut records = memory.records.lock().unwrap_or_else(|p| p.into_inner());
            if !records.add(&thread, anchor) {
                continue;
            }
            drop(records);
            self.discard_snapshot(&thread);
        }
    }
}

impl Records {
    // Choose the next bounded group in cyclic id order, independent of
    // store order. Short ticks without a read cannot skip a group's turn.
    pub(super) fn begin(&mut self, watch: bool) {
        if self.omitted
            && self.used
            && let Some(last) = self.last()
        {
            self.cursor[self.lane] = last;
        }
        self.lane = usize::from(watch);
        self.entries.clear();
        self.omitted = false;
        self.used = false;
    }

    fn last(&self) -> Option<String> {
        self.entries
            .range(..=self.cursor[self.lane].clone())
            .next_back()
            .or_else(|| self.entries.last_key_value())
            .map(|(id, _)| id.clone())
    }

    fn add(&mut self, id: &str, anchor: Anchor) -> bool {
        let group = self
            .entries
            .entry(id.to_owned())
            .or_insert_with(|| Some(Vec::new()));
        let Some(anchors) = group else {
            return false;
        };
        if anchors.contains(&anchor) {
            return false;
        }
        if anchors.len() == MAX_ANCHORS {
            *group = None;
        } else {
            anchors.push(anchor);
        }
        if self.entries.len() > MAX_THREADS
            && let Some(last) = self.last()
        {
            self.entries.remove(&last);
            self.omitted = true;
            return last != id;
        }
        true
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub(super) fn allowed(&mut self, id: &str) -> bool {
        self.used = true;
        match self.entries.get(id) {
            Some(group) => group.is_some(),
            None => !self.omitted,
        }
    }

    /// The reader returns a complete conversation, oldest first in ordinal order.
    /// Only exact matches become integers. Other positions stay local to the read.
    pub(super) fn place(&self, db: &Connection, id: &str) -> Result<()> {
        let anchors = match self.entries.get(id) {
            Some(Some(group)) => group,
            None if !self.omitted => return Ok(()),
            _ => return Err(Error::unavailable()),
        };
        let mut ordered: Vec<_> = anchors.iter().collect();
        ordered.sort_by_key(|a| a.ordinal);
        let rows = sql::query(
            db,
            "SELECT turn_id,completed_at FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal LIMIT 8193",
            &[Param::Text(id)],
        )?;
        if rows.len() > 8192 {
            return Err(Error::unavailable());
        }
        let mut positions = BTreeMap::new();
        let mut next = 0;
        for a in ordered {
            if !(0..SPAN).contains(&i128::from(a.ordinal))
                || !is_uuid(&a.turn)
                || !epoch(&a.completed)?
            {
                return Err(Error::unavailable());
            }
            let at = next
                + rows[next..]
                    .iter()
                    .position(|r| r.at(0).text() == Some(&a.turn))
                    .ok_or_else(Error::unavailable)?;
            if !pyval::eq(&rows[at].at(1).value(), &a.completed) {
                return Err(Error::unavailable());
            }
            positions.insert(at, a.ordinal);
            next = at + 1;
        }
        let (&first, &base) = positions.first_key_value().ok_or_else(Error::unavailable)?;
        let mut number = base - first as i64;
        // Only Tables' private, in-memory connection can be numbered.
        if db.path().is_some_and(|path| !path.is_empty()) {
            return Err(Error::unavailable());
        }
        db.execute_batch("PRAGMA query_only=OFF")?;
        let mut update = db
            .prepare("UPDATE thread_turns SET rollout_ordinal=? WHERE thread_id=? AND turn_id=?")?;
        for (at, row) in rows.iter().enumerate() {
            let value = if let Some(&stored) = positions.get(&at) {
                if stored < number {
                    return Err(Error::unavailable());
                }
                number = stored;
                Param::Int(stored)
            } else {
                Param::Real(number as f64)
            };
            if update.execute(rusqlite::params![value, id, row.at(0).text()])? != 1 {
                return Err(Error::unavailable());
            }
            number += 1;
        }
        db.execute_batch("PRAGMA query_only=ON")?;
        for a in anchors {
            documented::require(
                db,
                Need::After(&After {
                    turn_id: a.turn.clone(),
                    ordinal: a.ordinal,
                }),
            )?;
        }
        Ok(())
    }
}
