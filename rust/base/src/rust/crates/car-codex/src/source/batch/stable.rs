//! A check is one look at both databases. Reuse the checked handles only within
//! Reader::check and recheck their generations after the last statement too.
//! Only the files: the second way (asking Codex itself, v0.6.30) has no projection to compare, so a home whose files
//! cannot be read stays unknown here.
use super::*;
use car_machine::app::error::{FaultKind, Read, ReadFault};
use std::fs;

#[cfg(test)]
thread_local! { static OPENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(super) fn opened() {
    OPENS.set(OPENS.get().saturating_add(1));
}

pub(crate) struct Views<'a>(ReadBatch<'a>);

fn changed() -> ReadFault {
    ReadFault::new(FaultKind::Changed, "codex_history_changed")
}

fn stamp(path: &str) -> Read<((u32, u64), u64, std::time::SystemTime)> {
    let path = Path::new(path);
    let meta = fs::metadata(path).map_err(|_| changed())?;
    Ok((
        file_identity(path).ok_or_else(changed)?,
        meta.len(),
        meta.modified().map_err(|_| changed())?,
    ))
}

impl<'a> Views<'a> {
    pub(crate) fn new(source: &'a LocalSource) -> Self {
        Self(ReadBatch::new(source))
    }

    #[cfg(test)]
    pub(crate) fn opens() -> usize {
        OPENS.get()
    }

    // Check the actual file, including after other work (e.g. reading a
    // turn outcome). A dropped projection table never means caught up.
    pub(crate) fn look<T>(
        &mut self,
        id: &str,
        read: impl FnOnce(&Connection, &[String], Option<Map>, &str) -> Read<T>,
    ) -> Read<Option<T>> {
        let source = self.0.source;
        let fail = |_| ReadFault::new(FaultKind::Unavailable, "codex_read_failed");
        let query = "SELECT rollout_path,source,thread_source,archived,history_mode
                     FROM threads WHERE id=? LIMIT 2";
        let rows = self
            .0
            .read("state", About::DatabaseOnly, |db| {
                Ok(sql::query(db, query, &[Param::Text(id)])?)
            })
            .map_err(fail)?;
        let row = match rows.as_slice() {
            [] if self.current("state") => return Ok(None),
            [row] if matches!(row.get("archived"), Cell::Int(1)) && self.current("state") => {
                return Ok(None);
            }
            [row] => row,
            _ => return Err(changed()),
        };
        let path = rollout::confined(source.os(), &source.home, id, &row.value("rollout_path"))
            .map_err(fail)?
            .ok_or_else(changed)?;
        let before = stamp(&path)?;
        let (file, why) = source
            .eligible_row(id, true, &source.session_kinds, None, &source.widened, row)
            .map_err(fail)?;
        if file.as_ref() != Some(&path) {
            return Err(ReadFault::new(FaultKind::Undetermined, "codex_ineligible"));
        }
        let (_, order, _) = source.chain_from(id, file, why).map_err(fail)?;
        let current = order.last().ok_or_else(changed)?;
        let result = self.0.read("history", About::DatabaseOnly, |db| {
            if !projection_table(db)? {
                return Ok(Err(changed()));
            }
            let offsets = sql::query(
                db,
                "SELECT next_rollout_byte_offset FROM thread_history_projection_state
                 WHERE thread_id=? LIMIT 2",
                &[Param::Text(current)],
            )?;
            let [offset] = offsets.as_slice() else { return Ok(Err(changed())) };
            if !matches!(offset.at(0), Cell::Int(n) if u64::try_from(*n) == Ok(before.1)) {
                return Ok(Err(changed()));
            }
            let (index, latest) = LocalSource::latest_row(db, &order,
                "thread_id,turn_id,status,started_at,completed_at,rollout_ordinal")?;
            let latest = match latest {
                Some(row) => {
                    // SQLite orders NULL last. A later unplaced turn or a tie
                    // must not make an older failure look current.
                    let Some(part) = order.get(index) else { return Ok(Err(changed())) };
                    let conflict = sql::first(db, "SELECT 1 FROM thread_turns WHERE thread_id=? AND
                        (rollout_ordinal IS NULL OR typeof(rollout_ordinal)<>'integer' OR rollout_ordinal<0
                         OR rollout_ordinal>=? OR rollout_ordinal=?) LIMIT 1 OFFSET 1",
                        &[Param::Text(part), Param::Int(SPAN as i64), row.get("rollout_ordinal").param()])?;
                    if conflict.is_some()
                        || !matches!(row.get("rollout_ordinal"), Cell::Int(n)
                            if (0..SPAN).contains(&i128::from(*n)))
                    {
                        return Ok(Err(changed()));
                    }
                    let placed = rollout::placed(&row.dict(), &Value::from(id), source.slot(&order,index)?);
                    let Some(found) = normalize(&Value::Object(placed))? else {
                        return Ok(Err(changed()));
                    };
                    Some(found)
                }
                None => None,
            };
            Ok(read(db, &order, latest, &path))
        }).map_err(fail)??;
        if !self.current("history") || !self.current("state") || before != stamp(&path)? {
            return Err(changed());
        }
        Ok(Some(result))
    }

    pub(crate) fn checked<T>(
        &mut self,
        kind: &str,
        f: impl FnOnce(&Connection) -> Result<T>,
    ) -> Read<T> {
        let value = self
            .0
            .read(kind, About::DatabaseOnly, f)
            .map_err(|_| ReadFault::new(FaultKind::Unavailable, "codex_read_failed"))?;
        self.current(kind).then_some(value).ok_or_else(changed)
    }

    fn current(&self, kind: &str) -> bool {
        DB_KINDS.iter().zip(&self.0.slots).any(|(spec, slot)| {
            spec.name == kind
                && slot
                    .as_ref()
                    .is_some_and(|db| db.current(self.0.source, kind))
        })
    }
}
