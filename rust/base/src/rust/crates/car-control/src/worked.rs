//! NU13 (v0.6.27 beta.3; plans/v0627-rust/NU11-13-DESIGN.md section 3): the "worked here" grade - how many recoveries this
//! product made on this computer, with the exact Codex version a compatibility view names, worked, failed or neither.
//!
//! It is a count and nothing else. It reads what the own report already reads (`ownreport::reading` over the state, read
//! only, and the logs) and puts each record on an engine and on a route as `ownreport::evidence` does, so a record the own
//! report would count for this version is counted here and one it would leave out is left out: only the standard route's
//! records (`evidence::by_route`), only those the log's engine lines place on this version (`evidence::place`), and a
//! record is graded by the reporter's own rule (`evidence::graded`, over the record the report would write). It takes the
//! newest [`NEWEST`] placed records where the own report would refuse as too many.
//!
//! What it never does (section 3.3): it is not an input of any gate, state or word of the ladder, it lifts nothing
//! (INCOMPATIBLE, FAILED_HERE and UNKNOWN stay what the registry and the local checks made them), it says nothing of why a
//! record failed, it is written nowhere and sent nowhere, and it is attached to a view only as one more key, `local`,
//! after `reported`, by [`Control::with_local`] - the view's own words are returned untouched.
//!
//! Nothing is stored: the answer is computed when a front end asks for the view and kept in memory by the stamps of the
//! files it was read from (the state with its write-ahead log, and every log), so a front end that asks every second reads
//! nothing again until one of them changes.

use std::path::Path;
use std::sync::Mutex;

use car_machine::json::{Map, Str, Value};
use car_machine::pyval;

use crate::layer::Control;
use crate::ownreport::evidence::{self, Row};
use crate::ownreport::reading;

/// The most placed records one grade counts: the own report's limit (`evidence::MAX_RECORDS`), the newest of them.
pub const NEWEST: usize = evidence::MAX_RECORDS;

/// What `local.state` says.
pub const COUNTED: &str = "counted";
pub const NONE_YET: &str = "none_yet";
pub const UNAVAILABLE: &str = "unavailable";

/// The grade of one engine version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worked {
    /// [`COUNTED`], [`NONE_YET`] or [`UNAVAILABLE`].
    pub state: &'static str,
    pub recovered: i64,
    pub failed: i64,
    pub neither: i64,
    /// The UTC day (`YYYY-MM-DD`) of the newest recovery, if there is one.
    pub last_day: Option<String>,
}

impl Worked {
    fn of(state: &'static str) -> Worked {
        Worked {
            state,
            recovered: 0,
            failed: 0,
            neither: 0,
            last_day: None,
        }
    }

    /// The grade of a view that cannot be used, or of records that cannot be read: no counts, said so.
    pub fn unavailable() -> Worked {
        Worked::of(UNAVAILABLE)
    }

    /// `{"state", "recovered", "failed", "neither", "last_day"}`: numbers, a closed word and one day.
    pub fn to_value(&self) -> Value {
        let mut map = Map::new();
        map.insert(Str::from("state"), Value::from(self.state));
        map.insert(Str::from("recovered"), Value::from(self.recovered));
        map.insert(Str::from("failed"), Value::from(self.failed));
        map.insert(Str::from("neither"), Value::from(self.neither));
        map.insert(
            Str::from("last_day"),
            self.last_day.as_deref().map_or(Value::Null, Value::from),
        );
        Value::Object(map)
    }
}

/// The exact engine version a view names, in the one spelling the product writes, when the view can be used: its status
/// is `ok` and it found an engine (the rule `Reported by others` has, `compat::views::reported_for`).
pub fn usable_version(view: &Value) -> Option<String> {
    let Value::Object(map) = view else {
        return None;
    };
    if !map
        .get("status")
        .is_some_and(|status| pyval::is(status, "ok"))
    {
        return None;
    }
    let Some(Value::Object(engine)) = map.get(crate::ownreport::ENGINE) else {
        return None;
    };
    if !engine.get("found").is_some_and(pyval::truthy) {
        return None;
    }
    evidence::canonical_version(engine.get("version")?)
}

