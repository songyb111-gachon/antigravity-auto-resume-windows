//! The Dashboard's chat messages (`state/chat.py`): their words only until sent.

use car_machine::json::Value;
use rusqlite::Connection;

use super::errors::{Error, Result};
use super::py;
use super::schema::CHAT_WORDS;
use super::session::AdvancedState;
use super::sql::{self, Row, float, string};
use crate::vocabulary::{ChatReason, ChatState, RecordState};

pub const CAPABILITY: &str = "codex_chat";
const COLUMNS: &str =
    "chat_id, thread_id, words, state, reason, record_id, created_at, sent_at, finished_at";

/// `_ENDS`: how a record's move ends its message.
fn ends(movement: &str) -> Option<(&'static str, &'static str)> {
    Some(match movement {
        "delivered" | "superseded" | "handed_over" => (
            ChatReason::Delivered.as_str(),
            RecordState::Finished.as_str(),
        ),
        "unproven" => (ChatReason::Unknown.as_str(), RecordState::Finished.as_str()),
        "withdrawn" => (
            ChatReason::Withdrawn.as_str(),
            RecordState::Cancelled.as_str(),
        ),
        "not_taken" => (
            ChatReason::NotTaken.as_str(),
            RecordState::Cancelled.as_str(),
        ),
        _ => return None,
    })
}

/// A waiting message stamped with its send is Codex's from then on: the launch is written before the answer of
/// `thread/queue/add` is known, so only what core sees of it may end it, and a watcher that ended in between leaves it so.
fn as_sent(mut row: Row) -> Row {
    if py::is_word(sql::get(&row, "state"), &[ChatState::Waiting.as_str()])
        && !matches!(sql::get(&row, "sent_at"), Value::Null)
    {
        row.insert(sql::key("state"), string(ChatState::InFlight.as_str()));
        row.insert(sql::key("words"), Value::Null);
    }
    row
}

fn words_of(value: &Value) -> Result<()> {
    if !py::length(value).is_some_and(|length| 0 < length && length as i64 <= CHAT_WORDS) {
        return Err(Error::state("invalid words"));
    }
    Ok(())
}

impl AdvancedState {
    /// `add_chat(thread_id, words, record_id, at=None)`: a message waiting, its record waiting with it; its id.
    pub fn add_chat(
        &self,
        thread_id: &Value,
        words: &Value,
        record_id: &Value,
        at: &Value,
    ) -> Result<i64> {
        self.add_current_chat(thread_id, words, record_id, at, &Value::Null)
    }
    pub fn add_current_chat(
        &self,
        thread_id: &Value,
        words: &Value,
        record_id: &Value,
        at: &Value,
        generation: &Value,
    ) -> Result<i64> {
        py::thread(thread_id)?;
        words_of(words)?;
        py::key(record_id, "record id")?;
        let now = self.now(at)?;
        self.writing(|connection| {
            if !matches!(generation, Value::Null) {
                super::choices::current_generation(connection, generation)?;
            }
            if sql::exists(connection, "SELECT 1 FROM records WHERE record_id=?", std::slice::from_ref(record_id))? {
                return Err(Error::state("record id taken"));
            }
            if sql::exists(connection,
                "SELECT 1 FROM chat_messages WHERE thread_id=? AND state IN ('waiting','in_flight')",
                std::slice::from_ref(thread_id))? {
                return Err(Error::refused("being_sent"));
            }
            sql::exec(
                connection,
                "INSERT INTO records (record_id, capability, thread_id, state, created_at, claims) VALUES (?,?,?,?,?,0)",
                &[
                    record_id.clone(),
                    string(CAPABILITY),
                    thread_id.clone(),
                    string(RecordState::Waiting.as_str()),
                    float(now),
                ],
            )?;
            sql::insert(
                connection,
                "INSERT INTO chat_messages (thread_id, words, state, record_id, created_at) VALUES (?,?,?,?,?)",
                &[
                    thread_id.clone(),
                    words.clone(),
                    string(ChatState::Waiting.as_str()),
                    record_id.clone(),
                    float(now),
                ],
            )
        })
    }

