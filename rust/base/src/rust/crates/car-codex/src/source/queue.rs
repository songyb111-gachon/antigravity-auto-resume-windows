//! Following our own continuation: the marker rows, the queued rows, foreign queued turns and `later_turns`.

use super::*;
use crate::documented::{Need, require};

fn check(db: &Connection, documented: bool, marker: &str) -> Result<()> {
    if documented {
        require(db, Need::Marker(marker))?;
    }
    Ok(())
}

enum Words {
    Omit,
    Required,
    IfAvailable,
}

impl LocalSource {
    // ------------------------------------------------------------------------------------------------------
    // Following our own continuation.
    //
    // Every query below that returns stored content is bounded by `instr(...,marker)>0`, so the only message text
    // that can ever leave SQL is our own continuation. Every query over anyone else's rows returns counts, booleans
    // and ids - never content.
    //
    // `marker` is what proves a continuation is ours (`ids::is_delivery_proof`): the marker at the end of its words,
    // or - for one the advanced edition sent with none (P15) - the client id it was queued under, which Codex keeps
    // on the message. Either is looked for the same way, so the bound is the same: a row that holds our proof.
    // ------------------------------------------------------------------------------------------------------
    fn identity_of(thread_id: &str, marker: &str) -> Result<()> {
        if !is_uuid(thread_id) || !proof(marker) || marker == thread_id {
            return Err(Error::source("Invalid delivery identity"));
        }
        Ok(())
    }

    /// `_following(thread_id, marker)`: `identity_of`, then every id the conversation's turns are recorded under,
    /// none the marker.
    pub(super) fn following(&self, thread_id: &str, marker: &str) -> Result<Vec<String>> {
        Self::identity_of(thread_id, marker)?;
        let chain = self.ids(thread_id)?;
        if chain.iter().any(|each| each == marker) {
            return Err(Error::source("Invalid delivery identity"));
        }
        Ok(chain)
    }

    /// `marker_rows(thread_id, marker)`: up to two history matches for our marker, with the facts about its own turn:
    /// the turn a continuation started is that row's, never "the latest turn" - a person may already have started
    /// another.
    pub fn marker_rows(&self, thread_id: &str, marker: &str) -> Result<Vec<Map>> {
        let chain = self.following(thread_id, marker)?;
        let mut found = Vec::new();
        self.with_origin("history", About::Chain(&chain), |connection, documented| {
            check(connection,documented,marker)?;
            let mut parameters = texts(&chain);
            parameters.push(Param::Text(marker));
            sql::visit(
                connection,
                &format!(
                    "SELECT i.thread_id, i.turn_id, i.item_id, i.item_json, t.rollout_ordinal, t.status, \
                     t.first_user_item_id IS NULL AS first_unset, \
                     coalesce(t.first_user_item_id = i.item_id, 0) AS starts_turn \
                     FROM thread_items i LEFT JOIN thread_turns t \
                     ON t.thread_id=i.thread_id AND t.turn_id=i.turn_id \
                     WHERE {} AND i.item_type='userMessage' AND instr(i.item_json,?)>0",
                    of(&chain, "i.thread_id")
                ),
                &parameters,
                |row| -> Result<bool> {
                    let index = row
                        .get("thread_id")
                        .text()
                        .and_then(|id| chain.iter().position(|each| each == id))
                        .ok_or(Error::Python("ValueError"))?;
                    let placed = rollout::placed(&row.dict(), &Value::from(thread_id), index);
                    if let Some((mut one, repeated)) = payload::marker_evidence(&placed, marker)? {
                        // A list position can correlate this receipt within the
                        // same observation. It is never a stored interruption id.
                        if documented && let Cell::Real(n) = row.get("rollout_ordinal") {
                            one.insert("ordinal".into(),Value::Float(*n));
                            one.insert("first_unset".into(),Value::Bool(row.get("first_unset").truthy()));
                        }
                        if repeated && found.is_empty() {
                            found.push(one.clone());
                        }
                        found.push(one);
                    }
                    Ok(found.len() < 2)
                },
            )
        })?;
        Ok(found)
    }

