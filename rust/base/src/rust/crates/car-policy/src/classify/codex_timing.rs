//! Retry budgets, waits and editable bounds supplied by Codex.
use crate::settings::ownvalues::{Own, OwnKind, WEEK};

pub(super) const RATE_LIMIT: &str = "rate_limit_transient";
/// `PRESETS`, v0.6.10's own.
pub const PRESETS: &[(&str, [i64; 5])] = &[
    ("conservative", [15, 45, 120, 300, 600]),
    ("normal", [5, 15, 30, 60, 120]),
    ("aggressive", [3, 8, 20, 45, 90]),
];
/// The engine's floor for one conversation: 15 minutes between two continuations, five a day.
pub const SPACING: i64 = 900;
pub const PER_DAY: i64 = 5;
/// A rate limit's first wait is never shorter (A22).
pub const RATE_LIMIT_FIRST: i64 = 60;
/// `WAIT_SECONDS`.
pub const WAIT_SECONDS: &[(&str, i64)] = &[
    ("s5", 5),
    ("s15", 15),
    ("s30", 30),
    ("m1", 60),
    ("m2", 120),
    ("m5", 300),
    ("m10", 600),
    ("m15", 900),
    ("m30", 1800),
    ("h1", 3600),
    ("h2", 7200),
    ("h3", 10800),
    ("h6", 21600),
];
/// `CEILING_SECONDS` (`off` is none).
pub const CEILING_SECONDS: &[(&str, Option<i64>)] = &[
    ("off", None),
    ("h1", Some(3600)),
    ("h3", Some(3 * 3600)),
    ("h6", Some(6 * 3600)),
    ("h12", Some(12 * 3600)),
    ("h24", Some(24 * 3600)),
];
/// Jitter: up to this share of a wait added to it, never taken off.
pub const JITTER_SHARE: f64 = 0.2;
/// The bounds of a failure the edition's plug took up (P17).
pub const ADMITTED_WAITS: [i64; 3] = [600, 900, 1800];
pub const ADMISSION_MAX_AGE: i64 = 6 * 3600;
pub const ADMITTED_MAX_SECONDS: i64 = 86400;
/// A capacity error the plug vouches for (CAPACITY).
pub const CAPACITY_WAITS: [i64; 4] = [60, 120, 240, 300];
pub const CAPACITY_SPACING: i64 = 60;
pub const CAPACITY_PER_DAY: i64 = 96;
pub const CAPACITY_MAX_SECONDS: i64 = 24 * 3600;
/// A usage limit whose reset core recorded has passed (VERIFIED_RESET): at most this many in 24 hours.
pub const RESET_PER_DAY: i64 = 24;
/// A usage-limited record the plug looks at early (EARLY).
pub const EARLY_SPACING: i64 = 300;
pub const EARLY_WINDOW: i64 = 30;

/// `OWN[field]`'s three: the first wait, a later one and the chain's time ceiling.
pub const OWN_FIRST: Own = Own::new(OwnKind::Duration, 5, 2 * 3600, &["s", "m", "h"]);
pub const OWN_LATER: Own = Own::new(OwnKind::Duration, SPACING, 6 * 3600, &["m", "h"]);
pub const OWN_CEILING: Own = Own::new(OwnKind::Duration, SPACING, WEEK, &["m", "h"]);