    /// `chats(thread_id=None, pending=False, limit=50)`: oldest first.
    pub fn chats(&self, thread_id: &Value, pending: &Value, limit: &Value) -> Result<Vec<Row>> {
        let mut clauses: Vec<String> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        if !matches!(thread_id, Value::Null) {
            py::thread(thread_id)?;
            clauses.push("thread_id=?".into());
            values.push(thread_id.clone());
        }
        if sql::truthy(pending) {
            clauses.push(format!(
                "state IN ('{}', '{}')",
                ChatState::Waiting.as_str(),
                ChatState::InFlight.as_str()
            ));
        }
        let filter = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        let mut rows = self.read(|connection| match connection {
            None => Ok(Vec::new()),
            Some(connection) => {
                values.push(py::int_of(limit)?);
                sql::all(
                    connection,
                    &format!(
                        "SELECT {COLUMNS} FROM chat_messages{filter} ORDER BY chat_id DESC LIMIT ?"
                    ),
                    &values,
                )
            }
        })?;
        rows.reverse();
        Ok(rows.into_iter().map(as_sent).collect())
    }

    /// `chat_by_record(record_id)`.
    pub fn chat_by_record(&self, record_id: &Value) -> Result<Option<Row>> {
        py::key(record_id, "record id")?;
        self.read(|connection| match connection {
            None => Ok(None),
            Some(connection) => sql::one(
                connection,
                &format!("SELECT {COLUMNS} FROM chat_messages WHERE record_id=?"),
                std::slice::from_ref(record_id),
            ),
        })
    }

    /// `chat_sent(record_id, at=None)`: its send began - in flight, its words gone.
    pub fn chat_sent(&self, record_id: &Value, at: &Value) -> Result<bool> {
        self.chat_queued(record_id, at, &Value::Null)
    }
    fn chat_queued(&self, record_id: &Value, at: &Value, queue_id: &Value) -> Result<bool> {
        let queue = if car_machine::domain::ids::is_uuid(queue_id) {
            queue_id.clone()
        } else {
            Value::Null
        };
        py::key(record_id, "record id")?;
        let now = self.now(at)?;
        self.writing(|connection| {
            let moved = sql::exec(
                connection,
                "UPDATE chat_messages SET state=?, words=NULL, sent_at=? WHERE record_id=? AND state=?",
                &[
                    string(ChatState::InFlight.as_str()),
                    float(now),
                    record_id.clone(),
                    string(ChatState::Waiting.as_str()),
                ],
            )? == 1;
            if moved {
                sql::exec(
                    connection,
                    "UPDATE records SET state=?, claimed_at=?, queue_id=? WHERE record_id=?",
                    &[string(RecordState::InFlight.as_str()),float(now),queue,record_id.clone()],
                )?;
            }
            Ok(moved)
        })
    }

    /// `chat_released(record_id)`: a claim given back before its send began.
    pub fn chat_released(&self, record_id: &Value) -> Result<bool> {
        py::key(record_id, "record id")?;
        let now = self.now(&Value::Null)?;
        self.writing(|connection| {
            let released = sql::exec(
                connection,
                "UPDATE records SET state=? WHERE record_id=? AND state=? AND EXISTS \
                 (SELECT 1 FROM chat_messages WHERE record_id=? AND state=?)",
                &[
                    string(RecordState::Waiting.as_str()),
                    record_id.clone(),
                    string(RecordState::InFlight.as_str()),
                    record_id.clone(),
                    string(ChatState::Waiting.as_str()),
                ],
            )? == 1;
            if released {
                // Only an explicit pre-send release can undo a launch stamp. Unknown stays in flight.
                sql::exec(
                    connection,
                    "UPDATE chat_messages SET sent_at=NULL WHERE record_id=? AND state='waiting'",
                    std::slice::from_ref(record_id),
                )?;
                // Chat was turned off while it was being sent: it never went, and does not wait for another day.
                if sql::exists(
                    connection,
                    "SELECT 1 FROM records WHERE record_id=? AND withdraw=1",
                    std::slice::from_ref(record_id),
                )? {
                    turned_off(connection, record_id, now)?;
                }
            }
            Ok(released)
        })
    }

