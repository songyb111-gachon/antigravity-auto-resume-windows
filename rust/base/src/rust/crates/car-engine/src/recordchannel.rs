//! A person's message from the edition's plug, sent marker-free through its channel (v0.6.19, the in-app chat)
//! (`engine/recordchannel.py`; seat S7.2a2).
//!
//! A record of the plug's (P2, [`crate::plugrecords`]) goes through core's own backend, its words ending in its
//! marker, and a channel the plug names for one waits instead - but a person's own MESSAGE for which the plug names a
//! channel (P5) and answers CLIENT_ID at P15: its words go with no marker, under the client id core derives from the
//! record's id, and every look that proves, follows, takes back or settles it is made for that id.

use car_machine::domain::ids;
use car_machine::json::{Map, Value};
use car_machine::lax::Fault;
use car_machine::pyval;
use car_policy::plug::{Alternative, Answer, RecordMove, RecordPurpose};

use crate::Engine;
use crate::Rec;
use crate::plugrecords::{NOTED_LIMIT, field, later_of, text_field};

/// v0.6.26 (review K3): how long after a watcher's start a record of the plug's gone from Codex's queue, which this
/// watcher never saw there, waits for its marker in Codex's history before it is unproven.
pub const RESTART_GRACE: f64 = 3600.0;

/// The digest of the words as they were handed to Codex, kept beside a sent record or claim (A17).
pub(crate) fn words_hash(words: &str) -> String {
    car_machine::hash::hex(&car_machine::hash::sha256(words.as_bytes()))
}

/// Who the one send of a record goes to, as `_marker_free` asks it: handed in flight (no sender), core's backend, or
/// a channel the plug named.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Carrier {
    InFlight,
    Backend,
    Channel,
}

fn read_only(item: &Map) -> bool {
    item.get("read_only").is_some_and(pyval::truthy)
}

/// `record.get("purpose", RecordPurpose.MESSAGE) == RecordPurpose.MESSAGE`.
fn is_message(record: &Map) -> bool {
    match record.get("purpose") {
        None => true,
        Some(purpose) => pyval::text(purpose) == Some(RecordPurpose::Message.as_str()),
    }
}

struct Paused;

pub(crate) struct Withdrawal {
    item: String,
    at: f64,
    deleted: Option<&'static str>,
}

// Some outgoing stores keep the send time but never learn the queue id.
// Bind the deletion to that submission. Never reuse an undated receipt.
fn deletion_key(record: &Map) -> Option<String> {
    let id = crate::py::text_of(record, "record_id")?;
    if let Some(queue) = crate::py::text_of(record, "queue_id") {
        return Some(format!("deleted/{id}/{queue}"));
    }
    let at = pyval::Num::of(record.get("sent_at")?)?.as_f64();
    Some(format!("deleted/{id}/at/{:x}", at.to_bits()))
}

impl car_policy::plug::View for Paused {
    fn watch_only(&self) -> bool {
        true
    }
}

impl Engine {
    /// The replacement cannot keep watching these records. Ask for one watch-only batch,
    /// using the same proof, edit check and callbacks as a pause. No stored switch changes.
    pub fn finish_records(&mut self, until: std::time::Instant) -> bool {
        self.restore_flying();
        let pending: Vec<_> = self.flying().values().cloned().collect();
        for item in pending {
            if std::time::Instant::now() >= until {
                return false;
            }
            let Ok(mut record) = item.into_object() else {
                return false;
            };
            record.insert("withdraw".into(), Value::Bool(true));
            if self.watch_record(&record, true).is_err() {
                return false;
            }
        }
        self.flying().is_empty() && self.plug.records(&Paused).is_ok_and(|rows| rows.is_empty())
    }

    /// The records in flight this watcher has not seen itself, from the plug: a watcher started while recovery is paused
    /// has none of its own, and the pause takes them back too. One it sent or watched stays as it holds it - paused, the
    /// plug says nothing new of those - and one a pause leaves in Codex's queue (`pause_keeps`) is not asked back
    /// meanwhile either: the plug's own time for that is looked at when recovery goes on.
    pub(crate) fn restore_flying(&mut self) {
        if self.plug.edition() != car_policy::plug::Edition::Advanced {
            return;
        }
        let Ok(rows) = self.plug.records(&Paused) else {
            return;
        };
        for item in rows {
            let Ok(record) = item.into_object() else {
                continue;
            };
            if record.get("state").and_then(pyval::text)
                != Some(crate::plugrecords::IN_FLIGHT_RECORD)
            {
                continue;
            }
            let Ok(queued) = self.record_queued(record) else {
                continue;
            };
            let Ok(carried) = self.record_carried(Rec::from_row(queued), Carrier::InFlight) else {
                continue;
            };
            let mut row = carried.into_row();
            if row.get("pause_keeps").is_some_and(pyval::truthy) {
                row.insert("withdraw".into(), Value::Bool(false));
            }
            if let Some(Value::Str(id)) = row.get("record_id") {
                let id = id.clone();
                self.flying().entry(id).or_insert(Value::Object(row));
            }
        }
    }

