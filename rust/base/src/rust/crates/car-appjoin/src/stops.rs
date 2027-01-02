//! The scan: which conversations stopped, what is passed over and why, and what kind of conversation each is.

use crate::join::{Join, UNREAD};
use crate::memory::Stop;
use crate::rows::{failed, moment, or_null, recoverable, row};
use car_machine::app::error::{Answer, Coverage, Found};
use car_machine::app::evidence::{Failure, Listing, Look, PassedOver, Reset, Seen};
use car_machine::app::ids::{CategoryId, KindId, Time};
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use std::collections::{BTreeMap, BTreeSet};

/// What the last scan passed over, for the engine's question right after it.
pub(crate) struct Passed {
    since: f64,
    rows: Vec<Map>,
    seen: usize,
}

/// The engine's reasons for passing a stop over. Any other reason of a part is told as the last of them.
const REASONS: [&str; 5] = [
    "before_window",
    "newer_turn",
    "other_kind",
    "continued_elsewhere",
    "not_recovered_kind",
];
const UNKNOWN_CONVERSATION: &str = "unknown_conversation";

impl Join {
    /// `latest_failures(since)`. A stop in a conversation whose kind is not known is told as passed over, never taken up.
    pub(crate) fn failures(&self, since: f64, needs_you: &[&str]) -> Py<Vec<Map>> {
        let from = Time::new(since.max(0.0)).ok_or(UNREAD)?;
        let found: Found<Seen> = self.read(|reader| reader.scan(&self.scope, from))?;
        let mut unread = Vec::new();
        if let Coverage::Partial(why) = found.coverage {
            if found.items.is_empty() {
                return Err(UNREAD);
            }
            unread.push((String::new(), why.as_str()));
        }
        let mut times: BTreeMap<String, u32> = BTreeMap::new();
        for one in &found.items {
            let count = times
                .entry(one.conversation.id().as_str().to_owned())
                .or_default();
            *count = count.saturating_add(1);
        }
        let (mut rows, mut passed, mut seen) = (Vec::new(), Vec::new(), 0_usize);
        for one in &found.items {
            let thread = one.conversation.id().as_str();
            if *one.conversation.scope() != self.scope || times.get(thread) != Some(&1) {
                unread.push((thread.to_owned(), "answered_something_else"));
                continue;
            }
            self.learn(thread, &one.kind);
            match &one.look {
                Look::Running(_) => {}
                Look::Unread(fault) => unread.push((thread.to_owned(), fault.reason.as_str())),
                Look::PassedOver(why) => {
                    seen = seen.saturating_add(1);
                    passed.push(passed_row(thread, why));
                }
                Look::Failure(failure)
                    if failure.occurrence.conversation() == &one.conversation =>
                {
                    seen = seen.saturating_add(1);
                    let taken = self.taken_up(failure, &one.kind, since, needs_you);
                    let rule = self.spec.failures.iter();
                    let least = rule
                        .filter(|rule| rule.category == failure.category)
                        .map(|rule| crate::memory::seconds(rule.minimum))
                        .max()
                        .unwrap_or(0);
                    let mut stop = Stop::of(failure, least);
                    stop.step = self.rules.reusable_steps;
                    if stop.step && stop.stopped_at.why_unknown().is_some() {
                        unread.push((thread.to_owned(), "completion_unknown"));
                        continue;
                    }
                    match taken {
                        None => {
                            rows.push(failed(thread, &stop)?);
                            self.memory.borrow_mut().seen(thread, stop);
                        }
                        Some(reason) => passed.push(row(vec![
                            ("thread_id", Value::from(thread)),
                            ("turn_id", Value::from(stop.anchor.event.as_str())),
                            ("reason", Value::from(reason)),
                            ("kind", Value::Null),
                            ("category", Value::from(stop.category.as_str())),
                            ("completed_at", Value::Float(stop.identity_at)),
                        ])),
                    }
                }
                Look::Failure(_) => unread.push((thread.to_owned(), "answered_something_else")),
            }
        }
        let mut memory = self.memory.borrow_mut();
        memory.finish_scan();
        memory.unread = unread;
        memory.passed = Some(Passed {
            since,
            rows: passed,
            seen,
        });
        Ok(rows)
    }

