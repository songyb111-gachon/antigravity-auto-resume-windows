//! Prompt occasions and repetition (`queued`, `state/prompts`).
use super::Prompt;

pub const DAY: f64 = 86400.0;
pub const MOVE_AFTER: f64 = 3600.0;
pub const MAX_OCCURRENCES: u64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
}
impl Period {
    pub fn seconds(self) -> f64 {
        match self {
            Self::Day => DAY,
            Self::Week => 7.0 * DAY,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    AfterTurn,
    AtTime,
    Recurring(Period),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Series {
    pub trigger: Trigger,
    pub due: Option<f64>,
    pub used: u64,
    pub occurrences: u64,
    pub until: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occurrence {
    Due { at: f64, used: u64, missed: bool },
    Done { used: u64 },
    Unknown,
}

/// Catch up to the latest slot, consuming the earlier occurrences exactly once.
pub fn catch_up(series: Series, now: f64) -> Occurrence {
    let Some(due) = series.due.filter(|at| at.is_finite()) else {
        return Occurrence::Unknown;
    };
    if !(0.0..=253402300799.0).contains(&now)
        || series.until.is_some_and(|at| !at.is_finite())
        || !(1..=MAX_OCCURRENCES).contains(&series.occurrences)
        || series.trigger == Trigger::Unknown
    {
        return Occurrence::Unknown;
    }
    // An edit may lower the count to what was sent already. Such a row is over; held as unknown it would stand
    // before the rest of its conversation's queue for good.
    if series.used >= series.occurrences {
        return Occurrence::Done { used: series.used };
    }
    let Trigger::Recurring(period) = series.trigger else {
        return Occurrence::Due {
            at: due,
            used: series.used,
            missed: false,
        };
    };
    let late = ((now - due) / period.seconds()).floor();
    if late <= 0.0 {
        return Occurrence::Due {
            at: due,
            used: series.used,
            missed: false,
        };
    }
    let used = series
        .used
        .saturating_add(late as u64)
        .min(series.occurrences);
    let latest = due + late * period.seconds();
    if used >= series.occurrences || series.until.is_some_and(|at| latest > at) {
        Occurrence::Done { used }
    } else if latest.is_finite() {
        Occurrence::Due {
            at: latest,
            used,
            missed: true,
        }
    } else {
        Occurrence::Unknown
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Following {
    Next { at: f64, used: u64 },
    Done { used: u64 },
    Unknown,
}

/// One occurrence was used (expired, delivered or superseded). Unknown delivery ends the series.
pub fn following(series: Series, unproven: bool) -> Following {
    let Some(used) = series.used.checked_add(1) else {
        return Following::Unknown;
    };
    if unproven || used >= series.occurrences {
        return Following::Done { used };
    }
    match series.trigger {
        Trigger::Recurring(period) => {
            let Some(at) = series
                .due
                .map(|at| at + period.seconds())
                .filter(|at| at.is_finite())
            else {
                return Following::Unknown;
            };
            if series.until.is_some_and(|end| !end.is_finite()) {
                Following::Unknown
            } else if series.until.is_some_and(|end| at > end) {
                Following::Done { used }
            } else {
                Following::Next { at, used }
            }
        }
        Trigger::Unknown => Following::Unknown,
        _ => Following::Done { used },
    }
}

pub fn series(prompt: &Prompt<'_>) -> Series {
    Series {
        trigger: prompt.trigger,
        due: prompt.due_at,
        used: prompt.used,
        occurrences: prompt.occurrences,
        until: prompt.until,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occasion {
    Due(f64),
    Invalid,
    RefusedWords,
}

/// Validate a person's chosen time/schedule. `words_limit` comes from the shared prompt contract.
#[allow(clippy::too_many_arguments)]
pub fn occasion(
    words: Option<&str>,
    words_limit: usize,
    trigger: Trigger,
    at: Option<f64>,
    occurrences: u64,
    until: Option<f64>,
    queues_while_running: bool,
    now: f64,
) -> Occasion {
    if words.is_none_or(|w| crate::text::strip(w).is_empty() || w.chars().count() > words_limit) {
        return Occasion::RefusedWords;
    }
    if !(0.0..=253402300799.0).contains(&now)
        || !(1..=MAX_OCCURRENCES).contains(&occurrences)
        || until.is_some_and(|end| {
            !(0.0..=253402300799.0).contains(&end) || end <= now || end > now + 30.0 * DAY
        })
    {
        return Occasion::Invalid;
    }
    match trigger {
        Trigger::AfterTurn
            if at.is_none() && until.is_none() && occurrences == 1 && queues_while_running =>
        {
            Occasion::Due(now)
        }
        Trigger::AtTime if occurrences == 1 => at
            .filter(|at| (0.0..=253402300799.0).contains(at) && *at >= now - 60.0)
            .map_or(Occasion::Invalid, Occasion::Due),
        Trigger::Recurring(_) => at
            .filter(|at| (0.0..=253402300799.0).contains(at) && *at >= now - 60.0)
            .map_or(Occasion::Invalid, Occasion::Due),
        _ => Occasion::Invalid,
    }
}