    /// `_marker_free(record, sender)`: whether a person's MESSAGE the plug named a channel for (or handed in flight)
    /// goes marker-free - P15 asked once; a look that raises is no.
    pub(crate) fn marker_free(&self, record: &Rec, carrier: Carrier) -> bool {
        if !is_message(record.row()) || carrier == Carrier::Backend {
            return false;
        }
        matches!(
            self.plug.delivery(record.whole()),
            Answer::Is(Alternative::ClientId)
        )
    }

    /// `_record_carried(record, sender)`: `record` with the client id core derives from its id where it goes
    /// marker-free, else with none.
    pub(crate) fn record_carried(&self, mut record: Rec, carrier: Carrier) -> Result<Rec, Fault> {
        let client = if self.marker_free(&record, carrier) {
            Value::from(
                ids::continuation_client_id(text_field(record.row(), "record_id")?).as_str(),
            )
        } else {
            Value::Null
        };
        record.set("client_id", client);
        Ok(record)
    }

    /// `_record_queued(record)`: a record handed in flight, with the queue item Codex said it took at its send where
    /// the plug kept none, and when it was last seen in Codex's queue (B1, K3).
    pub(crate) fn record_queued(&mut self, record: Map) -> Result<Map, Fault> {
        let mut record = record;
        let id = text_field(&record, "record_id")?;
        let grace =
            self.watching_since + RESTART_GRACE - self.options.unknown_reconcile_window_seconds;
        let known = self.flying().get(id);
        let absent = |found: Option<&Value>| matches!(found, None | Some(Value::Null));
        let mut seen = None;
        if let Some(Value::Object(known)) = known {
            if absent(record.get("queue_id"))
                && let Some(queue) = known.get("queue_id").filter(|q| !matches!(q, Value::Null))
            {
                record.insert("queue_id".into(), queue.clone());
            }
            seen = known.get("seen_at").filter(|at| pyval::truthy(at));
        }
        if !absent(record.get("sent_at")) && (!absent(record.get("queue_id")) || seen.is_some()) {
            let at = later_of(
                field(&record, "sent_at")?,
                seen.unwrap_or(&Value::Float(grace)),
            )?;
            record.insert("seen_at".into(), at);
        }
        // A successful delete may have outlived the watcher while history
        // was unavailable. Only the very same queue receipt can finish it.
        let id = text_field(&record, "record_id")?;
        if !self.back_refused.contains_key(id)
            && !self.flying().contains_key(id)
            && let Some(key) = deletion_key(&record)
            && let Ok(Some(proof)) = self.store.queue_digest(&key, None)
            && let Some((item, why)) = proof.split_once('/')
            && ids::is_uuid(&Value::from(item))
            && crate::py::text_of(&record, "queue_id").is_none_or(|known| known == item)
            && matches!(why, "paused" | "user_cancelled")
        {
            if self.back_refused.len() >= NOTED_LIMIT {
                self.back_refused.clear();
            }
            self.back_refused.insert(
                id.to_owned(),
                Withdrawal {
                    item: item.to_owned(),
                    at: f64::NEG_INFINITY,
                    deleted: Some(if why == "paused" {
                        "paused"
                    } else {
                        "user_cancelled"
                    }),
                },
            );
        }
        Ok(record)
    }

    /// `_record_client(record)`: the client id `record` goes under with no marker - the one core derives from its id.
    pub(crate) fn record_client(record: &Map) -> Result<Option<String>, Fault> {
        let Some(client) = record
            .get("client_id")
            .filter(|found| !matches!(found, Value::Null))
        else {
            return Ok(None);
        };
        if !is_message(record) {
            return Ok(None);
        }
        let derived = ids::continuation_client_id(text_field(record, "record_id")?);
        Ok((pyval::text(client) == Some(derived.as_str())).then_some(derived))
    }

    /// `_record_proof(record)`: its derived client id marker-free, else its marker.
    pub(crate) fn record_proof(record: &Map) -> Result<String, Fault> {
        match Engine::record_client(record)? {
            Some(client) => Ok(client),
            None => Ok(text_field(record, "marker")?.to_owned()),
        }
    }