    /// A diagnostic scan must neither replace the detection scan nor remember a stop for sending.
    pub(crate) fn health_failures(&self, since: f64) -> Py<Vec<Map>> {
        let from = Time::new(since.max(0.0)).ok_or(UNREAD)?;
        let found: Found<Seen> = self.read(|reader| reader.scan(&self.scope, from))?;
        if found.items.is_empty() && matches!(found.coverage, Coverage::Partial(_)) {
            return Err(UNREAD);
        }
        let mut unique = BTreeMap::new();
        for one in &found.items {
            unique
                .entry(one.conversation.id().as_str())
                .and_modify(|v| *v = None)
                .or_insert(Some(one));
        }
        let mut rows = Vec::new();
        for one in unique.into_values().flatten() {
            let Look::Failure(failure) = &one.look else {
                continue;
            };
            let Some(code) = &failure.code else { continue };
            // A code beside a category that says what happened is no error this version does not know.
            if failure.category.as_str() != "unknown"
                || *one.conversation.scope() != self.scope
                || failure.occurrence.conversation() != &one.conversation
                || self.taken_up(failure, &one.kind, since, &[]) != Some("not_recovered_kind")
            {
                continue;
            }
            let at = match failure.occurrence.stopped_at() {
                Answer::Known(at) => at.seconds(),
                Answer::Unknown(_) if self.rules.reusable_steps => continue,
                Answer::Unknown(_) => failure.occurrence.identity_at().seconds(),
            };
            rows.push(row(vec![
                ("native_code", Value::from(code.as_str())),
                ("completed_at", Value::Float(at)),
            ]));
        }
        Ok(rows)
    }

    /// Why this stop is not taken up, or `None` where it is.
    fn taken_up(
        &self,
        failure: &Failure,
        kind: &Answer<KindId>,
        since: f64,
        needs_you: &[&str],
    ) -> Option<&'static str> {
        // Where it is not said when the work stopped, the older of its two times decides: old work is never new.
        let at = match failure.occurrence.stopped_at() {
            Answer::Known(at) => at.seconds(),
            Answer::Unknown(_) => failure.occurrence.identity_at().seconds(),
        };
        let wanted = recoverable(self.spec, &failure.category)
            || needs_you.contains(&failure.category.as_str());
        match self.watches(kind) {
            _ if at < since => Some("before_window"),
            Answer::Unknown(_) => Some(UNKNOWN_CONVERSATION),
            Answer::Known(false) => Some("other_kind"),
            Answer::Known(true) if !wanted => Some("not_recovered_kind"),
            Answer::Known(true) => None,
        }
    }

    /// `passed_over(since, ...)`: what the scan for the same moment passed over. The engine asks right after it.
    pub(crate) fn passed(&self, since: f64) -> Py<Map> {
        let memory = self.memory.borrow();
        let passed = memory.passed.as_ref().filter(|one| one.since == since);
        let passed = passed.ok_or(UNREAD)?;
        let rows = passed.rows.iter().cloned().map(Value::Object).collect();
        let seen = i64::try_from(passed.seen).map_err(|_| UNREAD)?;
        Ok(row(vec![
            ("passed", Value::Array(rows)),
            ("seen", Value::from(seen)),
        ]))
    }

    /// `reset_hint(thread, turn)`. A time that only bounds the reset, or that a part doubts, is told as uncertain.
    pub(crate) fn hint(&self, thread: &str, turn: &str) -> Py<Map> {
        let memory = self.memory.borrow();
        let stop = memory.event(thread, turn).ok_or(UNREAD)?;
        let (at, sure) = match &stop.reset {
            Answer::Known(reset) => (moment(reset), matches!(reset, Reset::At(_))),
            Answer::Unknown(_) => (None, false),
        };
        let window = match &stop.window {
            Answer::Known(window) => window.as_str(),
            Answer::Unknown(_) => "unknown",
        };
        Ok(row(vec![
            ("reset_at", or_null(at)),
            ("limit_type", Value::from(window)),
            ("uncertain", Value::Bool(stop.uncertain || !sure)),
        ]))
    }

    fn learn(&self, thread: &str, kind: &Answer<KindId>) {
        let kinds = &mut self.memory.borrow_mut().kinds;
        kinds.insert(thread.to_owned(), kind.clone());
    }

    fn listed(&self, thread: &str) -> Py<Listing> {
        let conversation = self.conversation(thread)?;
        let list: Found<Listing> = self.read(|reader| reader.list(&self.scope))?;
        match list.only(|one| one.conversation == conversation) {
            Answer::Known(one) => one.cloned().ok_or(UNREAD),
            Answer::Unknown(_) => Err(UNREAD),
        }
    }

    /// A record may outlive both the scan and the permission that admitted it.
    pub(crate) fn permitted(&self, thread: &str) -> Py<bool> {
        if let Some(kind) = self.memory.borrow().kinds.get(thread)
            && !self.watches(kind).holds(|yes| *yes)
        {
            return Ok(false);
        }
        let listing = self.listed(thread)?;
        Ok(listing.eligible.holds(|yes| *yes) && self.watches(&listing.kind).holds(|yes| *yes))
    }

    /// `taken(thread, kinds, widened)`: whether a conversation of this kind is one of those now watched.
    pub(crate) fn takes(
        &self,
        thread: &str,
        kinds: &BTreeSet<String>,
        widened: &BTreeSet<String>,
    ) -> Py<bool> {
        let known = self.memory.borrow().kinds.get(thread).cloned();
        let kind = match known {
            Some(kind) => kind,
            None => {
                let kind = self.listed(thread)?.kind;
                self.learn(thread, &kind);
                kind
            }
        };
        let chosen = kinds.union(widened).cloned().collect();
        match self.watches_with(&kind, &chosen) {
            Answer::Known(yes) => Ok(yes),
            Answer::Unknown(_) => Err(UNREAD),
        }
    }

    pub(crate) fn project(&self, thread: &str) -> Py<Option<String>> {
        let listed = self.listed(thread)?;
        let key = listed.project.ok_or(UNREAD)?;
        Ok(Some(key.as_str().to_owned()))
    }

    /// `stalled_turns(since, quiet, now)`: turns that say they run and moved last at least `quiet` seconds ago. One
    /// that does not say when it moved is no stalled turn: nobody could tell for how long.
    pub(crate) fn stalled(&self, since: f64, quiet: f64, now: f64) -> Py<Vec<Map>> {
        let from = Time::new(since.max(0.0)).ok_or(UNREAD)?;
        let found: Found<Seen> = self.read(|reader| reader.scan(&self.scope, from))?;
        let mut rows = Vec::new();
        for one in &found.items {
            let Look::Running(running) = &one.look else {
                continue;
            };
            let Answer::Known(moved) = running.moved_at else {
                continue;
            };
            let watched = self.watches(&one.kind).holds(|yes| *yes);
            let still = moved.seconds() >= since && now - moved.seconds() >= quiet;
            if watched && still && *one.conversation.scope() == self.scope {
                rows.push(row(vec![
                    ("thread_id", Value::from(one.conversation.id().as_str())),
                    ("turn_id", Value::from(running.turn.as_str())),
                    ("moved_at", Value::Float(moved.seconds())),
                ]));
            }
        }
        if rows.is_empty() && found.coverage != Coverage::Whole {
            return Err(UNREAD);
        }
        Ok(rows)
    }
}

