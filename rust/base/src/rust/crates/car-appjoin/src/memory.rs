//! What is known of the stops this engine has seen or its store has on record: enough to ask the app about each again.
//!
//! A scan tells everything of a stop. A record tells its names, its place and its time, which is what is left after a
//! restart. Nothing here is evidence that a stop still stands: every question goes to the app.

use crate::rows::text;
use car_machine::app::error::{Answer, Reason};
use car_machine::app::evidence::{Anchor, Failure, Reset};
use car_machine::app::ids::{EventId, KindId, PoolId, ProductId, Sequence, Time, TurnId, WindowId};
use car_machine::json::{Map, Value};
use std::collections::HashMap;

/// Stops kept of one conversation, and conversations kept. What is forgotten is told again by the next look at the store.
const STOPS: usize = 16;
const THREADS: usize = 4096;

const RECORD_ONLY: &str = "known_from_the_record_alone";

#[derive(Clone, Debug)]
pub(crate) struct Stop {
    pub anchor: Anchor,
    /// The time that names it, as the store has it.
    pub identity_at: f64,
    pub category: String,
    pub stopped_at: Answer<Time>,
    pub started_at: Answer<Time>,
    pub initiated_by: Answer<TurnId>,
    pub retry_after: Option<i64>,
    pub reset: Answer<Reset>,
    pub window: Answer<WindowId>,
    pub pool: Answer<PoolId>,
    /// The pool the conversation spends, which need not be the one that ran out.
    pub spends: Answer<PoolId>,
    pub progress: Answer<bool>,
    pub uncertain: bool,
    /// The proofs a continuation of it was sent with, or will be.
    pub proofs: Vec<String>,
}

impl Stop {
    /// `least`: the first wait the product's table asks for.
    pub fn of(failure: &Failure, least: u64) -> Self {
        let occurrence = &failure.occurrence;
        let wait = failure
            .retry_after
            .map_or(0, |wait| wait.as_secs())
            .max(least);
        Self {
            anchor: occurrence.anchor(),
            identity_at: occurrence.identity_at().seconds(),
            category: failure.category.as_str().to_owned(),
            stopped_at: *occurrence.stopped_at(),
            started_at: failure.started_at,
            initiated_by: occurrence.initiated_by().clone(),
            retry_after: i64::try_from(wait).ok().filter(|wait| *wait > 0),
            reset: failure.reset,
            window: failure.window.clone(),
            pool: failure.blocked_pool.clone(),
            spends: failure.conversation_pool.clone(),
            progress: failure.progress,
            uncertain: failure.uncertain,
            proofs: Vec::new(),
        }
    }

    fn recorded(product: ProductId, row: &Map) -> Option<(String, Self)> {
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
        let stop = Self {
            anchor: Anchor {
                event: EventId::read(product, text(row, "turn_id")?)?,
                index: Sequence::new(place)?,
            },
            identity_at: Time::new(named)?.seconds(),
            category: text(row, "category")?.to_owned(),
            stopped_at: Answer::Unknown(unknown),
            started_at: Answer::Unknown(unknown),
            initiated_by: Answer::Unknown(unknown),
            retry_after: None,
            reset: Answer::Unknown(unknown),
            window: Answer::Unknown(unknown),
            pool: Answer::Unknown(unknown),
            spends: Answer::Unknown(unknown),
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
    pub fn recorded(&mut self, product: ProductId, row: &Map) {
        if let Some((thread, stop)) = Stop::recorded(product, row) {
            self.keep(&thread, stop, false);
        }
    }

    fn keep(&mut self, thread: &str, mut stop: Stop, whole: bool) {
        if self.stops.len() >= THREADS && !self.stops.contains_key(thread) {
            self.stops.clear();
            self.kinds.clear();
        }
        let kept = self.stops.entry(thread.to_owned()).or_default();
        if let Some(known) = kept.iter_mut().find(|known| known.anchor == stop.anchor) {
            for proof in std::mem::take(&mut stop.proofs) {
                if !known.proofs.contains(&proof) {
                    known.proofs.push(proof);
                }
            }
            if whole {
                stop.proofs = std::mem::take(&mut known.proofs);
                *known = stop;
            }
            return;
        }
        kept.push(stop);
        kept.sort_by(|one, two| {
            let place = |stop: &Stop| stop.anchor.index.get();
            one.identity_at
                .total_cmp(&two.identity_at)
                .then(place(one).cmp(&place(two)))
        });
        let extra = kept.len().saturating_sub(STOPS);
        kept.drain(..extra);
    }

    pub fn newest(&self, thread: &str) -> Option<&Stop> {
        self.stops.get(thread)?.last()
    }

    pub fn event(&self, thread: &str, event: &str) -> Option<&Stop> {
        let mut stops = self.stops.get(thread)?.iter();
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