    /// `queued_rows(thread_id, marker)`: our own queued items: ids and client ids only.
    pub fn queued_rows(&self, thread_id: &str, marker: &str) -> Result<Vec<Map>> {
        self.queued_items(thread_id, marker, Words::Omit)
    }

    /// The watch also compares the one text item with what it sent. No
    /// message content leaves this reader, even if the marker survived an edit.
    pub fn queued_fingerprints(&self, thread_id: &str, marker: &str) -> Result<Vec<Map>> {
        self.queued_items(thread_id, marker, Words::Required)
    }

    /// A reduced row can be followed but never authorizes deletion.
    pub fn watched_queue(&self, thread_id: &str, marker: &str) -> Result<Vec<Map>> {
        self.queued_items(thread_id, marker, Words::IfAvailable)
    }

    pub fn queue_read_only(&self) -> bool {
        self.using_documented("queue")
    }

    fn queued_items(&self, thread_id: &str, marker: &str, words: Words) -> Result<Vec<Map>> {
        Self::identity_of(thread_id, marker)?;
        self.with_origin("queue", About::Thread(thread_id), |connection,documented| {
            check(connection,documented,marker)?;
            if documented && matches!(words,Words::Required) { require(connection,Need::QueueFingerprint)?; }
            let fingerprint = !documented && !matches!(words,Words::Omit);
            let rows = sql::query(
                connection,
                "SELECT id,payload_json FROM queued_items WHERE thread_id=? AND instr(payload_json,?)>0",
                &[Param::Text(thread_id), Param::Text(marker)],
            )?;
            let mut found = Vec::new();
            for row in &rows {
                let payload = json_of(&row.value("payload_json")).unwrap_or(Value::Null);
                let queue_id = row.value("id");
                if ids::is_uuid(&queue_id) && queue_has_marker(&payload, marker) {
                    let client = match &payload {
                        Value::Object(map) => match map.get("UserInput") {
                            Some(Value::Object(input)) => input.get("client_id").cloned().unwrap_or(Value::Null),
                            _ => Value::Null,
                        },
                        _ => Value::Null,
                    };
                    let mut item = obj(vec![
                        ("id", queue_id),
                        ("client_id", if ids::is_client_id(&client) { client } else { Value::Null }),
                    ]);
                    if documented && matches!(words, Words::IfAvailable) {
                        item.insert("read_only".into(), Value::Bool(true));
                    }
                    if fingerprint {
                        item.insert("words_hash".into(), crate::payload::queue_words_hash(&payload));
                    }
                    found.push(item);
                }
            }
            Ok(found)
        })
    }

    /// `queue_row(thread_id, queue_id, marker)`: whether the queued item with this exact id still exists, and still
    /// is ours: one with our id but not our marker is one somebody edited in Codex, and only that fact is returned.
    pub fn queue_row(&self, thread_id: &str, queue_id: &str, marker: &str) -> Result<Map> {
        Self::identity_of(thread_id, marker)?;
        if !is_uuid(queue_id) {
            return Err(Error::source("Invalid queue identity"));
        }
        let (row, reduced) = self.with_origin("queue", About::Thread(thread_id), |connection,documented| {
            check(connection,documented,marker)?;
            if documented {require(connection,Need::QueueId(queue_id))?;}
            Ok((sql::first(
                connection,
                "SELECT instr(payload_json,?)>0 AS has_marker FROM queued_items WHERE thread_id=? AND id=?",
                &[Param::Text(marker), Param::Text(thread_id), Param::Text(queue_id)],
            )?,documented))
        })?;
        let mut result = obj(vec![
            ("exists", Value::Bool(row.is_some())),
            (
                "has_marker",
                Value::Bool(
                    row.as_ref()
                        .is_some_and(|each| each.get("has_marker").truthy()),
                ),
            ),
        ]);
        if reduced {
            result.insert("read_only".into(), Value::Bool(true));
        }
        Ok(result)
    }