/// The file stamp the cache goes by: its length and last write.
fn stamp(path: &Path) -> Option<(u64, u128)> {
    let info = std::fs::metadata(path).ok()?;
    let when = info
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((info.len(), when))
}

/// What a grade was computed from: the engine, whether an advanced edition's files are in the home (they decide which
/// claims the own report can tell the route of), and the stamps of the state, its write-ahead log and every log.
type Key = (String, bool, Vec<Option<(u64, u128)>>);

static HELD: Mutex<Vec<(String, Key, Worked)>> = Mutex::new(Vec::new());
static COMPUTED: Mutex<Vec<(String, usize)>> = Mutex::new(Vec::new());

/// How many grades this process has computed for a home (a cache hit does not count): what the tests read.
pub fn computed(home: &str) -> usize {
    let counts = COMPUTED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    counts
        .iter()
        .find(|(each, _)| each == home)
        .map_or(0, |(_, many)| *many)
}

/// The records' words, graded by the reporter's rule: (recovered, failed, neither, the newest recovery's ISO time).
fn grade(records: &[Value]) -> (i64, i64, i64, Option<String>) {
    let (mut recovered, mut failed, mut neither) = (0, 0, 0);
    let mut newest: Option<String> = None;
    for record in records {
        let graded = evidence::graded(std::slice::from_ref(record));
        let said = |name: &str| matches!(&graded, Value::Object(map) if matches!(map.get(name), Some(Value::Bool(true))));
        if said("worked") {
            recovered += 1;
            // The time the own report gives the capability's last confirmation: the outcome's, else the finding's.
            let when = [
                pyval::get(record, "outcome_at"),
                pyval::get(record, "detected_at"),
            ]
            .into_iter()
            .filter_map(Result::ok)
            .find_map(|value| pyval::text(value).map(str::to_owned));
            if let Some(when) = when
                && newest.as_ref().is_none_or(|best| when > *best)
            {
                newest = Some(when);
            }
        } else if said("failed") {
            failed += 1;
        } else {
            neither += 1;
        }
    }
    (recovered, failed, neither, newest)
}

/// `log_mark(args)`'s commands (car-bin `cli::HEALTH_CHECKS`, v0.6.26 `commands/base.py`): a health check run beside the
/// watcher writes its own engine lines into the watcher's log, each begun with `(<command>, pid <n>) `.
pub const HEALTH_CHECKS: &[&str] = &["doctor", "status"];

/// What the watcher's loop writes as it starts (`watcher started (pid N, state ...)`, the Rust watcher's and v0.6.26's).
pub const WATCHER_STARTED: &str = "watcher started (pid ";

/// Whether a log line's text is a health check's (`(doctor, pid 4321) ...`), not the watcher's.
fn health_check_line(text: &str) -> bool {
    HEALTH_CHECKS.iter().any(|command| {
        text.strip_prefix('(')
            .and_then(|rest| rest.strip_prefix(command))
            .is_some_and(|rest| rest.starts_with(", pid "))
    })
}

/// The engine lines the watcher itself wrote: `evidence::engine_timeline` without the health checks' lines. A doctor
/// or status run beside the watcher names the engine ITS discovery finds (the command-line build while the Codex app is
/// not asked), not the one the watcher drives (seat v23w2).
fn watcher_timeline(lines: &[(f64, String)]) -> Vec<(f64, String)> {
    lines
        .iter()
        .filter(|(_, text)| !health_check_line(text))
        .filter_map(|(when, text)| {
            evidence::engine_version_of(text).map(|version| (*when, version))
        })
        .collect()
}

/// When each watcher started, by its own first line.
fn watcher_starts(lines: &[(f64, String)]) -> Vec<f64> {
    lines
        .iter()
        .filter(|(_, text)| text.starts_with(WATCHER_STARTED))
        .map(|(when, _)| *when)
        .collect()
}

