//! What waits in the app for a conversation: the engine's questions about a queue.
//!
//! A product without a `Pending` part has said in its tables that nothing of its app waits anywhere it could be read or
//! taken back from ([`car_machine::app::traits::Application::nothing_waits`] says the same). Everything else that is not
//! known is an error.

use crate::join::{Join, UNREAD};
use crate::rows::row;
use car_machine::app::error::{Answer, Coverage, Found};
use car_machine::app::evidence::PendingItem;
use car_machine::app::ids::ReceiptId;
use car_machine::app::traits::Proof;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;

/// Whether an item carries this proof.
pub(crate) fn carries(item: &PendingItem, proof: &Proof) -> Answer<bool> {
    match proof {
        Proof::Marker(ours) => item
            .marker
            .as_ref()
            .map(|marker| marker.as_ref() == Some(ours)),
        Proof::Client(ours) => Answer::Known(item.client_id.as_ref() == Some(ours)),
        Proof::Turn => Answer::Known(false),
    }
}

/// The store's queue key is a UUID. Keep native UUIDs, and give other receipts a
/// stable key across restarts. Only a unique, freshly read item can be withdrawn,
/// always by its original product id and proof, never by the key.
pub(crate) fn queue_key(id: &ReceiptId) -> String {
    let text = id.as_str();
    if car_machine::app::ids::Form::Uuid.accepts(text) {
        text.to_owned()
    } else {
        car_machine::domain::ids::continuation_client_id(&format!("queue/{text}"))
    }
}

impl Join {
    pub(crate) fn pending(&self, thread: &str) -> Py<Found<PendingItem>> {
        let conversation = self.conversation(thread)?;
        let found: Found<PendingItem> = self.ask(|app| match app.pending {
            None if self.rules.no_queue => Ok(Found::whole(Vec::new())),
            None => Err(UNREAD),
            Some(pending) => pending.pending(&conversation).map_err(|_| UNREAD),
        })?;
        let ours = |item: &PendingItem| {
            item.conversation == conversation
                && self.spec.identities.receipt(item.id.as_str()).as_ref() == Some(&item.id)
        };
        if found.items.iter().all(ours) {
            Ok(found)
        } else {
            Err(UNREAD)
        }
    }

    /// Everything that waits, each with whether it carries `proof`. A list with a hole in it, or an item nobody can
    /// place, is no list.
    fn sorted(&self, thread: &str, proof: &Proof) -> Py<Vec<(PendingItem, bool)>> {
        let found = self.pending(thread)?;
        if found.coverage != Coverage::Whole {
            return Err(UNREAD);
        }
        let mut items = Vec::with_capacity(found.items.len());
        for item in found.items {
            match carries(&item, proof) {
                Answer::Known(ours) => items.push((item, ours)),
                Answer::Unknown(_) => return Err(UNREAD),
            }
        }
        Ok(items)
    }

    pub(crate) fn queued(&self, thread: &str, proof: &str) -> Py<Vec<Map>> {
        let items = self.sorted(thread, &self.proof(proof)?)?;
        Ok(items
            .iter()
            .filter(|(_, ours)| *ours)
            .map(|(item, _)| {
                let client = item.client_id.as_ref().map(|client| client.as_str());
                let words = match &item.words_hash {
                    Answer::Known(words) => Value::from(words.as_str()),
                    Answer::Unknown(_) => Value::Null,
                };
                row(vec![
                    ("id", Value::from(queue_key(&item.id))),
                    ("client_id", client.map_or(Value::Null, Value::from)),
                    ("words_hash", words),
                    ("read_only", Value::Bool(false)),
                ])
            })
            .collect())
    }

    pub(crate) fn queue_item(&self, thread: &str, id: &str, proof: &str) -> Py<Map> {
        let proof = self.proof(proof)?;
        let found = self.pending(thread)?;
        let item = match found.only(|item| queue_key(&item.id) == id) {
            Answer::Known(item) => item,
            Answer::Unknown(_) => return Err(UNREAD),
        };
        let ours = match item.map(|item| carries(item, &proof)) {
            None => false,
            Some(Answer::Known(ours)) => ours,
            Some(Answer::Unknown(_)) => return Err(UNREAD),
        };
        Ok(row(vec![
            ("exists", Value::Bool(item.is_some())),
            ("has_marker", Value::Bool(ours)),
        ]))
    }

    /// `foreign_queued(thread, proof)`: how many items without our proof wait.
    pub(crate) fn foreign(&self, thread: &str, proof: &str) -> Py<i64> {
        let items = self.sorted(thread, &self.proof(proof)?)?;
        let others = items.iter().filter(|(_, ours)| !*ours).count();
        i64::try_from(others).map_err(|_| UNREAD)
    }

    /// How many items with our proof wait.
    pub(crate) fn own_waiting(&self, thread: &str, proof: &Proof) -> Py<u64> {
        let items = self.sorted(thread, proof)?;
        u64::try_from(items.iter().filter(|(_, ours)| *ours).count()).map_err(|_| UNREAD)
    }
}
