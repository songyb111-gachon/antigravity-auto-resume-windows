//! A timed pass can ask several SQL questions of one complete reduced list.
//! A refusal stands for this conversation until the next pass. Never reuse
//! a partial list, or use a pre-claim answer to authorize a launch.
use super::*;
use std::collections::VecDeque;

// The rollout stamp belongs to this exact history walk. A projection
// rechecks it without replacing the answers used for the safety checks.
pub(super) struct Observed {
    pub(super) db: Connection,
    pub(super) walk: Option<projections::witness::Walk>,
}

pub(super) type Snapshot = Arc<Mutex<Observed>>;

#[derive(Default)]
pub(super) struct Look {
    answers: VecDeque<(usize, String, Snapshot)>,
    refused: BTreeSet<String>,
    // This alone survives a look. Never retain the failed answer or its text.
    retries: [indexmap::IndexMap<String, Retry>; DB_KINDS.len()],
}

struct Retry {
    at: f64,
    seconds: f64,
    pages: Option<&'static str>,
}

impl Retry {
    fn reason(&self) -> Error {
        if let Some(reason) = self.pages {
            Error::source(reason)
        } else {
            Error::unavailable()
        }
    }
}

impl Look {
    pub(super) fn begin(&mut self) {
        self.answers.clear();
        self.refused.clear();
    }

    pub(super) fn repaired(&mut self, slot: usize) {
        self.retries[slot].clear();
        self.answers.retain(|(kind, _, _)| *kind != slot);
    }

    pub(super) fn read(
        &mut self,
        slot: usize,
        id: &str,
        now: f64,
        load: impl FnOnce() -> Result<Observed>,
    ) -> Result<Snapshot> {
        let retries = &mut self.retries[slot];
        if self.refused.len() >= 1024 || self.refused.contains(id) {
            return Err(retries
                .get(id)
                .map_or_else(Error::unavailable, Retry::reason));
        }
        if let Some((_, _, db)) = self
            .answers
            .iter()
            .find(|(kind, thread, _)| *kind == slot && thread == id)
        {
            return Ok(db.clone());
        }
        let history = DB_KINDS[slot].name == "history";
        if let Some(wait) = retries.get(id)
            && (0.0..wait.seconds).contains(&(now - wait.at))
        {
            return Err(wait.reason());
        }
        let result = load();
        if matches!(result, Err(Error::Adapter("deferred"))) {
            return Err(Error::unavailable());
        }
        let previous = retries.shift_remove(id);
        let db = result.map_err(|error| {
            self.refused.insert(id.to_owned());
            let pages = matches!(error, Error::Adapter("page_budget"));
            if !history && !pages {
                return error;
            }
            // A complete walk can exceed the page or time allowance indefinitely.
            // Allow one ordinary retry on a transient failure, then back off.
            let seconds = previous
                .filter(|r| now >= r.at)
                .map_or(if pages { 120.0 } else { 60.0 }, |r| {
                    (2.0 * r.seconds).min(900.0)
                });
            let wait = Retry {
                at: now,
                seconds,
                pages: pages.then_some(if history {
                    "history_page_budget"
                } else {
                    "queue_page_budget"
                }),
            };
            let reason = wait.reason();
            if retries.len() >= 1024 {
                retries.shift_remove_index(0);
            }
            retries.insert(id.to_owned(), wait);
            reason
        })?;
        let snapshot = Arc::new(Mutex::new(db));
        if self.answers.len() >= 16 {
            self.answers.pop_front();
        }
        self.answers
            .push_back((slot, id.to_owned(), snapshot.clone()));
        Ok(snapshot)
    }
}

impl LocalSource {
    pub fn page_limit(&self, thread: &str) -> Option<&'static str> {
        let memory = self.fallback.as_ref().filter(|_| crate::documented::on())?;
        let held = memory.look.lock().ok()?;
        held.retries.iter().find_map(|r| r.get(thread)?.pages)
    }

    pub fn discard_snapshot(&self, thread: &str) {
        if let Some(memory) = &self.fallback {
            memory
                .look
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .answers
                .retain(|(_, id, _)| id != thread);
        }
    }
}