    /// `_record_words(record)`: the words alone marker-free, else the words, a blank line and the marker.
    pub(crate) fn record_words(record: &Map) -> Result<String, Fault> {
        let words = text_field(record, "words")?;
        if Engine::record_client(record)?.is_some() {
            return Ok(words.to_owned());
        }
        Ok(format!("{words}\n\n{}", text_field(record, "marker")?))
    }

    // A marker is part of the words. Never compare a marker-free delivery
    // with a receipt for the marked form of the same record (or vice versa).
    fn receipt_key(record: &Map, id: &str) -> String {
        if matches!(Self::record_client(record), Ok(Some(_))) {
            format!("{id}/client")
        } else {
            id.to_owned()
        }
    }

    /// The digest of a record's words, kept as it is sent and before the record lets them go.
    pub(crate) fn keep_words_sent(&mut self, record: &Map) {
        if self.source.queue_fingerprints()
            && let (Ok(id), Ok(words)) = (
                text_field(record, "record_id"),
                Engine::record_words(record),
            )
        {
            if self.words_sent.len() > NOTED_LIMIT {
                self.words_sent.clear();
            }
            let digest = words_hash(&words);
            let _ = self
                .store
                .queue_digest(&Self::receipt_key(record, id), Some(&digest));
            self.words_sent.insert(id.to_owned(), digest);
        }
    }

    /// A replacement is not a request to cancel. Only withdraw an item
    /// matching the durable receipt. A person's explicit stop still wins.
    fn edited(
        &self,
        record: &Map,
        thread: &str,
        queue_id: &str,
        replacing: bool,
        unreceipted: Option<&[Map]>,
    ) -> Result<bool, Fault> {
        let id = text_field(record, "record_id")?;
        let memory = self.words_sent.get(id).filter(|_| !replacing).cloned();
        let Some(sent) = memory.or_else(|| {
            self.store
                .queue_digest(&Self::receipt_key(record, id), None)
                .ok()
                .flatten()
                .filter(|hash| ids::is_digest(&Value::from(hash.as_str())))
        }) else {
            return if replacing {
                Err(Fault::from_class("ValueError"))
            } else {
                Ok(false)
            };
        };
        let proof = Engine::record_proof(record)?;
        let asked;
        let items = match unreceipted {
            Some(items) => items,
            None => {
                asked = match self.source.queued_rows(thread, &proof) {
                    Err(_) if !replacing => return Ok(false),
                    result => result?,
                };
                &asked
            }
        };
        if items.iter().any(read_only) {
            return Err(Fault::from_class("SourceError"));
        }
        let mut matches = items
            .iter()
            .filter(|item| crate::py::text_of(item, "id") == Some(queue_id));
        let hash = matches
            .next()
            .and_then(|item| item.get("words_hash"))
            .filter(|value| ids::is_digest(value))
            .and_then(pyval::text);
        if matches.next().is_some() || (replacing && (items.len() != 1 || hash.is_none())) {
            // An inconclusive comparison proves neither an edit nor a safe deletion.
            return Err(Fault::from_class("ValueError"));
        }
        Ok(hash.is_some_and(|now| now != sent))
    }

