//! Issue #73 (maintainer, 2026-12-05, both editions): a usage limit that ends a turn after it made progress spends no link of
//! its chain (`validate::progress_link`, the claim's `priced`). The store's half, as tests/test_chain_usage_progress.py
//! holds it on the Python store: what a claim of a chain's child costs, that a claim given back returns exactly that,
//! and a chain of twelve such links that never reaches the default cap of 6 - while a usage limit after no progress, a
//! transient failure, a child whose budget was given back and a chain already at its cap each still spend or stop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_machine::json::{Map, Str, Value};
use car_policy::classify::gates::Limits;
use car_store::claims::Claim;
use car_store::records::Register;
use car_store::session::Links;
use car_store::{Options, Store};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-chainuse-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn key(index: usize) -> String {
    format!("{:02x}", index + 1).repeat(32)
}

fn turn(index: usize) -> String {
    format!("0a1b2c3d-0002-7000-8000-{index:012}")
}

fn record(index: usize, category: &str) -> Map {
    let mut map = Map::new();
    let mut put = |name: &str, value: Value| {
        map.insert(Str::new(name), value);
    };
    put("thread_id", Value::from(THREAD));
    put("turn_id", Value::from(turn(index)));
    put("completed_at", Value::Float(110.0 + index as f64));
    put("started_at", Value::Float(105.0 + index as f64));
    put("ordinal", Value::from(index as i64));
    put("interruption_id", Value::from(key(index)));
    put("reset_at", Value::Null);
    put("limit_type", Value::from("x"));
    put("uncertain", Value::Bool(false));
    put("category", Value::from(category));
    map
}

struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

fn limits(chain: f64, no_progress: f64) -> Limits {
    Limits {
        max_no_progress: no_progress,
        max_chain_continuations: chain,
        max_recovery_attempts: 4.0,
        max_chain_seconds: None,
        managed_max_recovery_attempts: None,
    }
}

/// A scratch folder, removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A store in a scratch folder, recovery on. `home` is the last field, so the store (and its open database) is
/// dropped before the folder is removed: Windows will not remove a folder with an open file in it.
struct Chain {
    store: Store,
    limits: Limits,
    home: Scratch,
}

impl Chain {
    fn new(name: &str, limits: Limits) -> Chain {
        let home = scratch(name);
        let store = Store::open_with(
            &home,
            Options {
                migrate: false,
                check: true,
                clock: Box::new(|| NOW),
                links: Arc::new(StdLinks),
            },
        )
        .expect("opens");
        store.set_enabled(true, NOW).unwrap();
        Chain {
            store,
            limits,
            home: Scratch(home),
        }
    }

    fn sql(&self, statement: &str, values: &[&dyn rusqlite::ToSql]) {
        let connection = rusqlite::Connection::open(self.home.0.join("state.sqlite")).unwrap();
        connection.execute(statement, values).unwrap();
    }

    /// Record `index`, the failure of the turn record `index - 1`'s continuation started (none for 0).
    fn register(&self, index: usize, category: &str, progress: bool, at: f64) -> bool {
        let options = Register {
            state: "waiting_poll".into(),
            next_retry_at: Some(at),
            owner_id: index.checked_sub(1).map(key),
            failed_turn_progress: if index == 0 {
                Value::Null
            } else {
                Value::Bool(progress)
            },
            limits: Some(self.limits.clone()),
            ..Register::default()
        };
        self.store
            .register(&record(index, category), at, &options)
            .unwrap()
    }

    fn claim(&self, index: usize, at: f64) -> (bool, Option<String>, Option<String>) {
        let options = Claim {
            limits: Some(self.limits.clone()),
            ..Claim::default()
        };
        self.store
            .reserve_detailed(&key(index), at, &options)
            .unwrap()
    }

    /// The claimed continuation of record `index` started turn `index + 1` and it ran: an outcome, nothing in flight.
    fn ran(&self, index: usize, at: f64) {
        // The real turn start releases the reservation. Only its outcome is synthetic.
        assert!(
            self.store
                .correlate(&key(index), &turn(index + 1), at, &Default::default())
                .unwrap()
        );
        self.sql(
            "UPDATE interruptions SET state='recovered', last_error='progress_then_turn_failed', submitted_at=?1, last_claim_at=?1, recovery_turn_id=?2, turn_started_at=?1, resumed_at=?1, first_queued_at=?1, recovery_turn_status='failed', outcome_at=?1 WHERE interruption_id=?3",
            &[&at, &turn(index + 1), &key(index)],
        );
    }