    /// `chat_ended(record_id, move, at=None)`: a sent message's end, as core's move says it.
    pub fn chat_ended(&self, record_id: &Value, movement: &Value, at: &Value) -> Result<bool> {
        py::key(record_id, "record id")?;
        if matches!(movement, Value::Array(_) | Value::Object(_)) {
            return Err(Error::type_error("unhashable type"));
        }
        let Some((reason, state)) = py::text(movement).and_then(ends) else {
            return Err(Error::state("invalid move"));
        };
        let now = self.now(at)?;
        self.writing(|connection| {
            let ended = sql::exec(
                connection,
                "UPDATE chat_messages SET state=?, reason=?, words=NULL, finished_at=? WHERE record_id=? AND state IN \
                 (?, ?)",
                &[
                    string(if state == RecordState::Finished.as_str() {
                        ChatState::Done.as_str()
                    } else {
                        ChatState::Cancelled.as_str()
                    }),
                    string(reason),
                    float(now),
                    record_id.clone(),
                    string(ChatState::Waiting.as_str()),
                    string(ChatState::InFlight.as_str()),
                ],
            )? == 1;
            if ended {
                sql::exec(
                    connection,
                    "UPDATE records SET state=?, finished_at=? WHERE record_id=?",
                    &[string(state), float(now), record_id.clone()],
                )?;
            }
            Ok(ended)
        })
    }

    /// `chat_moved(record_id, move, reason=None, at=None)`: what core told of a chat message's record (P14).
    pub fn chat_moved(
        &self,
        record_id: &Value,
        movement: &Value,
        reason: &Value,
        at: &Value,
    ) -> Result<Option<Row>> {
        self.chat_queue_moved(record_id, movement, reason, at, &Value::Null)
    }
    pub fn chat_queue_moved(
        &self,
        record_id: &Value,
        movement: &Value,
        reason: &Value,
        at: &Value,
        queue_id: &Value,
    ) -> Result<Option<Row>> {
        py::key(record_id, "record id")?;
        let movement = py::py_str(movement);
        if self.chat_by_record(record_id)?.is_none() {
            return Ok(None);
        }
        match movement.as_str() {
            "sent" => {
                self.chat_queued(record_id, at, queue_id)?;
            }
            "released" | "not_started" => {
                self.chat_released(record_id)?;
            }
            "withdrawn" => {
                let end = if py::is_word(reason, &["paused"]) {
                    "withdrawn"
                } else {
                    "not_taken"
                };
                self.chat_ended(record_id, &string(end), at)?;
            }
            other if ends(other).is_some() => {
                self.chat_ended(record_id, &string(other), at)?;
            }
            "waiting" | "withdraw_refused" => {}
            _ => return Ok(None),
        }
        Ok(Some(super::resets::moved(
            string(CAPABILITY),
            movement == "unproven",
        )))
    }

    /// `chats_in_flight()`.
    pub fn chats_in_flight(&self) -> Result<Vec<Row>> {
        self.read(|db| match db {
            None => Ok(Vec::new()),
            Some(db) => Ok(sql::all(
                db,
                "SELECT m.*,r.queue_id FROM chat_messages m LEFT JOIN records r \
                 ON r.record_id=m.record_id WHERE m.state='in_flight' OR (m.state='waiting' \
                 AND m.sent_at IS NOT NULL) ORDER BY m.chat_id LIMIT 50",
                &[],
            )?
            .into_iter()
            .map(as_sent)
            .collect()),
        })
    }

