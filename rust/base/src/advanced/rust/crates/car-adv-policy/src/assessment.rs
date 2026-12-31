//! What measured and automatic evidence says about the engine in force.

use std::collections::BTreeMap;

use car_machine::compat::model::parse_version;
use car_machine::json::Value;

use crate::measured::Table;
use crate::vocabulary::{AutoResult, CheckGrade, Measurement, Verdict};

pub const FORMAT: &str = car_config::names::AUTOCHECK_FORMAT;
pub const REVISION: i64 = 1;
pub const AT_MOST_EVERY: f64 = 600.0;

/// An automatic PASS alone suffices for the whole check. Partial coverage
/// also needs a measured PASS. Absence and failure-only checks never suffice.
fn can_substitute(measurement: Measurement, verdict: Option<Verdict>) -> bool {
    use Measurement::*;
    match measurement {
        Mhk => true,
        M6 | M6b | Mu | Mn | Mr | Mx | Mf => verdict == Some(Verdict::Pass),
        _ => false,
    }
}

// ------------------------------------------------------------------------------------------------- the grade (pure)

/// `HERE, FAILED, GONE, STANDS_IN, UNSETTLED`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settled {
    Here,
    Failed,
    Gone,
    StandsIn,
    Unsettled,
}

impl Settled {
    pub fn word(self) -> &'static str {
        match self {
            Settled::Here => "here",
            Settled::Failed => "failed",
            Settled::Gone => "gone",
            Settled::StandsIn => "stands_in",
            Settled::Unsettled => "unsettled",
        }
    }
}

/// What `results_for` gives: `{Measurement: AutoResult}`.
pub type Results = BTreeMap<Measurement, AutoResult>;

/// `settled(measurement, version, table, results)`: how one measurement stands for the Codex `version`.
pub fn settled(
    measurement: Measurement,
    version: Option<&str>,
    table: &Table,
    results: &Results,
) -> Settled {
    let (verdict, measured_on) = match table.get(&measurement) {
        Some((verdict, engine)) => (Some(*verdict), Some(engine.as_str())),
        None => (None, None),
    };
    if verdict == Some(Verdict::Fail) {
        return Settled::Failed;
    }
    if verdict == Some(Verdict::Pass) && version.is_some() && measured_on == version {
        return Settled::Here;
    }
    match results.get(&measurement) {
        Some(AutoResult::Fail) => return Settled::Gone,
        Some(AutoResult::Pass) if can_substitute(measurement, verdict) => return Settled::StandsIn,
        _ => {}
    }
    Settled::Unsettled
}

/// `_order(version)`: `(tuple(parse_version(version) or ()), version)`.
fn order(version: &str) -> (Vec<i64>, String) {
    let key = parse_version(&Value::from(version))
        .map(|parts| parts.to_vec())
        .unwrap_or_default();
    (key, version.to_owned())
}

/// `grade(measurements, version, table, results)`: (CheckGrade, the oldest earlier Codex a person measured it on).
pub fn grade(
    measurements: &[Measurement],
    version: Option<&str>,
    table: &Table,
    results: &Results,
) -> (CheckGrade, Option<String>) {
    if measurements.is_empty() {
        return (CheckGrade::None, None);
    }
    // `{measurement: word}` keeps the first place of a measurement named twice.
    let mut each: Vec<(Measurement, Settled)> = Vec::new();
    for measurement in measurements {
        let word = settled(*measurement, version, table, results);
        match each.iter_mut().find(|(seen, _)| seen == measurement) {
            Some(held) => held.1 = word,
            None => each.push((*measurement, word)),
        }
    }
    let has = |wanted: Settled| each.iter().any(|(_, word)| *word == wanted);
    if has(Settled::Failed) {
        if measurements
            .iter()
            .any(|m| results.get(m) == Some(&AutoResult::Fail))
        {
            return (CheckGrade::Failed, None);
        }
        let offered = each
            .iter()
            .any(|(m, word)| *word == Settled::Failed && results.get(m) == Some(&AutoResult::Pass));
        let grade = if offered {
            CheckGrade::FailedStillOffered
        } else {
            CheckGrade::Failed
        };
        return (grade, None);
    }
    if has(Settled::Gone) {
        return (CheckGrade::CheckFailed, None);
    }
    if has(Settled::Unsettled) {
        let offered = each.iter().all(|(m, word)| {
            *word != Settled::Unsettled || results.get(m) == Some(&AutoResult::Pass)
        });
        let grade = if offered {
            CheckGrade::OfferedOnly
        } else {
            CheckGrade::Unmeasured
        };
        return (grade, None);
    }
    if !has(Settled::StandsIn) {
        return (CheckGrade::Measured, None);
    }
    let earlier: Vec<&str> = each
        .iter()
        .filter(|(_, word)| *word == Settled::StandsIn)
        .filter_map(|(m, _)| table.get(m).map(|(_, engine)| engine.as_str()))
        .collect();
    let oldest = earlier
        .into_iter()
        .min_by_key(|version| order(version))
        .map(str::to_owned);
    (CheckGrade::AutoChecked, oldest)
}