    /// `foreign_queued(thread_id, marker)`: how many items on this thread's queue are not ours. A number only.
    pub fn foreign_queued(&self, thread_id: &str, marker: &str) -> Result<i64> {
        Self::identity_of(thread_id, marker)?;
        self.with_origin("queue", About::Thread(thread_id), |connection,documented| {
            check(connection,documented,marker)?;
            let row = sql::first(
                connection,
                "SELECT count(*) FROM queued_items WHERE thread_id=? AND instr(payload_json,?)=0",
                &[Param::Text(thread_id), Param::Text(marker)],
            )?;
            Ok(match row.as_ref().map(|each| each.at(0)) {
                Some(Cell::Int(count)) => *count,
                _ => 0,
            })
        })
    }

    /// `later_turns(thread_id, after_ordinal, marker)`: turns after the failed one, each ours, someone else's, or not
    /// yet knowable - booleans and ids only. One whose first user message is not projected yet is "undetermined" while
    /// it runs (it cannot have started our item); finished without any user message (a hook blocked it, or Codex
    /// started it), someone else's.
    pub fn later_turns(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        marker: &str,
    ) -> Result<Vec<Map>> {
        self.later_turns_after(thread_id, after_ordinal, None, marker)
    }

    /// [`Self::later_turns`] with the id of the turn that ordinal belongs to, where the caller's record holds it.
    pub fn later_turns_after(
        &self,
        thread_id: &str,
        after_ordinal: &Value,
        after_turn: Option<&str>,
        marker: &str,
    ) -> Result<Vec<Map>> {
        let chain = self.following(thread_id, marker)?;
        if !pyval::is_int(after_ordinal) {
            return Err(Error::source("Invalid ordinal"));
        }
        let (condition, values) = Self::after(&chain, after_ordinal, "t.")?;
        let rows = self.with_origin(
            "history",
            About::After(&chain, after_turn, after_ordinal),
            |connection, documented| {
                check(connection, documented, marker)?;
                let mut parameters = vec![Param::Text(marker)];
                parameters.extend(values.iter().copied());
                Ok(sql::query(
                    connection,
                    &Self::later_sql(&condition),
                    &parameters,
                )?)
            },
        )?;
        Self::placed_turns(thread_id, &chain, &rows)
    }

    // Both readers ask about the first item even for a turn with no message.
    pub(super) fn later_sql(condition: &str) -> String {
        format!(
            "SELECT t.thread_id, t.turn_id, t.status, t.rollout_ordinal, \
                     t.first_user_item_id IS NOT NULL AS has_first, \
                     EXISTS(SELECT 1 FROM thread_items i WHERE i.thread_id=t.thread_id \
                     AND i.item_id=t.first_user_item_id AND i.item_type='userMessage' \
                     AND instr(i.item_json,?)>0) AS first_is_ours \
                     FROM thread_turns t WHERE {condition}"
        )
    }

    pub(super) fn placed_turns(
        thread_id: &str,
        chain: &[String],
        rows: &[Row],
    ) -> Result<Vec<Map>> {
        let mut placed: Vec<Map> = Vec::new();
        for row in rows {
            let index = row
                .get("thread_id")
                .text()
                .and_then(|id| chain.iter().position(|each| each == id))
                .ok_or(Error::Python("ValueError"))?;
            placed.push(rollout::placed(&row.dict(), &Value::from(thread_id), index));
        }
        sort_by_ordinal(&mut placed)?;
        let (slots, order) = Self::orders(chain);
        if slots != order {
            // Keep each part's sorted rows together in time order. The stored
            // ordinal still names its original slot. Missing ordinals stay last.
            let ranks: Vec<_> = slots
                .iter()
                .map(|id| order.iter().position(|part| part == id))
                .collect();
            let rank = |row: &car_machine::json::Map| {
                row.get("rollout_ordinal")
                    .and_then(whole)
                    .and_then(|n| usize::try_from(n.div_euclid(SPAN)).ok())
                    .and_then(|slot| ranks.get(slot).copied().flatten())
                    .unwrap_or(usize::MAX)
            };
            car_machine::pyval::sort_by(&mut placed, &mut |a, b| rank(a).cmp(&rank(b)));
        }
        placed.iter().map(|row| Ok(later_turn(row)?)).collect()
    }
}
