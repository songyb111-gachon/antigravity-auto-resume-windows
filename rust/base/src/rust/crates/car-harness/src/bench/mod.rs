//! `car-harness bench` (RUSTIFY-DESIGN 3.3 and 5, seat R0): the baseline's Rust side. Dev only, std `Instant`, no new
//! dependency (Q7), a scratch home and a stand-in Codex only - never the real install, the real CODEX_HOME or codex.exe.
//!
//! ```text
//! car-harness bench tick --fixtures DIR [--records 10,100,1000] [--samples 200] [--warmup 20] [--budget 60] [--json FILE]
//! car-harness bench host --runs N [--bridge-calls 200] [--json FILE]
//! car-harness bench store --fixtures DIR [--records 10,100,1000] [--samples 20] [--warmup 2]
//! car-harness bench stats NANOSECONDS,...        (the row of these samples: the percentile rule, shown)
//! ```
//!
//! * `tick` times `Engine::tick` over each fixture `tests/rustdiff/bench_reference.py fixtures` made, on a COPY of it, at
//!   the clock the fixture names, and counts the allocations of a few more ticks (the counting allocator of [`alloc`],
//!   registered by `main.rs` only). The reference times v0.6.26's `Engine.tick` on the same fixtures with
//!   `bench_reference.py tick`; the rows have the same keys (`car-bench/1`), so `bench_reference.py compare` puts them side
//!   by side.
//! * `host` starts `car_core`'s six exports in a child process of its own (`host-once`: a process hosts one watcher) on a
//!   scratch installation, N times, and times `car_start` to the first `snapshot` event and, in each, a number of
//!   `get_status` calls through `car_bridge` (the bridge round trip the Dashboard makes). It is the core's own share of
//!   a host start: the C# host's CLR and window are `tests/rustdiff/baseline_host.py`'s.
//!
//! A debug build's numbers are not a baseline: the report says which profile ran (`"profile"`).

pub mod alloc;
pub mod host;
pub mod json;
pub mod store;
pub mod tick;

use std::path::Path;

use car_machine::json::{Map, Options, Value, to_string};

use crate::object;

/// The report's schema, the same string `bench_reference.py` writes.
pub const SCHEMA: &str = "car-bench/1";

/// The keys of one row, in the order both sides write them.
pub const ROW_KEYS: [&str; 14] = [
    "measure",
    "records",
    "samples",
    "unit",
    "p50",
    "p90",
    "p99",
    "min",
    "max",
    "mean",
    "allocs",
    "alloc_bytes",
    "backend_calls",
    "waiting",
];

/// Nearest rank: the value at `ceil(percent / 100 * n)` (1-based) of the sorted list; 0 for an empty one. The rule of
/// `bench_reference.percentile`, to the operation: `percent / 100.0 * n`.
pub fn percentile(sorted: &[u64], percent: f64) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let n = sorted.len();
    let rank = ((percent / 100.0 * n as f64).ceil() as usize).max(1);
    sorted[rank.min(n) - 1]
}

/// Nanoseconds as milliseconds, to six places (a whole nanosecond).
fn millis(nanoseconds: f64) -> f64 {
    nanoseconds.round() / 1e6
}

/// One row of a report. Times are milliseconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub measure: String,
    pub records: Option<u64>,
    pub samples: usize,
    pub p50: f64,
    pub p90: f64,
    pub p99: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub allocs: Option<f64>,
    pub alloc_bytes: Option<f64>,
    pub backend_calls: Option<f64>,
    pub waiting: Option<u64>,
}

impl Row {
    /// The row of `nanoseconds` (one entry per sample), rounded to six places of a millisecond.
    pub fn of(measure: &str, records: Option<u64>, nanoseconds: &[u64]) -> Row {
        let mut ordered = nanoseconds.to_vec();
        ordered.sort_unstable();
        let at = |percent: f64| millis(percentile(&ordered, percent) as f64);
        let mean = if ordered.is_empty() {
            0.0
        } else {
            ordered.iter().map(|each| *each as f64).sum::<f64>() / ordered.len() as f64
        };
        Row {
            measure: measure.to_owned(),
            records,
            samples: ordered.len(),
            p50: at(50.0),
            p90: at(90.0),
            p99: at(99.0),
            min: millis(ordered.first().copied().unwrap_or(0) as f64),
            max: millis(ordered.last().copied().unwrap_or(0) as f64),
            mean: millis(mean),
            allocs: None,
            alloc_bytes: None,
            backend_calls: None,
            waiting: None,
        }
    }

