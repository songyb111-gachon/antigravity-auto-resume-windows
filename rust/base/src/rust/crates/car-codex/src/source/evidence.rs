//! Additional projections for the typed reader. The old methods filter by
//! policy or by one proof. Reuse their owner, ordinal and payload rules here.
use super::*;
use crate::values::MAX_SCAN_BYTES;
use car_machine::app::error::Read;

pub(crate) const LIMIT: usize = 4096;

pub(crate) struct Candidate {
    pub row: Row,
    pub owner: Result<Owned>,
}

// Include the categories detect declines, and turns which have not been
// quiet long enough to notify. A bad owner belongs to just its row.
impl LocalSource {
    pub(crate) fn scan_rows(&self, since: f64) -> Read<(Vec<Candidate>, bool)> {
        let max_error = crate::values::MAX_ITEM_BYTES;
        let (rows, partial) = Views::new(self).checked("history", |db| {
            let timed = sql::columns(db, "thread_items")?
                .iter()
                .any(|column| column == "created_at_ms");
            let moved = if timed {
                "(SELECT max(i.created_at_ms) FROM thread_items i WHERE i.thread_id=t.thread_id AND i.turn_id=t.turn_id)"
            } else {
                "NULL"
            };
            let sql = format!("SELECT t.thread_id,t.turn_id,t.status,t.started_at,t.completed_at,
                t.rollout_ordinal,
                CASE WHEN length(CAST(t.error_json AS BLOB))<={max_error} THEN t.error_json END AS error_json,
                length(CAST(t.error_json AS BLOB))>{max_error} AS oversized, {moved} AS last_item_ms, ?2 AS timed,
                EXISTS(SELECT 1 FROM thread_turns n WHERE n.thread_id=t.thread_id AND n.rollout_ordinal>t.rollout_ordinal) AS later
                FROM thread_turns t WHERE (t.status='failed' AND coalesce(t.completed_at,t.started_at)>=?1)
                OR t.status='inProgress'");
            bounded(db, &sql, &[Param::Real(since), Param::Int(i64::from(timed))])
        })?;
        let mut candidates = batch::Candidates::new(&rows);
        Ok((
            rows.into_iter()
                .enumerate()
                .map(|(i, row)| {
                    let owner = if row.get("oversized").truthy() {
                        Err(Error::unavailable())
                    } else if row.get("later").truthy() {
                        Ok((None, Some(Why::new(skips_newer(), None)), 0))
                    } else {
                        candidates.owner(self, i, row.get("turn_id").text())
                    };
                    Candidate { row, owner }
                })
                .collect(),
            partial,
        ))
    }

    pub(crate) fn listing_rows(&self) -> Read<(Vec<Row>, bool)> {
        Views::new(self).checked("state", |db| {
            bounded(
                db,
                "SELECT id,rollout_path,source,thread_source,archived,history_mode FROM threads",
                &[],
            )
        })
    }

    pub(crate) fn file_kind(&self, id: &str, row: &Row) -> Result<Option<&'static str>> {
        if let Some(kind) = row.get("thread_source").text()
            && matches!(
                kind,
                "subagent" | "guardian_review" | "memory_consolidation"
            )
        {
            return Ok(crate::values::INTERNAL_THREAD_SOURCES
                .iter()
                .copied()
                .find(|k| *k == kind));
        }
        let path = rollout::confined(self.os(), &self.home, id, &row.value("rollout_path"))?;
        let Some(path) = path else { return Ok(None) };
        let Some(meta) = rollout::session_meta(&path)? else {
            return Ok(None);
        };
        if !meta.get("id").is_some_and(|v| pyval::is(v, id)) {
            return Ok(None);
        }
        let kinds = ["cli", "ide", "agent_host"]
            .map(String::from)
            .into_iter()
            .collect();
        Ok(eligibility::kind_of(
            &row.value("source"),
            &Value::Object(meta),
            &kinds,
            &self.widened,
        )?)
    }

