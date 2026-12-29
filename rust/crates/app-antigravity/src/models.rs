//! Evidence for a single explicit model. The ordinary route needs none of it.
use crate::delivery::{Transcript, TurnType, find_markers, is_marker};
use crate::errors::Pool;
use crate::quota::{QuotaReason, Reading, Window};
use std::collections::BTreeMap;

pub fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

/// A name seen in prose is too weak for a command line.
pub fn prefix(id: &str) -> Pool {
    if !valid_id(id) {
        return Pool::Unknown;
    }
    let lower = id.to_ascii_lowercase();
    if lower.starts_with("gemini-") {
        Pool::Gemini
    } else if lower.starts_with("claude-") || lower.starts_with("gpt-") {
        Pool::ClaudeGpt
    } else {
        Pool::Unknown
    }
}

pub fn other(pool: Pool) -> Option<Pool> {
    match pool {
        Pool::Gemini => Some(Pool::ClaudeGpt),
        Pool::ClaudeGpt => Some(Pool::Gemini),
        Pool::Unknown => None,
    }
}

/// The name is for display. Only the exact id can be chosen.
pub fn parse_models(raw: &[u8]) -> Option<BTreeMap<String, String>> {
    if raw.len() > 256 * 1024 {
        return None;
    }
    let mut models = BTreeMap::new();
    for line in std::str::from_utf8(raw).ok()?.lines() {
        let (id, label) = line.split_once('\t').unwrap_or((line, ""));
        let id = id.trim();
        if prefix(id) != Pool::Unknown {
            let name: String = label
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(80)
                .collect();
            models
                .entry(id.to_owned())
                .or_insert_with(|| if name.is_empty() { id.to_owned() } else { name });
        }
    }
    (!models.is_empty()).then_some(models)
}

/// Require an actual fraction even when a missing reset may mean a full idle window.
pub fn pool_room(reading: &Reading, minimum: u8) -> Option<bool> {
    if !(1..=100).contains(&minimum) || reading.reason != QuotaReason::LiveReading {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut enough = reading.available?;
    for bucket in reading.buckets.iter().filter(|b| !b.disabled) {
        let left = bucket.remaining?;
        if !seen.insert(bucket.window?) || !bucket.fraction || !(0.0..=1.0).contains(&left) {
            return None;
        }
        enough &= left >= f64::from(minimum) / 100.0;
    }
    (seen.contains(&Window::FiveHours) && seen.contains(&Window::Weekly)).then_some(enough)
}

/// Never inherit the previous planner's model. A marker elsewhere cannot verify this switch.
pub fn answer_model<'a>(parsed: &'a Transcript, marker: &str) -> Option<&'a str> {
    if !parsed.complete || !is_marker(marker) || parsed.users.iter().any(|u| !u.content_complete) {
        return None;
    }
    let mut inside = false;
    let mut ended = false;
    let mut last = None;
    for turn in &parsed.turns {
        turn.step_index?;
        match turn.kind {
            TurnType::UserInput => {
                ended |= inside;
                inside = turn.markers.iter().any(|m| m == marker);
                if inside && (ended || turn.markers.len() != 1) {
                    return None;
                }
            }
            TurnType::PlannerResponse if inside => last = turn.model.as_deref(),
            _ => (),
        }
    }
    last
}

/// The relay still rejects a leading dash. Insert the space before the payload is checked.
pub fn carried(words: &str, marker: &str) -> Option<String> {
    if words.len() > 4 * crate::relay::MAX_TEXT
        || !is_marker(marker)
        || words.trim().is_empty()
        || words.contains('\0')
        || !find_markers(words)?.is_empty()
    {
        return None;
    }
    let space = if words.starts_with('-') { " " } else { "" };
    let text = format!("{space}{words}\n\n{marker}");
    (text.chars().count() <= crate::relay::MAX_TEXT).then_some(text)
}

/// Only the app knows how to map an id to a pool. A stale or unrecognized
/// listing cannot authorize a return any more than it can a switch.
pub struct Offer<'a> {
    pub current: &'a str,
    pub blocked: Pool,
    pub listing: &'a BTreeMap<String, String>,
    pub listed_at: f64,
    pub read_at: f64,
    pub stopped_at: f64,
    pub now: f64,
    pub target: &'a Reading,
    pub minimum: u8,
    pub route_support: Option<bool>,
}

/// A verified prior change from the same conversation, home and account.
/// The engine owns this association and clears it on a manual edit.
pub struct Previous<'a> {
    pub original: &'a str,
    pub replacement: &'a str,
}

impl Offer<'_> {
    /// A user pick is specific to the direction. Only a due return may omit it.
    /// The caller also needs the shared usage and paid-use check at claim and launch.
    pub fn accepts(&self, proposed: &str, pick: Option<&str>, back: Option<Previous<'_>>) -> bool {
        let Some(to) = other(self.blocked) else {
            return false;
        };
        let authorized = match back {
            Some(previous) => previous.replacement == self.current && previous.original == proposed,
            None => pick == Some(proposed),
        };
        authorized
            && self.route_support == Some(true)
            && prefix(self.current) == self.blocked
            && prefix(proposed) == to
            && self.target.pool() == to
            && self.listing.contains_key(proposed)
            && self.stopped_at > 0.0
            && self.read_at >= self.stopped_at
            && (0.0..=300.0).contains(&(self.now - self.read_at))
            && self.listed_at > 0.0
            && (0.0..=600.0).contains(&(self.now - self.listed_at))
            && (1..=95).contains(&self.minimum)
            && pool_room(self.target, self.minimum) == Some(true)
    }
}
