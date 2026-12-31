//! Ordered observations. Only database rows are prefetched. The split algorithm,
//! session metadata, confinement and the final stat all run at observation time.
use super::*;
use batch::{ReadBatch, Rows};

const THREADS: &str =
    "SELECT w.pos,t.id,t.rollout_path,t.source,t.thread_source,t.archived,t.history_mode
    FROM wanted w JOIN threads t ON t.id=w.key";
const OFFSETS: &str = "SELECT p.next_rollout_byte_offset,w.pos
    FROM wanted w JOIN thread_history_projection_state p ON p.thread_id=w.key";

pub(super) fn split(id: &str, path: Option<&str>) -> bool {
    path.and_then(|file| rollout::continued_id(id, &name_of(file)))
        .is_some()
}

impl LocalSource {
    /// One independent result per input, including duplicate and malformed IDs.
    pub fn projections<'a>(&'a self, ids: &'a [String]) -> impl Iterator<Item = Result<Map>> + 'a {
        let mut state = Rows::default();
        let mut history = Rows::default();
        (0..ids.len()).map(move |i| {
            let id = &ids[i];
            if !is_uuid(id) {
                return self.projection(id);
            }
            let mut batch = ReadBatch::new(self);
            let Some((_, rows)) = state.get(&mut batch, "state", &ids[i..], THREADS) else {
                return self.projection(id);
            };
            let [row] = rows.as_slice() else {
                return self.projection(id);
            };
            let outcome = (|| {
                let (file, why) =
                    self.eligible_row(id, false, &self.session_kinds, None, &self.widened, row)?;
                if split(id, file.as_deref()) {
                    state.clear();
                    history.clear();
                    batch.release(&["state", "history"]);
                    let (_, chain, _) = self.chain_from(id, file, why)?;
                    return self.project_current(id, chain.last().map_or(id, String::as_str));
                }
                let (offsets, current) = if let Some(hit) = history.cached_offsets(self, id, &state)
                {
                    hit
                } else {
                    let Some((table, offsets)) =
                        history.get(&mut batch, "history", &ids[i..], OFFSETS)
                    else {
                        batch.release(&["state", "history"]);
                        return self.project_current(id, id);
                    };
                    batch.release(&["history"]);
                    if !table {
                        return Ok(Projection::File(None, false, None));
                    }
                    if offsets.len() > 1 {
                        batch.release(&["state"]);
                        return self.project_current(id, id);
                    }
                    (offsets, state.current(self, "state"))
                };
                let path = if current {
                    rollout::confined(self.os(), &self.home, id, &row.value("rollout_path"))?
                } else {
                    self.path_in(id, &mut batch)?
                };
                Ok(Projection::File(offsets.into_iter().next(), true, path))
            })();
            drop(batch);
            Self::projection_result(outcome)
        })
    }
}

pub(super) enum Projection {
    File(Option<Row>, bool, Option<String>),
    Documented(Option<bool>),
}

#[path = "../documented/decisions.rs"]
mod decisions;
#[path = "../documented/witness.rs"]
pub(super) mod witness;
pub(super) use witness::Quiet;
// A snapshot already in Look may predate the rollout observation.
// Only a known history break can incur the cost of a fresh walk.
pub(super) fn begin(source: &LocalSource, id: &str) -> Option<witness::Walk> {
    let lag = crate::documented::LAG_MS;
    #[cfg(feature = "soak-probe")]
    let lag = source.lag_ms.or(lag);
    lag?;
    source.observe_rollout(id)
}

pub(super) fn documented(
    source: &LocalSource,
    db: &Connection,
    id: &str,
    walk: Option<&witness::Walk>,
) -> Result<Projection> {
    let lag = crate::documented::LAG_MS;
    #[cfg(feature = "soak-probe")]
    let lag = source.lag_ms.or(lag);
    let Some(lag) = lag else {
        return Ok(Projection::Documented(None));
    };
    Ok(Projection::Documented(
        source.documented_fresh(db, id, lag, walk)?,
    ))
}

impl LocalSource {
    pub(crate) fn documented_fresh(
        &self,
        db: &Connection,
        id: &str,
        lag: u64,
        walk: Option<&witness::Walk>,
    ) -> Result<Option<bool>> {
        let Some((quiet, began)) = walk.and_then(|w| w.quiet(self, id, lag)) else {
            return Ok(None);
        };
        let rows = sql::query(
            db,
            "SELECT started_at,completed_at,status FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal",
            &[Param::Text(id)],
        )?;
        for row in &rows {
            if let Cell::Int(t) = row.at(1)
                && *t as f64 > began
            {
                return Ok(None);
            }
        }
        Ok(older_than(&rows, began, lag)?.map(|old| quiet && old))
    }
}

pub(super) fn older_than(rows: &[Row], now: f64, lag: u64) -> Result<Option<bool>> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut fresh = true;
    for (index, row) in rows.iter().enumerate() {
        let (start, end) = (row.at(0).value(), row.at(1).value());
        if !epoch(&start)? {
            return Ok(None);
        }
        // After a crash the abandoned turn can lack an end forever.
        // A strictly later start proves it was cut off. The newest
        // running turn has no such witness and must hold the send.
        if end == Value::Null
            && row.get("status").text() == Some("inProgress")
            && let Some(next) = rows.get(index + 1)
        {
            let later = next.at(0).value();
            if epoch(&later)? && !pyval::less_or_equal(&later, &start)? {
                continue;
            }
            return Ok(None);
        }
        if !epoch(&end)? || !pyval::less_or_equal(&start, &end)? {
            return Ok(None);
        }
        // Completions have second precision. Even the last possible
        // instant of that second must precede the lag interval.
        fresh &= (pyval::minus(&Value::Float(now), &end)? - 1.0) * 1000.0 >= lag as f64;
    }
    Ok(Some(fresh))
}
#[cfg(test)]
#[path = "../../tests/nu12/fresh.rs"]
mod fresh;