    fn row(&self, index: usize) -> Map {
        self.store.get(&key(index)).unwrap().expect("the record")
    }

    fn number(&self, index: usize, field: &str) -> i64 {
        match self.row(index).get(field) {
            Some(Value::Int(found)) => found.to_string().parse().unwrap(),
            other => panic!("{field}: {other:?}"),
        }
    }

    fn text(&self, index: usize, field: &str) -> String {
        match self.row(index).get(field) {
            Some(Value::Str(found)) => found.as_str().expect("text").to_owned(),
            other => panic!("{field}: {other:?}"),
        }
    }

    /// Records 0..=hops of one chain: each continuation claimed, run, and failed as `category` (`progress` its turn's).
    /// Stops at a record born stopped or a refused claim; returns how many claims were granted.
    fn run(&self, category: &str, progress: bool, hops: usize) -> usize {
        let mut at = NOW;
        assert!(self.register(0, category, false, at));
        let mut claims = 0;
        for index in 0..hops {
            at += 1000.0;
            if !self.claim(index, at).0 {
                break;
            }
            claims += 1;
            self.ran(index, at + 10.0);
            assert!(self.register(index + 1, category, progress, at + 20.0));
            if self.text(index + 1, "state") != "waiting_poll" {
                break;
            }
        }
        claims
    }
}

#[test]
fn a_usage_chain_that_makes_progress_passes_the_default_cap_and_keeps_recovering() {
    let chain = Chain::new("progress", limits(6.0, 3.0));
    assert_eq!(chain.run("usage_limit", true, 12), 12);
    for index in 0..=12 {
        assert_eq!(
            chain.number(index, "chain_continuations"),
            1,
            "record {index}"
        );
        assert_eq!(
            chain.number(index, "no_progress_count"),
            0,
            "record {index}"
        );
    }
    assert_eq!(chain.text(12, "state"), "waiting_poll");
    assert_eq!(
        chain.claim(12, NOW + 20_000.0),
        (true, None, None),
        "and the thirteenth goes too"
    );
    assert_eq!(chain.number(12, "chain_continuations"), 1);
}

#[test]
fn a_usage_limit_after_no_progress_still_spends_a_link() {
    let chain = Chain::new("no-progress", limits(3.0, 10.0));
    assert_eq!(chain.run("usage_limit", false, 12), 3);
    let counts: Vec<i64> = (0..=3)
        .map(|index| chain.number(index, "chain_continuations"))
        .collect();
    assert_eq!(counts, [1, 2, 3, 3]);
    assert_eq!(chain.text(3, "state"), "retry_budget_exhausted");
    assert_eq!(chain.text(3, "last_error"), "chain_cap");
}

#[test]
fn a_transient_failure_after_progress_still_spends_a_link() {
    let chain = Chain::new("transient", limits(3.0, 10.0));
    assert_eq!(chain.run("server_5xx", true, 12), 3);
    assert_eq!(chain.text(3, "last_error"), "chain_cap");
    assert_eq!(chain.number(2, "chain_continuations"), 3);
}

#[test]
fn the_no_progress_budget_still_stops_a_usage_run_that_does_nothing() {
    let chain = Chain::new("budget", limits(10.0, 3.0));
    assert_eq!(chain.run("usage_limit", false, 12), 3);
    assert_eq!(chain.text(3, "state"), "no_progress_exhausted");
    assert_eq!(chain.text(3, "last_error"), "no_progress_budget");
}

#[test]
fn a_chain_at_its_cap_from_other_failures_stays_blocked() {
    let chain = Chain::new("at-cap", limits(3.0, 10.0));
    assert_eq!(chain.run("server_5xx", true, 2), 2);
    // The third transient continuation spends the last link; its turn moves on and hits a usage limit.
    assert!(chain.claim(2, NOW + 5000.0).0);
    chain.ran(2, NOW + 5010.0);
    assert!(chain.register(3, "usage_limit", true, NOW + 5020.0));
    assert_eq!(chain.text(3, "state"), "retry_budget_exhausted");
    assert_eq!(chain.text(3, "last_error"), "chain_cap");
    assert_eq!(chain.number(3, "chain_continuations"), 3);
    // And a child at the cap in a waiting state is refused at the claim, whatever its failed turn did.
    chain.sql(
        "UPDATE interruptions SET state='waiting_poll', last_error=NULL WHERE interruption_id=?1",
        &[&key(3)],
    );
    assert_eq!(
        chain.claim(3, NOW + 6000.0),
        (false, Some("chain_budget".into()), Some("chain_cap".into()))
    );
    assert_eq!(chain.number(3, "chain_continuations"), 3);
}