fn passed_row(thread: &str, why: &PassedOver) -> Map {
    let reason = REASONS
        .into_iter()
        .chain(car_machine::domain::skips::extra())
        .find(|reason| *reason == why.reason.as_str())
        .unwrap_or(UNKNOWN_CONVERSATION);
    let event = match &why.event {
        Answer::Known(event) => Value::from(event.as_str()),
        Answer::Unknown(_) => Value::Null,
    };
    let category = match &why.category {
        Answer::Known(category) => Value::from(CategoryId::as_str(category)),
        Answer::Unknown(_) => Value::Null,
    };
    let at = match why.at {
        Answer::Known(at) => Value::Float(at.seconds()),
        Answer::Unknown(_) => Value::Null,
    };
    row(vec![
        ("thread_id", Value::from(thread)),
        ("turn_id", event),
        ("reason", Value::from(reason)),
        ("kind", Value::Null),
        ("category", category),
        ("completed_at", at),
    ])
}

#[cfg(test)]
#[test]
fn product_boundary_named_skips_only() {
    use car_machine::app::error::Reason;
    let names = include!("../../car-brand/src/product.in");
    let words = names
        .entries()
        .find(|(k, _)| *k == "extra_skips")
        .map_or("", |(_, v)| v);
    for word in words
        .split_ascii_whitespace()
        .chain(["newer_turn", "not_named"])
    {
        let row = passed_row(
            "thread",
            &PassedOver {
                reason: Reason::new(word),
                event: Answer::Unknown(Reason::EMPTY),
                at: Answer::Unknown(Reason::EMPTY),
                category: Answer::Unknown(Reason::EMPTY),
            },
        );
        let expected = if word == "not_named" {
            UNKNOWN_CONVERSATION
        } else {
            word
        };
        assert_eq!(row.get("reason"), Some(&Value::from(expected)));
    }
}
