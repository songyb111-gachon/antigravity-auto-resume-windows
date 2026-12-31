//! The last look before launch. A file snapshot lasts only through the
//! history questions, never across a queue helper call or a consent check.
use super::*;
use crate::documented::{After, Need, require};

#[derive(Clone)]
pub(super) struct Pinned {
    db: look::Snapshot,
    documented: bool,
    id: String,
    owner: std::thread::ThreadId,
}

// Only this reader, on this stack, can ask follow-up questions (including
// compaction) of the same connection. A clone never inherits the pin.
#[derive(Default)]
pub(super) struct History(Mutex<Option<Pinned>>);

impl Clone for History {
    fn clone(&self) -> Self {
        Self::default()
    }
}

struct Release<'a>(&'a History);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap_or_else(|p| p.into_inner()).take();
    }
}

impl History {
    pub(super) fn current(&self) -> Result<Option<Pinned>> {
        let held = self.0.lock().map_err(|_| Error::unavailable())?;
        if held
            .as_ref()
            .is_some_and(|p| p.owner != std::thread::current().id())
        {
            return Err(Error::unavailable());
        }
        Ok(held.clone())
    }

    fn hold(&self, pin: Pinned) -> Result<Release<'_>> {
        let mut held = self.0.lock().map_err(|_| Error::unavailable())?;
        if held.is_some() {
            return Err(Error::unavailable());
        }
        *held = Some(pin);
        Ok(Release(self))
    }
}

impl Pinned {
    pub(super) fn read<T>(
        &self,
        about: About<'_>,
        body: impl FnOnce(&Connection, Option<&look::Observed>) -> Result<T>,
    ) -> Result<T> {
        let held = self.db.try_lock().map_err(|_| Error::unavailable())?;
        let db = &held.db;
        if self.documented {
            // The complete walk still needs the recorded anchor for an
            // ordinal comparison. Never broaden a reduced answer to a split.
            match about {
                About::Thread(id) if id == self.id => {}
                About::Chain([id]) if id == &self.id => {}
                About::After([id], Some(turn), ordinal) if id == &self.id && is_uuid(turn) => {
                    let n = whole(ordinal)
                        .filter(|n| (0..SPAN).contains(n))
                        .ok_or_else(Error::unavailable)?;
                    require(
                        db,
                        Need::After(&After {
                            turn_id: turn.to_owned(),
                            ordinal: n as i64,
                        }),
                    )?;
                }
                _ => return Err(Error::unavailable()),
            }
        }
        body(db, self.documented.then_some(&held))
    }
}

impl LocalSource {
    // A single existence test covers both proofs, other input and even
    // malformed payloads. Never infer the absence of a discarded client id.
    fn empty_queue(&self, id: &str, proof: &str, marker: &str) -> Result<bool> {
        self.discard_snapshot(id);
        self.with_origin("queue", About::Thread(id), |db, reduced| {
            if reduced {
                require(db, Need::Marker(proof))?;
                require(db, Need::Marker(marker))?;
            }
            Ok(sql::first(
                db,
                "SELECT 1 FROM queued_items WHERE thread_id=? LIMIT 1",
                &[Param::Text(id)],
            )?
            .is_none())
        })
    }

    pub fn launch_clear(
        &self,
        id: &str,
        proof: &str,
        marker: &str,
        valid: &mut dyn FnMut(&Map) -> bool,
        queued: &mut bool,
    ) -> Result<bool> {
        let Some(walk) = self.observe_rollout(id) else {
            return Ok(false);
        };
        self.begin_last_look();
        *queued = !self.empty_queue(id, proof, marker)?;
        if *queued {
            return Ok(false);
        }
        let slot = DB_KINDS
            .iter()
            .position(|k| k.name == "history")
            .ok_or_else(Error::unavailable)?;
        let opened = self.open_for_read(slot, sql::BUSY_TIMEOUT, None, About::Thread(id))?;
        let (db, documented) = match opened {
            batch::Opened::File(file) => {
                self.reset_break(slot);
                let db = file.into_connection();
                db.execute_batch("BEGIN")?;
                (
                    Arc::new(Mutex::new(look::Observed { db, walk: None })),
                    false,
                )
            }
            batch::Opened::Documented(db) => (db, true),
        };
        let held = self.launch.hold(Pinned {
            db,
            documented,
            id: id.to_owned(),
            owner: std::thread::current().id(),
        })?;
        let fresh = if documented {
            self.with_origin("history", About::Thread(id), |db, _| {
                Ok(matches!(
                    projections::documented(self, db, id, Some(&walk))?,
                    projections::Projection::Documented(Some(true))
                ))
            })?
        } else {
            self.projection(id)?.get("fresh") == Some(&Value::Bool(true))
        };
        if !fresh
            || !self.latest(id)?.as_ref().is_some_and(valid)
            || self.history_marker(id, proof)? != Cell::Int(0)
            || (marker != proof && self.history_marker(id, marker)? != Cell::Int(0))
        {
            return Ok(false);
        }
        drop(held);
        *queued = !self.empty_queue(id, proof, marker)?;
        Ok(!*queued && walk.unchanged(self, id))
    }
}
