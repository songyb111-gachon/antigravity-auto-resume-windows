//! What a conversation that was wrapped up near a limit goes on with: its own model once the window has reset, or the
//! other quota's before that (`advanced/.../engine/wrapup.py`).
//!
//! Only the decision. The caller keeps the ledger, reads the quota, asks for the models and sends.
use crate::cli::gate::READING_SECONDS;
use crate::errors::Pool;
use crate::limits::{bucket_of, paused_until, percent};
use crate::models::other;
use crate::quota::{Bucket, Pools, Window};
use crate::switching::{
    self, ActiveSwitch, Decision, Facts, Listed, Offer, Picks, ReturnMode, Why,
};
use serde_json::Value;

/// The used percentage a wrap-up goes at where the person chose none (`limits.DEFAULT_WRAP`).
const DEFAULT_WRAP: i64 = 90;
/// How long after a reset the window before it is over (`limits.CLOSE_AFTER`).
const CLOSE_AFTER: f64 = 60.0;

/// Which reading of the quota is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The one held now, whatever its age. Nothing is started for it.
    Held,
    /// One at most this many seconds old, taken anew where there is none.
    AtMost(u32),
}
/// A reading, and how many seconds ago it was taken.
#[derive(Clone, Debug)]
pub struct Taken {
    pub age: f64,
    pub pools: Pools,
}

/// The window that a wrap-up went for (`limits::unpack_window`), and when that was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wrapped {
    pub pool: Pool,
    pub window: Window,
    /// `None` in a row from before it was kept.
    pub reset: Option<u64>,
    pub created_at: f64,
}
impl Wrapped {
    fn over_at(&self) -> Option<f64> {
        self.reset.map(|reset| reset as f64 + CLOSE_AFTER)
    }

    /// Whether a reading from after the wrap-up shows that its window has reset and its quota has room
    /// (`_window_reset_live`). A new reading is asked for only from the reset on.
    pub fn has_reset(
        &self,
        options: &Value,
        now: f64,
        mut read: impl FnMut(Ask) -> Option<Taken>,
    ) -> bool {
        if !now.is_finite() || !self.created_at.is_finite() {
            return false;
        }
        let mut taken = read(Ask::Held);
        let since = self.over_at().unwrap_or(self.created_at);
        if now >= since && taken.as_ref().is_none_or(|one| now - one.age < since) {
            let longest = (now - since).min(READING_SECONDS) as u32;
            taken = read(Ask::AtMost(longest));
        }
        let Some(Taken { age, pools }) = taken else {
            return false;
        };
        age.is_finite()
            && now - age > self.created_at
            && pools
                .get(self.pool)
                .is_some_and(|entry| entry.available == Some(true))
            && bucket_of(&pools, self.pool, self.window)
                .and_then(Seen::in_bucket)
                .is_some_and(|seen| self.is_renewed(seen, options))
    }

    /// Whether `seen` is a later window than the one of the wrap-up: idle or with a later reset, and used below the
    /// percentage the wrap-up went at (`_renewed`).
    pub fn is_renewed(&self, seen: Seen, options: &Value) -> bool {
        let minutes = match self.window {
            Window::FiveHours => 300,
            Window::Weekly => 10080,
        };
        let limit = percent(options, "usage_wrap_up", minutes)
            .filter(|limit| *limit != 0)
            .unwrap_or(DEFAULT_WRAP);
        seen.used_percent < limit as f64
            && seen
                .reset_at
                .is_none_or(|ends| self.over_at().is_some_and(|over| ends > over))
    }
}

/// A window as somebody saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub used_percent: f64,
    /// `None` while it is idle.
    pub reset_at: Option<f64>,
}
impl Seen {
    /// `None` where it is switched off or says no share: an amount does not say how much of the window is used.
    pub fn in_bucket(bucket: &Bucket) -> Option<Self> {
        let left = bucket
            .remaining
            .filter(|_| bucket.fraction && !bucket.disabled)?;
        Some(Self {
            used_percent: (1.0 - left) * 100.0,
            reset_at: bucket.reset_at,
        })
    }
    /// A row of the usage meter. `None` where it is switched off.
    pub fn in_row(row: &Value) -> Option<Self> {
        if row["disabled"] == true {
            return None;
        }
        let reset = &row["reset_at"];
        let reset_at = reset.as_f64();
        (reset_at.is_some() || reset.is_null()).then_some(Self {
            used_percent: row["used_percent"].as_f64()?,
            reset_at,
        })
    }
}

/// What the switch to the other quota depends on, beside the reading and the list of models.
#[derive(Clone, Copy, Debug)]
pub struct Before<'a> {
    pub wrapped: Wrapped,
    /// Whether the person has the switch on.
    pub armed: bool,
    /// The model of the conversation's latest turn.
    pub model: Option<&'a str>,
    /// As in [`Facts`].
    pub model_before_ours: Option<&'a str>,
    pub active: Option<ActiveSwitch<'a>>,
    pub return_mode: ReturnMode,
    pub picks: Picks<'a>,
    pub min_percent: Option<i64>,
    pub credits_safe: Option<bool>,
    /// Whether Stop near a limit is on, and the meter's rows, which say what it holds.
    pub pausing: bool,
    pub rows: &'a [Value],
    pub now: f64,
}

/// The switch that a conversation goes on with at once, before its own window resets, or `None` (`_switch`). The reading
/// is asked for only where nothing else is in the way, and the models only after it.
pub fn switch(
    before: &Before<'_>,
    read: impl FnOnce(Ask) -> Option<Taken>,
    list_model: impl FnOnce(&str) -> Listed,
) -> Option<Offer> {
    let target = other(before.wrapped.pool)?;
    if !before.armed || paused_until(before.pausing, before.rows, target, before.now).is_some() {
        return None;
    }
    let mut facts = Facts {
        model_due: false,
        blocked_pool: before.wrapped.pool,
        conversation_model: before.model,
        model_before_ours: before.model_before_ours,
        ours: &[],
        // The relay is asked for the model when the message goes.
        primary_home: false,
        relay_takes_model: None,
        credits_safe: before.credits_safe,
        live_reading: None,
        reading_at: None,
        stop_at: Some(before.wrapped.created_at),
        now: before.now,
        min_percent: before.min_percent,
        return_mode: before.return_mode,
        picks: before.picks,
        active: before.active,
    };
    // Without a reading only the reading may be missing.
    let Decision::Defer {
        why: Some(Why::Reading(_)),
        ..
    } = switching::decide(&facts, |_| Listed::Unavailable)
    else {
        return None;
    };
    let taken = read(Ask::AtMost(READING_SECONDS as u32))?;
    facts.reading_at = Some(before.now - taken.age);
    facts.live_reading = Some(&taken.pools);
    match switching::decide(&facts, list_model) {
        Decision::Offer(offer) => Some(offer),
        Decision::Defer { .. } => None,
    }
}
