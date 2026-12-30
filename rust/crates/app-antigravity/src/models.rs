//! Evidence for a single explicit model. The ordinary route needs none of it.
use crate::cli::gate::READING_SECONDS;
use crate::delivery::{Transcript, TurnType, find_markers, is_marker};
use crate::errors::{Category, Pool, pool_for_model};
use crate::quota::{Pools, QuotaReason, Reading, Window};
use crate::text;
use std::collections::BTreeMap;

/// Switch direction for a stop in a quota pool (`models.direction_for_pool`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Direction {
    pub wording: &'static str,
    pub target: Pool,
}

/// Return the wording key and complementary pool for a stop in `from_pool`, or `None`.
pub fn direction_for_pool(from_pool: Pool) -> Option<Direction> {
    match from_pool {
        Pool::Gemini => Some(Direction {
            wording: "pool_switch_to_claude",
            target: Pool::ClaudeGpt,
        }),
        Pool::ClaudeGpt => Some(Direction {
            wording: "pool_switch_to_gemini",
            target: Pool::Gemini,
        }),
        Pool::Unknown => None,
    }
}

/// Closed stand-aside code when a live quota reading cannot authorize a target pool (`models.reading_problem`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingProblem {
    ReadingUnavailable,
    ReadingBeforeStop,
    BothPoolsSpent,
    BelowThreshold,
    ReadingPending,
}
impl ReadingProblem {
    /// Exact reference word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadingUnavailable => "reading_unavailable",
            Self::ReadingBeforeStop => "reading_before_stop",
            Self::BothPoolsSpent => "both_pools_spent",
            Self::BelowThreshold => "below_threshold",
            Self::ReadingPending => "agy_reading_pending",
        }
    }
}

/// Return a closed stand-aside code when `reading` cannot authorize `target_pool`, or `None` if ready
/// (`models.reading_problem`).
pub fn reading_problem(
    reading: Option<&Pools>,
    reading_at: Option<f64>,
    stop_at: Option<f64>,
    target_pool: Pool,
    min_percent: u8,
    now: f64,
) -> Option<ReadingProblem> {
    let entry = reading.and_then(|all| all.get(target_pool));
    let (Some(_), Some(read_at)) = (reading, reading_at.filter(|t| t.is_finite())) else {
        if entry.is_some_and(|e| e.reason == QuotaReason::AgyReadingPending) {
            return Some(ReadingProblem::ReadingPending);
        }
        return Some(ReadingProblem::ReadingUnavailable);
    };
    if !now.is_finite() || now - read_at > READING_SECONDS || now < read_at - 1.0 {
        return Some(ReadingProblem::ReadingUnavailable);
    }
    if let Some(at) = stop_at {
        if !at.is_finite() {
            return Some(ReadingProblem::ReadingUnavailable);
        }
        if read_at < at {
            return Some(ReadingProblem::ReadingBeforeStop);
        }
    }
    let Some(entry) = entry else {
        return Some(ReadingProblem::ReadingUnavailable);
    };
    if pool_room(entry, min_percent) == Some(true) {
        return None;
    }
    match entry.available {
        Some(false) => Some(ReadingProblem::BothPoolsSpent),
        Some(true) => Some(ReadingProblem::BelowThreshold),
        None if entry.reason == QuotaReason::AgyReadingPending => {
            Some(ReadingProblem::ReadingPending)
        }
        None => Some(ReadingProblem::ReadingUnavailable),
    }
}

/// One waiting record inspected by [`earlier_reset_for`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitingStop {
    pub category: Option<Category>,
    pub blocked_pool: Pool,
}

/// Return the earliest target-pool reset time for waiting usage-limit records when both pools are spent
/// (`models.earlier_reset_for`).
pub fn earlier_reset_for(
    waiting: &[WaitingStop],
    reading: Option<&Pools>,
    now: f64,
    wordings: &BTreeMap<String, String>,
) -> Option<f64> {
    if !now.is_finite() || wordings.is_empty() {
        return None;
    }
    let reading = reading?;
    let mut earliest: Option<f64> = None;
    for row in waiting {
        if row.category != Some(Category::UsageLimit) {
            continue;
        }
        let Some(dir) = direction_for_pool(row.blocked_pool) else {
            continue;
        };
        let picked = wordings.get(dir.wording).map(|raw| text::strip(raw));
        if picked.is_none_or(str::is_empty) {
            continue;
        }
        let Some(entry) = reading.get(dir.target) else {
            continue;
        };
        if entry.available == Some(false)
            && let Some(reset_at) = entry.reset_at
            && reset_at.is_finite()
            && reset_at > now
        {
            earliest = Some(earliest.map_or(reset_at, |best| best.min(reset_at)));
        }
    }
    earliest
}

pub fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
}

/// A name seen in prose is too weak for a command line. An Orchestrator alias pairs two roles, over both pools at
/// times, and is answered by a model of another name: nothing is sent on with it.
pub fn prefix(id: &str) -> Pool {
    if !valid_id(id) {
        return Pool::Unknown;
    }
    let lower = id.to_ascii_lowercase();
    if lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part == "orchestrator")
    {
        Pool::Unknown
    } else if lower.starts_with("gemini-") {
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
            // It is left, not sent: an Orchestrator counts as its name says.
            && pool_for_model(Some(self.current)) == self.blocked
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