#[test]
fn a_release_gives_back_exactly_what_the_claim_spent() {
    for (progress, spent) in [(true, 0), (false, 1)] {
        let chain = Chain::new("release", limits(6.0, 10.0));
        assert_eq!(chain.run("usage_limit", progress, 1), 1);
        assert_eq!(chain.number(1, "chain_continuations"), 1);
        assert!(chain.claim(1, NOW + 3000.0).0);
        assert_eq!(
            chain.number(1, "chain_continuations"),
            1 + spent,
            "progress {progress}"
        );
        assert!(
            chain
                .store
                .release_claim(
                    &key(1),
                    "waiting_poll",
                    "released_before_send",
                    NOW + 3001.0,
                    None,
                    "engine"
                )
                .unwrap()
        );
        assert_eq!(chain.number(1, "chain_continuations"), 1);
    }
}

#[test]
fn a_child_whose_budget_was_given_back_spends_a_link_again() {
    let chain = Chain::new("restored", limits(6.0, 10.0));
    assert_eq!(chain.run("usage_limit", true, 1), 1);
    // Give attempts back zeroes the child's counters: its count no longer says what its failed turn did.
    chain.sql(
        "UPDATE interruptions SET chain_continuations=0, budget_resets=budget_resets+1 WHERE interruption_id=?1",
        &[&key(1)],
    );
    assert!(chain.claim(1, NOW + 3000.0).0);
    assert_eq!(chain.number(1, "chain_continuations"), 1);
}

/// STANDARDS A21, "recoveries in a row with no progress" (the maintainer, 2026-12-27): a turn that made progress starts the
/// count over, so two turns with nothing, one that worked and two more with nothing are not four in a row; three are.
#[test]
fn progress_starts_the_no_progress_count_over() {
    let chain = Chain::new("in-a-row", limits(10.0, 3.0));
    let mut at = NOW;
    assert!(chain.register(0, "server_5xx", false, at));
    let mut counts = Vec::new();
    for (index, progress) in [false, false, true, false, false, false]
        .into_iter()
        .enumerate()
    {
        at += 1000.0;
        // Four attempts belong to one interruption's chain as well; they are not what is asked here.
        chain.sql(
            "UPDATE interruptions SET recovery_attempts=0 WHERE interruption_id=?1",
            &[&key(index)],
        );
        assert!(chain.claim(index, at).0, "record {index}");
        chain.ran(index, at + 10.0);
        assert!(chain.register(index + 1, "server_5xx", progress, at + 20.0));
        counts.push(chain.number(index + 1, "no_progress_count"));
    }
    assert_eq!(counts, [1, 2, 0, 1, 2, 3]);
    assert_eq!(chain.text(6, "state"), "no_progress_exhausted");
    assert_eq!(chain.text(6, "last_error"), "no_progress_budget");
}

/// The link a usage limit after progress does not spend, where the parent's own count was not 0: the child's 0 says
/// progress (v0.6.29), and so does the parent's count kept (a row of v0.6.27 or v0.6.28); one more than it says none.
#[test]
fn a_usage_limit_after_progress_spends_no_link_whatever_its_parent_counted() {
    for (child, spent) in [(0, 0), (2, 0), (3, 1)] {
        let chain = Chain::new("parent-counted", limits(6.0, 10.0));
        assert_eq!(chain.run("usage_limit", false, 2), 2);
        assert_eq!(chain.number(2, "no_progress_count"), 2);
        assert!(chain.claim(2, NOW + 5000.0).0);
        chain.ran(2, NOW + 5010.0);
        assert!(chain.register(3, "usage_limit", child != 3, NOW + 5020.0));
        if child == 2 {
            chain.sql(
                "UPDATE interruptions SET no_progress_count=2 WHERE interruption_id=?1",
                &[&key(3)],
            );
        }
        assert_eq!(chain.number(3, "no_progress_count"), child);
        let before = chain.number(3, "chain_continuations");
        assert!(chain.claim(3, NOW + 6000.0).0);
        assert_eq!(
            chain.number(3, "chain_continuations"),
            before + spent,
            "child {child}"
        );
        assert!(
            chain
                .store
                .release_claim(
                    &key(3),
                    "waiting_poll",
                    "released_before_send",
                    NOW + 6001.0,
                    None,
                    "engine"
                )
                .unwrap()
        );
        assert_eq!(chain.number(3, "chain_continuations"), before);
    }
}
