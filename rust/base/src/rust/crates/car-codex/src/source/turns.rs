//! One turn's lifecycle: stalled_turns, turn_observation, progress, item counts, markers, projection, activity.

use super::*;
use projections::Projection;

impl LocalSource {
    /// `stalled_turns(since, quiet_seconds, now)`: conversations whose latest turn is still in progress and recorded
    /// nothing new for `quiet_seconds` (v0.6.11, a needs-you notice): lifecycle columns and its newest item's time,
    /// never content (B7, B9); only a person's own desktop conversation (A15), none where items carry no time (B5).
    pub fn stalled_turns(
        &self,
        since: &Value,
        quiet_seconds: &Value,
        now: &Value,
    ) -> Result<Vec<Map>> {
        let quiet_ok = whole(quiet_seconds).is_some_and(|seconds| seconds > 0);
        if !epoch(since)? || !pyval::is_int(quiet_seconds) || !quiet_ok {
            return Err(Error::source("Invalid stall window"));
        }
        let rows = self.scan("history", |connection| {
            let columns = sql::columns(connection, "thread_items")?;
            if !columns.iter().any(|each| each == "created_at_ms") {
                return Ok(Vec::new());
            }
            // `now - quiet_seconds` is asked only once the items are known to carry a time.
            let limit = pyval::minus(now, quiet_seconds)?;
            let bound = match (now, quiet_seconds) {
                (Value::Int(each), Value::Int(quiet)) => match (each.as_i64(), quiet.as_i64()) {
                    (Some(now), Some(quiet)) => now
                        .checked_sub(quiet)
                        .map_or(Param::Real(limit), Param::Int),
                    _ => Param::Real(limit),
                },
                _ => Param::Real(limit),
            };
            Ok(sql::query(
                connection,
                "SELECT t.thread_id,t.turn_id,t.started_at,\
                 (SELECT max(i.created_at_ms) FROM thread_items i WHERE i.thread_id=t.thread_id \
                 AND i.turn_id=t.turn_id) AS last_item_ms FROM thread_turns t \
                 WHERE t.status='inProgress' AND t.started_at>=? AND t.started_at<=? \
                 AND NOT EXISTS (SELECT 1 FROM thread_turns n \
                 WHERE n.thread_id=t.thread_id AND n.rollout_ordinal>t.rollout_ordinal)",
                &[number_param(since), bound],
            )?)
        })?;
        let mut found = Vec::new();
        for row in &rows {
            let (thread, turn, started) = (
                row.get("thread_id"),
                row.get("turn_id"),
                row.value("started_at"),
            );
            let (Some(thread), Some(turn)) = (thread.text(), turn.text()) else {
                continue;
            };
            if !is_uuid(thread) || !is_uuid(turn) || !epoch(&started)? {
                continue;
            }
            let item = match row.get("last_item_ms") {
                Cell::Int(last) if epoch(&Value::from(last.div_euclid(1000)))? => {
                    Some(Value::Float(*last as f64 / 1000.0))
                }
                _ => None,
            };
            let moved = match &item {
                Some(item) => pyval::max(&[&started, item])?.clone(),
                None => started.clone(),
            };
            let (owner, why, _) =
                if pyval::minus(now, &moved)? >= pyval::minus(quiet_seconds, &Value::from(0))? {
                    self.owner(Some(thread), Some(turn))?
                } else {
                    (None, None, 0)
                };
            if let Some(owner) = owner
                && why.is_none()
            {
                found.push(obj(vec![
                    ("thread_id", Value::from(owner.as_str())),
                    ("turn_id", Value::from(turn)),
                    ("moved_at", moved),
                ]));
            }
        }
        Ok(found)
    }

    /// `turn_observation(thread_id, turn_id, marker)`: what happened in one exact turn, content-free: progress is an
    /// assistant message, command, file change or tool call in *that* turn, never a later one; a user message in it
    /// that is not ours is a person.
    pub fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Result<Map> {
        let chain = self.following(thread_id, marker)?;
        if !is_uuid(turn_id) {
            return Err(Error::source("Invalid turn identity"));
        }
        self.with_origin("history", About::Chain(&chain), |db, documented| {
            if documented {
                crate::documented::require(db, crate::documented::Need::Marker(marker))?;
            }
            outcome::observed(db, &chain, thread_id, turn_id, Some(marker), documented)
        })
    }

