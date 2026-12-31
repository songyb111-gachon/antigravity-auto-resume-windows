//! Rollout metadata only. A self-consistent list can still lag behind the writer.
use super::*;
use std::time::{Duration, SystemTime};

#[derive(Clone, PartialEq)]
struct Stamp {
    path: String,
    len: u64,
    written: SystemTime,
}

fn stamp(source: &LocalSource, id: &str) -> Option<Stamp> {
    let path = source.rollout_path(id).ok()??;
    let file = std::fs::metadata(&path).ok()?;
    if !file.is_file() {
        return None;
    }
    Some(Stamp {
        path,
        len: file.len(),
        written: file.modified().ok()?,
    })
}

// One home shares this bounded observation history across its clones.
// Eviction only lengthens a wait. No answer or rollout content is retained.
#[derive(Default)]
pub(in crate::source) struct Quiet(indexmap::IndexMap<String, Interval>);

struct Interval {
    stamp: Stamp,
    first: f64,
    last: f64,
    wall: SystemTime,
}

pub(crate) struct Walk {
    before: Stamp,
    observed: f64,
    first: f64,
    start: SystemTime,
}

impl LocalSource {
    pub(crate) fn observe_rollout(&self, id: &str) -> Option<Walk> {
        self.observe_at(id, SystemTime::now())
    }

    /// A conversation not asked about yet: whether its file stands still is seen without asking Codex anything.
    pub fn watch_rollout(&self, id: &str) {
        let _ = self.observe_rollout(id);
    }

    pub(super) fn observe_at(&self, id: &str, start: SystemTime) -> Option<Walk> {
        let before = stamp(self, id).filter(|s| s.written <= start);
        let observed = self.read_clock();
        let mut held = self.quiet.lock().ok()?;
        let prior = held.0.shift_remove(id);
        let before = before.filter(|_| observed.is_finite())?;
        let first = prior
            .filter(|v| v.stamp == before && observed >= v.last && start >= v.wall)
            .map_or(observed, |v| v.first);
        if held.0.len() >= 1024 {
            held.0.shift_remove_index(0);
        }
        held.0.insert(
            id.into(),
            Interval {
                stamp: before.clone(),
                first,
                last: observed,
                wall: start,
            },
        );
        Some(Walk {
            before,
            start,
            observed,
            first,
        })
    }
}

impl Walk {
    // Check both ends, and check again if a live comparison was delayed
    // by another question. No witness survives this projection.
    pub(crate) fn unchanged(&self, source: &LocalSource, id: &str) -> bool {
        // A change even during a failed walk starts a new quiet interval.
        source.observe_rollout(id).is_some_and(|after| {
            self.before == after.before
                && self.start <= after.start
                && self.first == after.first
                && self.observed <= after.observed
        })
    }

    pub(super) fn quiet(&self, source: &LocalSource, id: &str, lag: u64) -> Option<(bool, f64)> {
        if !self.unchanged(source, id) {
            return None;
        }
        let age = self.start.duration_since(self.before.written).ok()?;
        Some((
            age > Duration::from_millis(lag)
                && (lag == 0 || (self.observed - self.first) * 1000.0 > lag as f64),
            self.start
                .duration_since(SystemTime::UNIX_EPOCH)
                .ok()?
                .as_secs_f64(),
        ))
    }
}