/// How the measurement that narrows a route stands for the engine in force, as the narrowing reads it (Q-B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// A PASS made on the engine in force: v0.6.26's wide route.
    Pass,
    /// A FAIL made on the engine in force, or a FAIL where the engine in force cannot be told: narrow, always.
    FailHere,
    /// A FAIL made on another engine: v0.6.26 narrowed on it; under Q-B it is unsettled.
    FailElsewhere,
    /// No record, a PASS made elsewhere, a blocked one: unsettled.
    Unsettled,
}

impl Standing {
    pub const fn as_str(self) -> &'static str {
        match self {
            Standing::Pass => "pass",
            Standing::FailHere => "fail_here",
            Standing::FailElsewhere => "fail_elsewhere",
            Standing::Unsettled => "unsettled",
        }
    }

    /// What v0.6.26's `arming.verdict` answers for the same table and engine ("pass", "fail" or None).
    pub fn tag_verdict(self) -> Option<&'static str> {
        match self {
            Standing::Pass => Some("pass"),
            Standing::FailHere | Standing::FailElsewhere => Some("fail"),
            Standing::Unsettled => None,
        }
    }
}

/// The C1 helper (NARROW-TRY-DESIGN section 3): how `measurement` stands for `engine` in `table` (the build's table with
/// the data in force laid over it, as `Edges::table_for` gives it). The automatic check is not read: v0.6.26's narrowing
/// (`arming.verdict`) never reads it, so reading it here would narrow where the tag does not.
pub fn standing(measurement: Measurement, engine: Option<&str>, table: &Table) -> Standing {
    let Some((verdict, measured_on)) = table.get(&measurement) else {
        return Standing::Unsettled;
    };
    match (verdict, engine) {
        (Verdict::Fail, Some(engine)) if engine != measured_on => Standing::FailElsewhere,
        (Verdict::Fail, _) => Standing::FailHere,
        (Verdict::Pass, Some(engine)) if engine == measured_on => Standing::Pass,
        _ => Standing::Unsettled,
    }
}

/// How M2b stands for the Codex in force, as P5 reads it (GOAL-FALLBACK-DESIGN 2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum M2bWord {
    /// A PASS made on this very Codex: v0.6.26's channel.
    Pass,
    /// A FAIL made on the Codex in force, or the automatic check's GONE for M2b's calls: DEFER, as v0.6.26.
    Fail,
    /// No verdict, a PASS on another Codex (the automatic check never stands in), or - v0.6.27 beta.2, Q-B - a FAIL made
    /// only on another Codex: a try, where 2.2 holds.
    Unsettled,
    /// The Codex in force, the view or the table cannot be told: DEFER.
    Unknown,
}

impl M2bWord {
    /// v0.6.26's `_m2b()` as a word: a pass, or nothing to tell a FAIL from no verdict by (no try is made of it).
    pub fn of_pass(passed: bool) -> M2bWord {
        if passed {
            M2bWord::Pass
        } else {
            M2bWord::Unknown
        }
    }
}

/// `settled(M2B, version, table, checked)` as P5's word: the version unknown is Unknown; HERE a pass; FAILED and GONE a
/// fail; STANDS_IN and UNSETTLED unsettled - a try is never made a PASS by the automatic check.
///
/// v0.6.27 beta.2 (seat nt-c; DECISIONS.md "The seven narrowed capabilities", Q-B "and M2b"): a FAIL made on ANOTHER
/// Codex no longer narrows the try on the one in force - it reads as unsettled (`localproof::standing`'s
/// `FailElsewhere`), unless the automatic check found M2b's calls GONE on the one in force. A FAIL made on the Codex in
/// force stays a fail, as v0.6.26 and GF2 had it.
pub fn m2b_word(version: Option<&str>, table: &Table, checked: &Results) -> M2bWord {
    if version.is_none() {
        return M2bWord::Unknown;
    }
    match settled(Measurement::M2b, version, table, checked) {
        Settled::Here => M2bWord::Pass,
        Settled::Failed
            if standing(Measurement::M2b, version, table) == Standing::FailElsewhere
                && checked.get(&Measurement::M2b) != Some(&AutoResult::Fail) =>
        {
            M2bWord::Unsettled
        }
        Settled::Failed | Settled::Gone => M2bWord::Fail,
        Settled::StandsIn | Settled::Unsettled => M2bWord::Unsettled,
    }
}