/// The watcher's engine lines at or after `end` that tell what the watcher ran next: the first of them, and - where
/// the log names the watcher's starts after `end` - every one before the second of those starts, so the whole first run
/// after it (a watcher on a PC with the Codex app names the command-line build first and the app's engine once it takes
/// it up). With no start after `end` named, the first line alone (seat v23w's rule).
fn next_run<'a>(watcher: &'a [(f64, String)], starts: &[f64], end: f64) -> Vec<&'a (f64, String)> {
    let mut later = watcher.iter().filter(|(when, _)| *when >= end);
    let Some(first) = later.next() else {
        return Vec::new();
    };
    let mut after: Vec<f64> = starts.iter().copied().filter(|when| *when >= end).collect();
    if after.is_empty() {
        return vec![first];
    }
    after.sort_by(f64::total_cmp);
    let bound = after.get(1).copied().unwrap_or(f64::INFINITY);
    std::iter::once(first)
        .chain(later.take_while(|(when, _)| *when < bound))
        .collect()
}

/// Whether `row` - a record of any route, one an advanced route carried too (which the grade does not count) - may be one
/// this product made on `version`, though the own report places none on it (`placed` is empty): by the watcher's own
/// engine lines (`watcher`, the health checks' left out) it is placed on `version`, or it cannot be placed while they
/// name `version` around it - the last line before its start, any line during it, the first line at or after its end
/// (for a record older than every line, every line of the first watcher run after it, `next_run`) - or, with no line
/// after, `version` is the one in use now. A record they place on another version, or cannot place while naming only
/// other versions around it, is not this version's to claim.
fn could_be_on(row: &Row, watcher: &[(f64, String)], starts: &[f64], version: &str) -> bool {
    let (start, end) = evidence::span(row);
    if let Some(found) = evidence::placement(watcher, start, end, version).0 {
        return found == version;
    }
    let before = watcher.iter().rev().find(|(when, _)| *when <= start);
    let during = watcher
        .iter()
        .filter(|(when, _)| start < *when && *when < end);
    let after = match before {
        Some(_) => watcher
            .iter()
            .find(|(when, _)| *when >= end)
            .into_iter()
            .collect(),
        None => next_run(watcher, starts, end),
    };
    after.is_empty()
        || before
            .into_iter()
            .chain(during)
            .chain(after)
            .any(|(_, named)| named == version)
}