    /// The row as the report's JSON object, its keys in [`ROW_KEYS`]' order.
    pub fn to_value(&self) -> Value {
        let number = |found: Option<f64>| found.map_or(Value::Null, Value::Float);
        let count = |found: Option<u64>| {
            found.map_or(Value::Null, |each| {
                Value::from(i64::try_from(each).unwrap_or(i64::MAX))
            })
        };
        object([
            ("measure", Value::from(self.measure.as_str())),
            ("records", count(self.records)),
            (
                "samples",
                Value::from(i64::try_from(self.samples).unwrap_or(i64::MAX)),
            ),
            ("unit", Value::from("ms")),
            ("p50", Value::Float(self.p50)),
            ("p90", Value::Float(self.p90)),
            ("p99", Value::Float(self.p99)),
            ("min", Value::Float(self.min)),
            ("max", Value::Float(self.max)),
            ("mean", Value::Float(self.mean)),
            ("allocs", number(self.allocs)),
            ("alloc_bytes", number(self.alloc_bytes)),
            ("backend_calls", number(self.backend_calls)),
            ("waiting", count(self.waiting)),
        ])
    }
}

/// Which build ran: a debug build's numbers say nothing.
pub fn profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

/// The whole report: `{"schema", "side": "rust", "profile", "rows": [...]}`.
pub fn report(rows: &[Row]) -> Value {
    object([
        ("schema", Value::from(SCHEMA)),
        ("side", Value::from("rust")),
        ("reference", Value::Null),
        ("python", Value::Null),
        ("profile", Value::from(profile())),
        (
            "rows",
            Value::Array(rows.iter().map(Row::to_value).collect()),
        ),
    ])
}

/// The rows as the text table `bench_reference.table` prints.
pub fn table(rows: &[Row]) -> String {
    let mut lines = vec![
        format!("rust ({} build)", profile()),
        format!(
            "{:<8} {:>8} {:>8} {:>12} {:>12} {:>12} {:>12} {:>14} {:>10}",
            "measure",
            "records",
            "samples",
            "p50 ms",
            "p99 ms",
            "mean ms",
            "max ms",
            "allocs/tick",
            "calls"
        ),
    ];
    for row in rows {
        lines.push(format!(
            "{:<8} {:>8} {:>8} {:>12.4} {:>12.4} {:>12.4} {:>12.4} {:>14} {:>10}",
            row.measure,
            row.records.map_or("-".to_owned(), |each| each.to_string()),
            row.samples,
            row.p50,
            row.p99,
            row.mean,
            row.max,
            row.allocs
                .map_or("-".to_owned(), |each| format!("{each:.1}")),
            row.backend_calls
                .map_or("-".to_owned(), |each| format!("{each:.1}")),
        ));
    }
    lines.join("\n")
}

/// The value after `--name`, if given.
pub fn flag<'a>(arguments: &'a [String], name: &str) -> Option<&'a str> {
    arguments
        .iter()
        .position(|each| each == name)
        .and_then(|at| arguments.get(at + 1))
        .map(String::as_str)
}

/// A numeric flag, or its default.
pub fn number_flag<T: std::str::FromStr>(
    arguments: &[String],
    name: &str,
    default: T,
) -> Result<T, String> {
    match flag(arguments, name) {
        None => Ok(default),
        Some(text) => text
            .parse()
            .map_err(|_| format!("{name} wants a number, not {text:?}")),
    }
}

/// Write the report where `--json` says, and print the table.
fn finish(arguments: &[String], rows: &[Row]) -> i32 {
    println!("{}", table(rows));
    if let Some(path) = flag(arguments, "--json") {
        let text = to_string(&report(rows), &Options::new()).unwrap_or_default();
        if std::fs::write(Path::new(path), text).is_err() {
            eprintln!("cannot write {path}");
            return 1;
        }
    }
    0
}