    /// `turn_progress(thread_id, turn_id)`: whether one turn produced anything: True, False, or None when unreadable.
    pub fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Result<Option<bool>> {
        if !is_uuid(thread_id) || !is_uuid(turn_id) {
            return Ok(None);
        }
        let outcome = (|| -> Result<bool> {
            let chain = self.ids(thread_id)?;
            self.with_db("history", About::Chain(&chain), |connection| {
                let mut parameters = texts(&chain);
                parameters.push(Param::Text(turn_id));
                parameters.extend(PROGRESS_ITEM_TYPES.iter().map(|each| Param::Text(each)));
                let row = sql::first(
                    connection,
                    &format!(
                        "SELECT EXISTS(SELECT 1 FROM thread_items WHERE {} AND turn_id=? AND item_type IN ({}))",
                        of(&chain, "thread_id"),
                        vec!["?"; PROGRESS_ITEM_TYPES.len()].join(",")
                    ),
                    &parameters,
                )?;
                Ok(row.is_some_and(|each| each.at(0).truthy()))
            })
        })();
        match outcome {
            Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                Ok(None)
            }
            Err(other) => Err(other),
            Ok(found) => Ok(Some(found)),
        }
    }

    /// `turn_item_counts(thread_id, turn_id)`: how many items of each kind one turn left, counts only (B7), or None:
    /// v0.6.14, for the edition's plug's samples of failures it took up. Core itself never asks it.
    pub fn turn_item_counts(&self, thread_id: &str, turn_id: &str) -> Result<Option<Map>> {
        if !is_uuid(thread_id) || !is_uuid(turn_id) {
            return Ok(None);
        }
        // `{kind: 0 for kind in sorted(PROGRESS_ITEM_TYPES) + ["userMessage", "other"]}`: the progress kinds sorted,
        // then the two - in that order, not sorted together.
        let mut ordered: Vec<(String, i64)> = {
            let mut kinds: Vec<&str> = PROGRESS_ITEM_TYPES.to_vec();
            kinds.sort_unstable();
            kinds.into_iter().map(|each| (each.to_owned(), 0)).collect()
        };
        ordered.push(("userMessage".to_owned(), 0));
        ordered.push(("other".to_owned(), 0));
        let outcome = (|| -> Result<Vec<Row>> {
            let chain = self.ids(thread_id)?;
            self.with_db("history", About::Chain(&chain), |connection| {
                let mut parameters = texts(&chain);
                parameters.push(Param::Text(turn_id));
                Ok(sql::query(
                    connection,
                    &format!(
                        "SELECT item_type, count(*) FROM thread_items WHERE {} AND turn_id=? GROUP BY item_type",
                        of(&chain, "thread_id")
                    ),
                    &parameters,
                )?)
            })
        })();
        let rows = match outcome {
            Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                return Ok(None);
            }
            Err(other) => return Err(other),
            Ok(rows) => rows,
        };
        for row in &rows {
            let count = match row.at(1) {
                Cell::Int(each) => *each,
                _ => 0,
            };
            let name = match row.at(0) {
                Cell::Text(kind) if ordered.iter().any(|(each, _)| each == kind) => kind.clone(),
                _ => "other".to_owned(),
            };
            if let Some(held) = ordered.iter_mut().find(|(each, _)| *each == name) {
                held.1 += count;
            }
        }
        let mut found = Map::new();
        for (kind, count) in ordered {
            found.insert(Str::from(kind.as_str()), Value::from(count));
        }
        Ok(Some(found))
    }

    /// `turn_markers(thread_id, turn_id, markers)`: which of these markers - or client ids a marker-free
    /// continuation was queued under - appear in a user message of one turn. Count only as far as ambiguity.
    pub fn turn_markers(
        &self,
        thread_id: &str,
        turn_id: &str,
        markers: &[String],
    ) -> Result<Vec<String>> {
        if !is_uuid(thread_id) || !is_uuid(turn_id) {
            return Err(Error::source("Invalid turn identity"));
        }
        let chain = self.ids(thread_id)?;
        let wanted: Vec<&String> = markers
            .iter()
            .filter(|marker| proof(marker) && !chain.contains(marker) && marker.as_str() != turn_id)
            .collect();
        let mut found = Vec::new();
        self.with_origin("history", About::Chain(&chain), |connection, documented| {
            for marker in &wanted {
                if documented {
                    crate::documented::require(
                        connection,
                        crate::documented::Need::Marker(marker),
                    )?;
                }
                let mut parameters = texts(&chain);
                parameters.push(Param::Text(turn_id));
                parameters.push(Param::Text(marker));
                let mut count = 0;
                sql::visit(
                    connection,
                    &format!(
                        "SELECT item_json FROM thread_items WHERE {} AND turn_id=? \
                         AND item_type='userMessage' AND instr(item_json,?)>0",
                        of(&chain, "thread_id")
                    ),
                    &parameters,
                    |row| -> Result<bool> {
                        let item = json_of(&row.value("item_json")).ok_or(Error::Sqlite)?;
                        count += payload::checked_copies(&item, marker)?;
                        Ok(count < 2)
                    },
                )?;
                found.extend(std::iter::repeat_n((*marker).clone(), count.min(2)));
            }
            Ok(())
        })?;
        Ok(found)
    }

    /// `marker_presence(thread_id, marker)`: how many copies of our marker exist anywhere on this thread, counts
    /// only: checked just before a send, a copy already there means another installation derived the same marker and
    /// got there first.
    pub fn marker_presence(&self, thread_id: &str, marker: &str) -> Result<Map> {
        let history = self.history_marker(thread_id, marker)?;
        let queue = self.with_origin("queue", About::Thread(thread_id), |connection,documented| {
            if documented {crate::documented::require(connection,crate::documented::Need::Marker(marker))?;}
            let row = sql::first(
                connection,
                "SELECT count(*) FROM queued_items WHERE thread_id=? AND instr(payload_json,?)>0",
                &[Param::Text(thread_id), Param::Text(marker)],
            )?;
            Ok(row.map_or(Cell::Null, |each| each.at(0).clone()))
        })?;
        Ok(obj(vec![
            ("history", history.value()),
            ("queue", queue.value()),
        ]))
    }

    pub(super) fn history_marker(&self, thread_id: &str, marker: &str) -> Result<Cell> {
        let chain = self.following(thread_id, marker)?;
        self.with_origin("history", About::Chain(&chain), |connection, documented| {
            if documented {
                crate::documented::require(connection, crate::documented::Need::Marker(marker))?;
            }
            let mut parameters = texts(&chain);
            parameters.push(Param::Text(marker));
            let row = sql::first(
                connection,
                &format!(
                    "SELECT count(*) FROM thread_items WHERE {} AND instr(item_json,?)>0",
                    of(&chain, "thread_id")
                ),
                &parameters,
            )?;
            Ok(row.map_or(Cell::Null, |each| each.at(0).clone()))
        })
    }

    /// `projection(thread_id)`: whether Codex's history tables have caught up with the conversation's file: the
    /// file's size from one stat call against the byte offset the projection reached - content-free. Behind, nothing
    /// may be decided from the tables; `fresh` is None when it cannot be told.
    pub fn projection(&self, thread_id: &str) -> Result<Map> {
        let answer = |table: Value, fresh: Value| obj(vec![("table", table), ("fresh", fresh)]);
        if !is_uuid(thread_id) {
            return Ok(answer(Value::Null, Value::Null));
        }
        let outcome = (|| -> Result<Projection> {
            // The current file's projection: a split's newest id.
            let turns = self.ids(thread_id)?.last().cloned().unwrap_or_default();
            self.project_current(thread_id, &turns)
        })();
        Self::projection_result(outcome)
    }

    pub(super) fn project_current(&self, thread_id: &str, turns: &str) -> Result<Projection> {
        let scope = if thread_id == turns {
            About::Thread(turns)
        } else {
            About::DatabaseOnly
        };
        let mut result = self.with_observed("history", scope, |connection, observed| {
            if let Some(snapshot) = observed {
                return projections::documented(self, connection, turns, snapshot.walk.as_ref());
            }
            if !batch::projection_table(connection)? {
                return Ok(Projection::File(None, false,None));
            }
            let query = "SELECT next_rollout_byte_offset FROM thread_history_projection_state WHERE thread_id=?";
            Ok(Projection::File(sql::first(connection, query, &[Param::Text(turns)])?, true,None))
        })?;
        if let Projection::File(_, true, path) = &mut result {
            *path = self.rollout_path(thread_id)?;
        }
        Ok(result)
    }

    pub(super) fn projection_result(outcome: Result<Projection>) -> Result<Map> {
        let answer = |table: Value, fresh: Value| obj(vec![("table", table), ("fresh", fresh)]);
        let (row, table, path) = match outcome {
            Err(Error::Source(_) | Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                return Ok(answer(Value::Null, Value::Null));
            }
            Err(other) => return Err(other),
            Ok(Projection::Documented(fresh)) => {
                // A missing file table is a distinct legacy answer. Unknown lag must hold the gate.
                return Ok(answer(Value::Null, fresh.map_or(Value::Null, Value::Bool)));
            }
            Ok(Projection::File(row, table, path)) => (row, table, path),
        };
        if !table {
            return Ok(answer(Value::Bool(false), Value::Null));
        }
        let offset = row.as_ref().and_then(|each| match each.at(0) {
            Cell::Int(value) => Some(*value),
            _ => None,
        });
        let (Some(offset), Some(path)) = (offset, path) else {
            return Ok(answer(Value::Bool(true), Value::Null));
        };
        let Ok(facts) = std::fs::metadata(&path) else {
            return Ok(answer(Value::Bool(true), Value::Null));
        };
        Ok(answer(
            Value::Bool(true),
            Value::Bool(i128::from(facts.len()) == i128::from(offset)),
        ))
    }

    /// `activity(threads, now, recent, booted)`: whether anything may still run in this Codex home, for the power
    /// action (v0.6.12): sizes, times and counts, never content (B7). First Codex's history has caught up (A18): every
    /// conversation whose file was written in the last `recent` seconds, and each of `threads` (the batch's own) at
    /// any age, projected exactly - its file's size, one stat call, nothing opened, is the projection's offset, with no
    /// grace; a missing row is behind too. `history` is True when all are current, False when one is behind, None
    /// when it cannot be told. Then the latest turns in progress and the items queued since Windows started
    /// (`booted`, the heartbeat's; v0.6.20 final: one from before it is gone, by created_at_ms where Codex keeps it) -
    /// None if unread or with no boot time.
    pub fn activity(
        &self,
        threads: &[String],
        now: &Value,
        recent: &Value,
        booted: &Value,
    ) -> Result<Map> {
        self.activity_with_stat(threads, now, recent, booted, &|path| {
            std::fs::metadata(path)
        })
    }

    /// The rollout stat is handed in so its distinct OS errors can be exercised deterministically.
    pub fn activity_with_stat(
        &self,
        threads: &[String],
        now: &Value,
        recent: &Value,
        booted: &Value,
        stat: &dyn Fn(&str) -> std::io::Result<std::fs::Metadata>,
    ) -> Result<Map> {
        let result = |history: Value, running: Value, queued: Value| {
            obj(vec![
                ("history", history),
                ("running", running),
                ("queued", queued),
            ])
        };
        let unknown = || result(Value::Null, Value::Null, Value::Null);
        let recent_ok = pyval::is_number(recent) && pyval::less_or_equal(&Value::from(0), recent)?;
        if !epoch(now)? || !recent_ok {
            return Ok(unknown());
        }
        let wanted: BTreeSet<&str> = threads
            .iter()
            .map(String::as_str)
            .filter(|each| is_uuid(each))
            .collect();
        type Read = (Vec<(Cell, Cell)>, Vec<Row>);
        let read = (|| -> Result<Read> {
            let offsets = self.scan("history", |connection| {
                if !batch::projection_table(connection)? {
                    return Ok(None);
                }
                Ok(Some(
                    sql::query(
                        connection,
                        "SELECT thread_id,next_rollout_byte_offset FROM thread_history_projection_state",
                        &[],
                    )?
                    .iter()
                    .map(|row| (row.at(0).clone(), row.at(1).clone()))
                    .collect::<Vec<_>>(),
                ))
            })?;
            let Some(offsets) = offsets else {
                return Err(Error::Python("NoTable"));
            };
            let conversations = self.scan("state", |connection| {
                Ok(sql::query(
                    connection,
                    "SELECT id,rollout_path FROM threads",
                    &[],
                )?)
            })?;
            Ok((offsets, conversations))
        })();
        let (offsets, conversations) = match read {
            Err(
                Error::Python("NoTable" | "ValueError")
                | Error::Source(_)
                | Error::Sqlite
                | Error::Os,
            ) => {
                return Ok(unknown());
            }
            Err(other) => return Err(other),
            Ok(found) => found,
        };
        let (now_f, recent_f) = (
            pyval::minus(now, &Value::from(0))?,
            pyval::minus(recent, &Value::from(0))?,
        );
        for row in &conversations {
            let identifier = row.value("id");
            let path = match &identifier {
                Value::Str(id) => match id.as_str() {
                    Some(id) => {
                        rollout::confined(self.os(), &self.home, id, &row.value("rollout_path"))
                    }
                    None => Ok(None),
                },
                _ => Ok(None),
            };
            let path = match path {
                Ok(Some(path)) => path,
                Ok(None) => continue,
                Err(Error::Os | Error::Python("ValueError")) => return Ok(unknown()),
                Err(other) => return Err(other),
            };
            let facts = match stat(&path) {
                Ok(facts) => facts,
                // No file: nothing Codex could still be projecting.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Ok(unknown()),
            };
            let id = row.get("id").text().unwrap_or("");
            let modified = facts
                .modified()
                .ok()
                .and_then(|moment| moment.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0.0, |each| {
                    each.as_secs() as f64 + f64::from(each.subsec_nanos()) * 1e-9
                });
            if !wanted.contains(id) && modified < now_f - recent_f {
                continue;
            }
            // Its file projected under B (issue #30).
            let split = rollout::continued_id(id, &name_of(&path));
            let key = match &split {
                Some(other)
                    if offsets
                        .iter()
                        .any(|(held, _)| held.text() == Some(other.as_str())) =>
                {
                    other.as_str()
                }
                _ => id,
            };
            let offset = offsets
                .iter()
                .rev()
                .find(|(held, _)| held.text() == Some(key))
                .map(|(_, value)| value.clone());
            match offset {
                Some(Cell::Int(value)) if i128::from(value) == i128::from(facts.len()) => {}
                _ => return Ok(result(Value::Bool(false), Value::Null, Value::Null)),
            }
        }
        let mut found = result(Value::Bool(true), Value::Null, Value::Null);
        if !epoch(booted)? {
            return Ok(found);
        }
        let mut running = None;
        if let Ok(rows) = self.scan("history", |connection| {
            Ok(sql::query(
                connection,
                "SELECT t.started_at FROM thread_turns t WHERE t.status='inProgress' \
                 AND NOT EXISTS (SELECT 1 FROM thread_turns n \
                 WHERE n.thread_id=t.thread_id AND n.rollout_ordinal>t.rollout_ordinal)",
                &[],
            )?)
        }) {
            let mut count = 0i64;
            for row in &rows {
                count += i64::from(!states::ended_by_boot(&row.value("started_at"), booted)?);
            }
            running = Some(count);
        }
        found.insert(
            Str::from("running"),
            running.map_or(Value::Null, Value::from),
        );
        let queued = self.scan("queue", |connection| {
            let kept = sql::columns(connection, "queued_items")?
                .iter()
                .any(|each| each == "created_at_ms");
            let since = if kept {
                let moment =
                    (pyval::minus(booted, &Value::from(0))? - states::BOOT_MARGIN) * 1000.0;
                format!(
                    " WHERE created_at_ms IS NULL OR created_at_ms>={}",
                    moment as i64
                )
            } else {
                String::new()
            };
            let row = sql::first(
                connection,
                &format!("SELECT count(*) FROM queued_items{since}"),
                &[],
            )?;
            Ok(row.map_or(Cell::Null, |each| each.at(0).clone()))
        });
        if let Ok(count) = queued {
            found.insert(Str::from("queued"), count.value());
        }
        Ok(found)
    }
}