    pub(crate) fn listing_eligible(&self, id: &str, row: &Row) -> Result<bool> {
        let kinds = ["cli", "ide", "agent_host"]
            .map(String::from)
            .into_iter()
            .collect();
        Ok(self
            .eligible_row(id, true, &kinds, None, &self.widened, row)?
            .0
            .is_some())
    }
}

pub(crate) struct Items {
    pub rows: Vec<Row>,
    pub outcome: Option<Map>,
    pub later: (Vec<Map>, bool),
    pub slots: Vec<String>,
    pub partial: bool,
}

// No foreign text in the result. SQLite extracts the small id field.
// Only a candidate with our literal prefix goes through the Rust JSON
// reader, which checks the exact field and shape before trusting a match.
fn proof_fields(column: &str, queue: bool) -> String {
    let client = if queue {
        "$.UserInput.client_id"
    } else {
        "$.clientId"
    };
    let user = if queue {
        "1"
    } else {
        "i.item_type='userMessage'"
    };
    // SQLite reads the first duplicate key. The payload reader sees the
    // last. A client id from an ambiguous object cannot prove delivery.
    let shape = if queue {
        "json_type(payload_json,'$.UserInput')='object'
         AND (SELECT count(*) FROM json_each(payload_json))=1
         AND (SELECT count(*) FROM json_each(payload_json,'$.UserInput') WHERE key='content')<=1
         AND (SELECT count(*) FROM json_each(payload_json,'$.UserInput') WHERE key='client_id')<=1"
    } else {
        "json_extract(i.item_json,'$.type')='userMessage'
         AND (SELECT count(*) FROM json_each(i.item_json) WHERE key='type')=1
         AND (SELECT count(*) FROM json_each(i.item_json) WHERE key='content')<=1
         AND (SELECT count(*) FROM json_each(i.item_json) WHERE key='clientId')<=1"
    };
    let size = crate::values::MAX_ITEM_BYTES;
    let small = format!("typeof({column})='text' AND length(CAST({column} AS BLOB))<={size}");
    format!(
        "CASE WHEN {user} AND {small} AND instr({column},?1)>0 THEN {column} END AS candidate,
        CASE WHEN {user} AND {small} THEN CASE WHEN json_valid({column})
          THEN CASE WHEN {shape} AND json_type({column},'{client}')='text'
                    AND length(json_extract({column},'{client}'))<=64
                    AND instr({column}, json_extract({column},'{client}'))>0
                    THEN json_extract({column},'{client}') END END END AS client,
        CASE WHEN NOT ({user}) THEN 0 WHEN {small} THEN CASE WHEN json_valid({column})
             THEN CASE WHEN {shape} THEN 0 ELSE 1 END ELSE 1 END ELSE 1 END AS damaged"
    )
}