    /// `release_unlaunched_chats(after, at=None)`.
    pub fn release_unlaunched_chats(&self, after: &Value, at: &Value) -> Result<i64> {
        let now = self.now(at)?;
        self.transaction(false, |connection| {
            let Some(connection) = connection else {
                return Ok(0);
            };
            let after = py::minus_operand(after)?;
            let keys = sql::tuples(
                connection,
                "SELECT c.record_id FROM chat_messages m JOIN records c ON c.record_id = m.record_id WHERE m.state=? \
                 AND m.sent_at IS NULL AND c.state=? AND c.claimed_at IS NOT NULL AND c.claimed_at <= ?",
                &[string(ChatState::Waiting.as_str()), string(RecordState::InFlight.as_str()), float(now - after)],
            )?;
            for key in &keys {
                sql::exec(
                    connection,
                    "UPDATE records SET state=? WHERE record_id=? AND state=?",
                    &[string(RecordState::Waiting.as_str()), key[0].clone(), string(RecordState::InFlight.as_str())],
                )?;
            }
            Ok(keys.len() as i64)
        })
    }

    /// `cancel_chat(reason, record_id=None, thread_id=None, at=None)`: waiting messages cancelled; how many. One whose
    /// send began is not (`as_sent`).
    pub fn cancel_chat(
        &self,
        reason: &Value,
        record_id: &Value,
        thread_id: &Value,
        at: &Value,
    ) -> Result<i64> {
        let reason = py::closed(reason, ChatReason::ALL, "reason")?;
        let mut clauses = vec!["state=?", "sent_at IS NULL"];
        let mut values = vec![string(ChatState::Waiting.as_str())];
        if !matches!(record_id, Value::Null) {
            clauses.push("record_id=?");
            values.push(py::word(py::key(record_id, "record id")?));
        }
        if !matches!(thread_id, Value::Null) {
            clauses.push("thread_id=?");
            values.push(py::word(py::thread(thread_id)?));
        }
        let now = self.now(at)?;
        self.transaction(false, |connection| {
            let Some(connection) = connection else {
                return Ok(0);
            };
            let keys = sql::tuples(
                connection,
                &format!("SELECT record_id FROM chat_messages WHERE {}", clauses.join(" AND ")),
                &values,
            )?;
            for key in &keys {
                sql::exec(
                    connection,
                    "UPDATE chat_messages SET state=?, reason=?, words=NULL, finished_at=? WHERE record_id=?",
                    &[string(ChatState::Cancelled.as_str()), string(reason), float(now), key[0].clone()],
                )?;
                sql::exec(
                    connection,
                    "UPDATE records SET state=?, finished_at=? WHERE record_id=?",
                    &[string(RecordState::Cancelled.as_str()), float(now), key[0].clone()],
                )?;
            }
            Ok(keys.len() as i64)
        })
    }
}

/// `end_pending(connection, capabilities, now)`: every chat message still waiting cancelled (turned_off). One whose send
/// began is noted, for the day it comes back unsent (`chat_released`).
pub fn end_pending(connection: &Connection, capabilities: &[Value], now: f64) -> Result<()> {
    if !capabilities
        .iter()
        .any(|capability| sql::py_eq(capability, &string(CAPABILITY)))
    {
        return Ok(());
    }
    sql::exec(
        connection,
        "UPDATE records SET withdraw=1 WHERE state='in_flight' AND record_id IN \
         (SELECT record_id FROM chat_messages WHERE state='waiting' AND sent_at IS NOT NULL)",
        &[],
    )?;
    let rows = sql::tuples(
        connection,
        "SELECT record_id FROM chat_messages WHERE state=? AND sent_at IS NULL",
        &[string(ChatState::Waiting.as_str())],
    )?;
    for row in rows {
        turned_off(connection, &row[0], now)?;
    }
    Ok(())
}

/// One message cancelled because chat was turned off.
fn turned_off(connection: &Connection, record_id: &Value, now: f64) -> Result<()> {
    sql::exec(
        connection,
        "UPDATE chat_messages SET state=?, reason=?, words=NULL, finished_at=? WHERE record_id=?",
        &[
            string(ChatState::Cancelled.as_str()),
            string(ChatReason::TurnedOff.as_str()),
            float(now),
            record_id.clone(),
        ],
    )?;
    sql::exec(
        connection,
        "UPDATE records SET state=?, finished_at=? WHERE record_id=? AND state<>?",
        &[
            string(RecordState::Cancelled.as_str()),
            float(now),
            record_id.clone(),
            string(RecordState::Finished.as_str()),
        ],
    )?;
    Ok(())
}
