//! What is known of the stops this engine has seen or its store has on record: enough to ask the app about each again.
//!
//! A scan tells everything of a stop. A record tells its names, its place and its time, which is what is left after a
//! restart. Nothing here is evidence that a stop still stands: every question goes to the app.

use crate::rows::text;
use car_machine::app::error::{Answer, Reason};
use car_machine::app::evidence::{Anchor, Failure, Reset};
use car_machine::app::ids::{EventId, KindId, PoolId, ProductId, Sequence, Time, TurnId, WindowId};
use car_machine::json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// Stops kept of one conversation, and conversations kept. What is forgotten is told again by the next look at the store.
const STOPS: usize = 16;
const THREADS: usize = 4096;

const RECORD_ONLY: &str = "known_from_the_record_alone";

#[derive(Clone, Debug)]
pub(crate) struct Stop {
    pub anchor: Anchor,
    pub step: bool,
    pub detected_at: Option<Time>,
    pub record: Option<(String, String)>,
    /// Restored from a fresh check for a reusable step.
    pub identity_at: f64,
    pub category: String,
    pub stopped_at: Answer<Time>,
    pub started_at: Answer<Time>,
    pub initiated_by: Answer<TurnId>,
    pub retry_after: Option<i64>,
    pub reset: Answer<Reset>,
    pub window: Answer<WindowId>,
    pub pool: Answer<PoolId>,
    /// Some when the product stores the original blocked pool. A later scan
    /// cannot transfer that reset to a different pool.
    pub saved_pool: Option<Answer<PoolId>>,
    /// The pool the conversation spends, which need not be the one that ran out.
    pub spends: Answer<PoolId>,
    pub progress: Answer<bool>,
    pub uncertain: bool,
    /// The proofs a continuation of it was sent with, or will be.
    pub proofs: Vec<String>,
}

/// A fractional second is still part of the minimum wait.
pub(crate) fn seconds(wait: std::time::Duration) -> u64 {
    wait.as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() != 0))
}

impl Stop {
    /// `least`: the first wait the product's table asks for.
    pub fn of(failure: &Failure, least: u64) -> Self {
        let occurrence = &failure.occurrence;
        let wait = failure.retry_after.map_or(0, seconds).max(least);
        Self {
            anchor: occurrence.anchor(),
            step: false,
            detected_at: None,
            record: None,
            identity_at: occurrence.identity_at().seconds(),
            category: failure.category.as_str().to_owned(),
            stopped_at: *occurrence.stopped_at(),
            started_at: failure.started_at,
            initiated_by: occurrence.initiated_by().clone(),
            retry_after: (wait > 0).then(|| i64::try_from(wait).unwrap_or(i64::MAX)),
            reset: failure.reset,
            window: failure.window.clone(),
            pool: failure.blocked_pool.clone(),
            saved_pool: None,
            spends: failure.conversation_pool.clone(),
            progress: failure.progress,
            uncertain: failure.uncertain,
            proofs: Vec::new(),
        }
    }

    fn recorded(product: ProductId, row: &Map, step: bool) -> Option<(String, Self)> {
        let unknown = Reason::new(RECORD_ONLY);
        let place = match row.get("ordinal")? {
            Value::Int(place) => place.as_i64()?,
            _ => return None,
        };
        let named = match row.get("completed_at")? {
            Value::Float(at) => *at,
            Value::Int(at) => at.as_i64()? as f64,
            _ => return None,
        };
        let proofs = ["marker", "recovery_client_id"]
            .iter()
            .filter_map(|name| text(row, name))
            .map(str::to_owned)
            .collect();
        let pool = |field| {
            let saved = text(row, field).filter(|name| *name != "unknown");
            Answer::of(saved.and_then(PoolId::read), RECORD_ONLY)
        };
        let stop = Self {
            anchor: Anchor {
                event: EventId::read(product, text(row, "turn_id")?)?,
                index: Sequence::new(place)?,
            },
            step,
            record: if step {
                Some((
                    text(row, "interruption_id")?.to_owned(),
                    text(row, "home_key").unwrap_or_default().to_owned(),
                ))
            } else {
                None
            },
            detected_at: match row.get("detected_at") {
                Some(Value::Float(at)) => Time::new(*at),
                Some(Value::Int(at)) => at.as_i64().and_then(|n| Time::new(n as f64)),
                _ => None,
            },
            identity_at: Time::new(named)?.seconds(),
            category: text(row, "category")?.to_owned(),
            stopped_at: if step {
                Answer::Known(Time::new(named)?)
            } else {
                Answer::Unknown(unknown)
            },
            started_at: Answer::Unknown(unknown),
            initiated_by: Answer::Unknown(unknown),
            retry_after: None,
            reset: Answer::Unknown(unknown),
            window: Answer::Unknown(unknown),
            pool: pool("blocked_pool"),
            saved_pool: row
                .contains_key("blocked_pool")
                .then(|| pool("blocked_pool")),
            spends: pool("conversation_pool"),
            progress: Answer::Unknown(unknown),
            uncertain: true,
            proofs,
        };
        Some((text(row, "thread_id")?.to_owned(), stop))
    }
}