fn bounded(db: &Connection, statement: &str, params: &[Param<'_>]) -> Result<(Vec<Row>, bool)> {
    Ok(sql::limited(db, statement, params, LIMIT, MAX_SCAN_BYTES)?)
}

impl LocalSource {
    pub(crate) fn waiting(&self, id: &str) -> Read<(Vec<Row>, bool)> {
        Views::new(self).checked("queue", |db| {
            bounded(
                db,
                &format!(
                    "SELECT id,{} FROM queued_items WHERE thread_id=?2 ORDER BY id",
                    proof_fields("payload_json", true)
                ),
                &[
                    Param::Text(car_machine::vocab_gen::domain_ids::MARKER_PREFIX),
                    Param::Text(id),
                ],
            )
        })
    }

    pub(crate) fn items(
        &self,
        db: &Connection,
        order: &[String],
        event: &str,
        index: i64,
        turn: Option<&str>,
        marker: Option<&str>,
    ) -> Result<Items> {
        let slots = self.slot_order(order)?;
        let id = order.first().ok_or_else(Error::unavailable)?;
        let part = usize::try_from(i128::from(index).div_euclid(SPAN))
            .ok()
            .and_then(|n| slots.get(n))
            .ok_or_else(Error::unavailable)?;
        let at = i128::from(index).rem_euclid(SPAN) as i64;
        let anchor = sql::query(
            db,
            "SELECT turn_id FROM thread_turns WHERE thread_id=? AND rollout_ordinal=? LIMIT 2",
            &[Param::Text(part), Param::Int(at)],
        )?;
        if !matches!(anchor.as_slice(), [r] if r.get("turn_id").text() == Some(event)) {
            return Err(Error::unavailable());
        }
        let mut chain = slots.clone();
        if slots != order {
            chain.extend_from_slice(order)
        }
        let (after, values) = Self::after(&chain, &Value::from(index), "t.")?;
        let item_order = if sql::columns(db, "thread_items")?
            .iter()
            .any(|c| c == "rollout_ordinal")
        {
            "i.rollout_ordinal"
        } else {
            "i.item_id"
        };
        let mut parameters = vec![Param::Text(
            car_machine::vocab_gen::domain_ids::MARKER_PREFIX,
        )];
        parameters.extend(texts(&slots));
        parameters.extend(values.iter().copied());
        let sql = format!("SELECT i.thread_id,i.turn_id,i.item_type,t.rollout_ordinal,
           t.first_user_item_id IS NULL AS unset,coalesce(t.first_user_item_id=i.item_id,0) AS starts,
           {} FROM thread_items i LEFT JOIN thread_turns t ON t.thread_id=i.thread_id AND t.turn_id=i.turn_id
           WHERE {} AND ({after} OR t.rollout_ordinal IS NULL)
           ORDER BY i.thread_id,t.rollout_ordinal,{item_order},i.item_id",
           proof_fields("i.item_json", false), of(&slots, "i.thread_id"));
        let (rows, cut) = bounded(db, &sql, &parameters)?;
        // A key can give a reproducible order, but cannot prove when the
        // user wrote one message relative to the next.
        let partial = cut || (item_order == "i.item_id" && rows.len() > 1);
        if marker.is_some_and(|m| !proof(m) || Some(m) == turn || slots.iter().any(|id| id == m)) {
            return Err(Error::unavailable());
        }
        let mut proofs = vec![marker.map_or(Param::Null, Param::Text)];
        proofs.extend(values.iter().copied());
        let (turns, cut) = bounded(db, &Self::later_sql(&after), &proofs)?;
        let later = (Self::placed_turns(id, &chain, &turns)?, cut);
        let outcome = if let Some(turn) = turn {
            let mut params = values;
            params.extend(texts(&slots));
            params.push(Param::Text(turn));
            let named = sql::query(
                db,
                &format!(
                    "SELECT {after} AS newer, t.rollout_ordinal FROM thread_turns t
                     WHERE {} AND t.turn_id=? LIMIT 2",
                    of(&slots, "t.thread_id")
                ),
                &params,
            )?;
            if named.len() > 1 {
                return Err(Error::unavailable());
            }
            let mut end = outcome::observed(db, &chain, id, turn, marker, false)?;
            // A part discovered late gets a higher immutable slot, even
            // if it predates the anchor. Position::after only compares
            // numbers. Never let that turn prove a new delivery.
            if let Some(row) = named.first() {
                let comparable = matches!(row.get("rollout_ordinal"), Cell::Int(n)
                    if (0..SPAN).contains(&i128::from(*n)))
                    && matches!(end.get("ordinal"), Some(Value::Int(n))
                        if n.as_i64().is_some_and(|n| (n > index) == row.get("newer").truthy()));
                if !comparable {
                    end.shift_remove("ordinal");
                }
            }
            Some(end)
        } else {
            None
        };
        Ok(Items {
            later,
            rows,
            outcome,
            slots,
            partial,
        })
    }
}