impl Control {
    /// The grade of `version` (`codex-cli X`, canonical) from this home's own records, computed now.
    fn count_worked(&self, version: &str) -> Worked {
        {
            let mut counts = COMPUTED
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match counts.iter_mut().find(|(each, _)| *each == self.paths.home) {
                Some(slot) => slot.1 += 1,
                None => counts.push((self.paths.home.clone(), 1)),
            }
        }
        let rows = match reading::state(&self.paths) {
            Ok((_schema, rows, _hidden, _paused)) => rows,
            // No state yet: this product has recovered nothing here, which is "none yet", not "cannot tell".
            Err(reading::Refused::Code(reading::NO_STATE)) => return Worked::of(NONE_YET),
            Err(_) => return Worked::unavailable(),
        };
        // The Dashboard's report reads no spend ledger: what it cannot tell the route of it does not count.
        let reach = if self.paths.owned_advanced_files().is_empty() {
            None
        } else {
            Some(f64::INFINITY)
        };
        // Seat nufix2 (REVIEW-nu11 NU11R-1): what it cannot tell the route of is not "none". The records no advanced
        // route carried are placed before the reach is applied too: where one of them is on this version but beyond the
        // reach, the grade cannot say what this version came to - unavailable ("-"), never "none yet" nor a count short
        // of the truth (design 3.3). The advanced edition's spend ledger would tell more, but core has no plug to it.
        let every = rows.clone();
        let (standard, _, _) = evidence::by_route(rows.clone(), &evidence::Paid::new(), None);
        let (rows, _routed, unknown) = evidence::by_route(rows, &evidence::Paid::new(), reach);
        let clock = self.host.local_clock();
        let lines =
            reading::log_lines_with(&self.paths, &*clock, &|path| self.host.read_file(path));
        let timeline = evidence::engine_timeline(&lines);
        let (placed, _elsewhere, _unplaced) = evidence::place(&rows, &timeline, version, version);
        if unknown > 0
            && evidence::place(&standard, &timeline, version, version)
                .0
                .len()
                > placed.len()
        {
            return Worked::unavailable();
        }
        if placed.is_empty() {
            // Seat v23w (beta.3 live V23): "none yet" says this product made no recovery on this version here. A record
            // the log's engine lines cannot place (`evidence::placement`'s rule, the own report's, kept as it is) may still
            // be on it: where the log names this version around such a record, the grade cannot say "none" - unavailable
            // ("-"), as for a record whose route it cannot tell. On a PC with the Codex app every watcher start names the
            // command-line engine first and the app's engine only once it is taken up, so every recovery on the app's
            // engine that a later start follows is unplaced ("next_line_other_version") - and was read as "none yet".
            // Seat v23w2 (beta.6 live V23): still "none yet" over two such recoveries. Three more shapes keep it from
            // saying so: a record an advanced route carried (the grade counts the standard route's alone, but it is this
            // product's recovery all the same); a health check's engine lines (`(doctor, pid N) engine ...`, its own
            // discovery's engine, often the command-line one) read as the watcher's and placing a record on another
            // version; and a record older than every line the logs still hold, whose first line after is a later start's
            // command-line engine - the whole first run after it is read.
            let watcher = watcher_timeline(&lines);
            let starts = watcher_starts(&lines);
            if every
                .iter()
                .any(|row| could_be_on(row, &watcher, &starts, version))
            {
                return Worked::unavailable();
            }
            return Worked::of(NONE_YET);
        }
        let newest: &[Row] = &placed[placed.len().saturating_sub(NEWEST)..];
        let progress = vec![None; newest.len()];
        let Ok(Value::Object(body)) = &evidence::body(version, newest, &lines, None, &progress)
        else {
            return Worked::unavailable();
        };
        let Some(Value::Array(records)) = body.get("records") else {
            return Worked::unavailable();
        };
        let (recovered, failed, neither, last) = grade(records);
        Worked {
            state: COUNTED,
            recovered,
            failed,
            neither,
            last_day: last.map(|when| when.chars().take(10).collect()),
        }
    }

    /// The "worked here" grade of the engine `view` names: unavailable for a view that cannot be used, otherwise the
    /// counts (or none yet) for that exact version - kept while the files they were read from stand as they are.
    pub fn worked_here(&self, view: &Value) -> Worked {
        if let Some(data) = self.host.parts().compatibility()
            && let Some(local) = data.worked_here(view, &self.paths)
        {
            return local;
        }
        let named = self.reported(view).map(|(version, _)| version);
        let Some(version) = named.or_else(|| usable_version(view)) else {
            return Worked::unavailable();
        };
        let advanced = !self.paths.owned_advanced_files().is_empty();
        let mut stamps = vec![stamp(
            &Path::new(&self.paths.state_dir).join(car_config::names::DATABASE),
        )];
        stamps.push(stamp(
            &Path::new(&self.paths.state_dir).join(car_config::names::DB_WAL),
        ));
        for name in reading::log_names(&self.paths) {
            stamps.push(stamp(&Path::new(&self.paths.logs_dir).join(name)));
        }
        let key: Key = (version.clone(), advanced, stamps);
        let home = self.paths.home.clone();
        {
            let held = HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some((_, kept, worked)) = held.iter().find(|(each, _, _)| *each == home)
                && *kept == key
            {
                return worked.clone();
            }
        }
        let worked = self.count_worked(&version);
        let mut held = HELD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match held.iter_mut().find(|(each, _, _)| *each == home) {
            Some(slot) => {
                slot.1 = key;
                slot.2 = worked.clone();
            }
            None => held.push((home, key, worked.clone())),
        }
        worked
    }

    /// `view` with one more key, `local`, after the rest (`reported` is the last of them): the grade of the engine the
    /// view names. A view that is not an object (no view at all) is returned as it is. Nothing else of it changes.
    pub fn with_local(&self, mut view: Value) -> Value {
        let local = self.worked_here(&view).to_value();
        if let Value::Object(map) = &mut view {
            map.insert(Str::from("local"), local);
        }
        view
    }
}