#[derive(Default)]
pub(crate) struct Memory {
    stops: HashMap<String, Vec<Stop>>,
    active: HashSet<String>,
    pub kinds: HashMap<String, Answer<KindId>>,
    pub unread: Vec<(String, &'static str)>,
    pub passed: Option<crate::stops::Passed>,
}

impl Memory {
    /// Add what a scan saw. It knows more than a record does, and only the proofs are the record's.
    pub fn seen(&mut self, thread: &str, stop: Stop) {
        self.keep(thread, stop, true);
    }

    /// Add what the store has. It never replaces what a scan told.
    pub fn recorded(&mut self, product: ProductId, row: &Map, step: bool) {
        if let Some((thread, stop)) = Stop::recorded(product, row, step) {
            self.keep(&thread, stop, false);
        }
    }

    // Evict between batches only. Both stored waits and every failure returned
    // to collection still need their anchors, even when one batch exceeds the cache.
    pub fn finish_scan(&mut self) {
        if self.stops.len() > THREADS || self.kinds.len() > THREADS {
            self.stops.retain(|thread, _| self.active.contains(thread));
            self.kinds.retain(|thread, _| self.active.contains(thread));
        }
        self.active.clear();
    }

    fn keep(&mut self, thread: &str, mut stop: Stop, whole: bool) {
        self.active.insert(thread.to_owned());
        let kept = self.stops.entry(thread.to_owned()).or_default();
        if let Some(known) = kept.iter_mut().find(|known| known.same(thread, &stop)) {
            for proof in std::mem::take(&mut stop.proofs) {
                if !known.proofs.contains(&proof) {
                    known.proofs.push(proof);
                }
            }
            if !whole {
                known.detected_at = stop.detected_at;
                if stop.saved_pool.is_some() {
                    known.saved_pool = stop.saved_pool.take();
                }
            }
            if known.record.is_none() {
                known.record = stop.record.take();
            }
            if whole {
                stop.detected_at = known.detected_at;
                stop.saved_pool = known.saved_pool.take();
                stop.record = known.record.take();
                stop.proofs = std::mem::take(&mut known.proofs);
                *known = stop;
            }
            return;
        }
        kept.push(stop);
        // The app orders its history. A wall clock can go backwards between turns.
        kept.sort_by_key(|one| one.anchor.index.get());
        let extra = kept.len().saturating_sub(STOPS);
        kept.drain(..extra);
    }

    pub fn step(&self, thread: &str, stop: &Stop, identity: f64) -> Option<Stop> {
        self.stops
            .get(thread)?
            .iter()
            .rev()
            .find(|one| one.anchor == stop.anchor && one.matches(thread, identity))
            .cloned()
    }

    pub fn newest(&self, thread: &str) -> Option<&Stop> {
        self.stops.get(thread)?.last()
    }

    pub fn event(&self, thread: &str, event: &str) -> Option<&Stop> {
        let mut stops = self.stops.get(thread)?.iter().rev();
        stops.find(|stop| stop.anchor.event.as_str() == event)
    }

    /// The last stop known before this one.
    pub fn before(&self, thread: &str, stop: &Stop) -> Option<&Stop> {
        let stops = self.stops.get(thread)?;
        let at = stops.iter().position(|one| one.anchor == stop.anchor)?;
        stops.get(at.checked_sub(1)?)
    }

    /// The stop whose continuation carries this proof.
    pub fn proved(&self, thread: &str, proof: &str) -> Option<&Stop> {
        let mut stops = self.stops.get(thread)?.iter().rev();
        stops.find(|stop| stop.proofs.iter().any(|one| one == proof))
    }
}