    /// `_take_back(record)`: a record still in Codex's queue a person cancelled - or any while recovery is paused (but
    /// one marked `pause_keeps`) or its conversation off - taken back out of the queue: WITHDRAWN once Codex deleted
    /// it and its marker is nowhere in the history, WITHDRAW_REFUSED where Codex would not. True where asked.
    pub(crate) fn take_back(
        &mut self,
        record: &Map,
        replacing: bool,
        unreceipted: Option<&[Map]>,
        observed: Option<&Map>,
    ) -> Result<bool, Fault> {
        if observed.is_some_and(read_only)
            || unreceipted.is_some_and(|items| items.iter().any(read_only))
        {
            return Ok(false);
        }
        let thread = text_field(record, "thread_id")?.to_owned();
        let settings = self.store.settings()?;
        let enabled = pyval::truthy(settings.get("enabled").unwrap_or(&Value::Null));
        let keeps = record.get("pause_keeps").is_some_and(pyval::truthy);
        let paused = (!enabled || self.managed.disable_auto_resume) && !keeps;
        let asked = pyval::truthy(field(record, "withdraw")?)
            || paused
            || !self.store.thread_enabled(&thread)?;
        if !asked {
            return Ok(false);
        }
        let id = text_field(record, "record_id")?.to_owned();
        let queue_id = match field(record, "queue_id")? {
            Value::Str(queue) => queue.as_str().unwrap_or_default().to_owned(),
            // The one item in the queue that is ours by its proof, or none: watched as it is.
            Value::Null => {
                let client = Engine::record_client(record)?;
                match recovered_item(unreceipted.unwrap_or_default(), client.as_deref()) {
                    Some(id) => id,
                    None if replacing => return Err(Fault::from_class("ValueError")),
                    None => return Ok(false),
                }
            }
            _ => return Err(Fault::from_class("TypeError")),
        };
        if self.edited(record, &thread, &queue_id, replacing, unreceipted)? {
            // Somebody wrote other words over ours in Codex's queue: it is theirs now, and never deleted.
            self.record_told(record, RecordMove::HandedOver, None)?;
            return Ok(true);
        }
        if self.source.queue_read_only() {
            return Ok(false);
        }
        if replacing && !self.plug.resumes_after_pause(&id) {
            // The outgoing store may have discarded the only copy of these words.
            // Let Codex finish them and refuse the replacement in the meantime.
            return Err(Fault::from_class("ValueError"));
        }
        let now = self.now();
        if self.back_refused.get(&id).is_some_and(|last| {
            last.deleted.is_none()
                && last.item == queue_id
                && (0.0..self.options.delete_retry_seconds).contains(&(now - last.at))
        }) {
            return Ok(false);
        }
        if self.back_refused.len() >= NOTED_LIMIT {
            self.back_refused.clear();
        }
        self.back_refused.insert(
            id.clone(),
            Withdrawal {
                item: queue_id.clone(),
                at: now,
                deleted: None,
            },
        );
        let deleted = matches!(
            self.backend.delete_queue(&thread, &queue_id)?,
            Value::Bool(true)
        );
        if deleted {
            let reason = if paused || replacing {
                "paused"
            } else {
                "user_cancelled"
            };
            match self
                .source
                .marker_rows(&thread, &Engine::record_proof(record)?)
            {
                Ok(rows) if rows.is_empty() => {
                    self.withdrawn(record, reason)?;
                    return Ok(true);
                }
                Err(_) => {
                    if let Some(entry) = self.back_refused.get_mut(&id) {
                        entry.deleted = Some(reason);
                    }
                    if let Some(key) = deletion_key(record) {
                        let _ = self
                            .store
                            .queue_digest(&key, Some(&format!("{queue_id}/{reason}")));
                    }
                }
                Ok(_) => {}
            }
        }
        self.record_told(
            record,
            RecordMove::WithdrawRefused,
            Some(("consent", "withdraw_unconfirmed")),
        )?;
        self.log(Some(&thread), "plug_record_withdraw_refused", Value::Null);
        Ok(true)
    }

    pub(super) fn pending_delete(
        &mut self,
        record: &Map,
        held: bool,
    ) -> Result<Option<&'static str>, Fault> {
        let id = text_field(record, "record_id")?;
        let Some(last) = self.back_refused.get_mut(id) else {
            return Ok(None);
        };
        if last.deleted.is_some() && held {
            // It returned. Its previous deletion no longer proves anything.
            last.deleted = None;
            last.at = f64::NEG_INFINITY;
            if let Some(key) = deletion_key(record) {
                let _ = self.store.queue_digest(&key, Some(""));
            }
        }
        Ok(last.deleted)
    }

    pub(super) fn withdrawn(&mut self, record: &Map, reason: &str) -> Result<(), Fault> {
        self.record_told(record, RecordMove::Withdrawn, Some(("consent", reason)))?;
        self.log(
            Some(text_field(record, "thread_id")?),
            "plug_record_withdrawn",
            Value::Null,
        );
        Ok(())
    }
}

/// The id of the only item among those `queued_rows` found by a record's proof - its marker, or its client id, which is
/// then the item's own too.
fn recovered_item(queued: &[Map], client: Option<&str>) -> Option<String> {
    let [one] = queued else { return None };
    let id = one.get("id").filter(|id| ids::is_uuid(id))?;
    (client.is_none() || one.get("client_id").and_then(pyval::text) == client)
        .then(|| pyval::text(id).map(str::to_owned))
        .flatten()
}

#[test]
fn restart_recovers_only_one_matching_client_item() {
    let client = "11111111-1111-4111-8111-111111111111";
    let id = "22222222-2222-4222-8222-222222222222";
    let mut item = Map::new();
    item.insert("id".into(), id.into());
    item.insert("client_id".into(), client.into());
    assert_eq!(
        recovered_item(std::slice::from_ref(&item), Some(client)).as_deref(),
        Some(id)
    );
    assert_eq!(
        recovered_item(std::slice::from_ref(&item), None).as_deref(),
        Some(id)
    );
    assert_eq!(
        recovered_item(std::slice::from_ref(&item), Some("other")),
        None
    );
    assert_eq!(recovered_item(&[item.clone(), item], None), None);
}