/// `car-harness bench ...`: the exit code.
pub fn run(arguments: &[String]) -> i32 {
    let rest = arguments.get(1..).unwrap_or_default();
    let outcome = match arguments.first().map(String::as_str) {
        Some("tick") => tick::run(rest).map(|rows| finish(rest, &rows)),
        Some("host") => host::run(rest).map(|rows| finish(rest, &rows)),
        Some("json") => json::run(rest).map(|rows| finish(rest, &rows)),
        Some("store") => store::run(rest).map(|rows| finish(rest, &rows)),
        Some("host-once") => host::once(rest),
        Some("stats") => stats(rest),
        _ => Err("usage: car-harness bench tick|host|json|store|stats ...".to_owned()),
    };
    match outcome {
        Ok(code) => code,
        Err(why) => {
            eprintln!("bench: {why}");
            2
        }
    }
}

/// `bench stats NS,NS,...`: the row of those samples, as JSON (the percentile rule shown to the tests).
fn stats(arguments: &[String]) -> Result<i32, String> {
    let list = arguments
        .first()
        .ok_or("stats wants a list of nanoseconds")?;
    let mut taken = Vec::new();
    for part in list.split(',').filter(|each| !each.trim().is_empty()) {
        taken.push(
            part.trim()
                .parse::<u64>()
                .map_err(|_| format!("not a number: {part:?}"))?,
        );
    }
    let row = Row::of("tick", Some(0), &taken);
    let mut wrapper = Map::new();
    wrapper.insert("row".into(), row.to_value());
    println!(
        "{}",
        to_string(&Value::Object(wrapper), &Options::new()).unwrap_or_default()
    );
    Ok(0)
}

/// The numbers a bench flag may carry, read once (`--samples`, `--warmup`, `--budget`).
pub struct Plan {
    pub samples: usize,
    pub warmup: usize,
    pub budget_seconds: f64,
}

impl Plan {
    pub fn read(arguments: &[String]) -> Result<Plan, String> {
        Ok(Plan {
            samples: number_flag(arguments, "--samples", 200)?,
            warmup: number_flag(arguments, "--warmup", 20)?,
            budget_seconds: number_flag(arguments, "--budget", 60.0)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_is_the_reference_rule() {
        let ordered: Vec<u64> = (1..=200).collect();
        assert_eq!(percentile(&ordered, 50.0), 100);
        assert_eq!(percentile(&ordered, 90.0), 180);
        assert_eq!(percentile(&ordered, 99.0), 198);
        assert_eq!(percentile(&ordered, 100.0), 200);
        assert_eq!(percentile(&[7], 99.0), 7);
        assert_eq!(percentile(&[], 50.0), 0);
        // three samples: p50 is the middle, p99 the last
        assert_eq!(percentile(&[1, 2, 3], 50.0), 2);
        assert_eq!(percentile(&[1, 2, 3], 99.0), 3);
    }

    #[test]
    fn a_row_has_the_keys_both_sides_write_in_order() {
        let row = Row::of("tick", Some(10), &[3_000_000, 1_000_000, 2_000_000]);
        let Value::Object(map) = &row.to_value() else {
            panic!("an object")
        };
        let keys: Vec<&str> = map.keys().filter_map(|key| key.as_str()).collect();
        assert_eq!(keys, ROW_KEYS);
        assert_eq!(row.samples, 3);
        assert_eq!(row.p50, 2.0);
        assert_eq!(row.p99, 3.0);
        assert_eq!(row.min, 1.0);
        assert_eq!(row.max, 3.0);
        assert_eq!(row.mean, 2.0);
    }

    #[test]
    fn an_empty_run_is_zeros_not_a_panic() {
        let row = Row::of("tick", None, &[]);
        assert_eq!(
            (row.samples, row.p50, row.max, row.mean),
            (0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn the_report_names_its_schema_and_profile() {
        let Value::Object(map) = &report(&[]) else {
            panic!("an object")
        };
        assert_eq!(map.get("schema"), Some(&Value::from(SCHEMA)));
        assert_eq!(map.get("side"), Some(&Value::from("rust")));
        assert!(map.get("profile").is_some());
    }
}
