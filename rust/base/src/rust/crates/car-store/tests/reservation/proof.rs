//! Observe the end of each statement on a real Store connection.
use crate::Store;
use crate::claims::Claim;
use crate::records::Register;
use crate::session::Links;
use car_machine::json::{Map, Str, Value};
use rusqlite::trace::{TraceEvent, TraceEventCodes};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-proof-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&folder).unwrap();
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

fn indexed(home: &Path) -> Store {
    Store::open_indexed(home, crate::Options::new(Arc::new(StdLinks))).unwrap()
}

struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

thread_local! {
    static START: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    static TIMES: std::cell::RefCell<Vec<u128>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn measure(event: TraceEvent<'_>) {
    if let TraceEvent::Profile(stmt, _) = event {
        let sql = stmt.sql();
        if sql == "BEGIN IMMEDIATE" {
            START.set(Some(Instant::now()));
        } else if sql == "COMMIT"
            && let Some(at) = START.take()
        {
            TIMES.with_borrow_mut(|times| times.push(at.elapsed().as_micros()));
        }
    }
}

#[test]
fn writer_time() {
    let folder = scratch("writer");
    let mut store = indexed(&folder);
    store.set_enabled(true, NOW).unwrap();
    let id = key(0);
    store
        .register(&record(0, "server_5xx"), NOW, &Register::default())
        .unwrap();
    for _ in 0..105 {
        store
            .connection
            .as_mut()
            .unwrap()
            .trace_v2(TraceEventCodes::SQLITE_TRACE_PROFILE, Some(measure))
            .unwrap();
        assert!(store.reserve(&id, NOW, &Claim::default()).unwrap());
        store
            .connection
            .as_mut()
            .unwrap()
            .trace_v2(TraceEventCodes::empty(), None::<fn(TraceEvent)>)
            .unwrap();
        assert!(
            store
                .release_claim(&id, "waiting_retry", "unavailable", NOW, None, "engine")
                .unwrap()
        );
    }
    TIMES.with_borrow_mut(|times| {
        assert_eq!(times.len(), 105);
        times.drain(..5);
        times.sort();
        eprintln!("writer us n=100 p50={} p95={}", times[49], times[94]);
    });
    drop(store);
    std::fs::remove_dir_all(folder).unwrap();
}

// The SQL fixtures belong to the published native Codex build.
#[cfg(not(car_product_file))]
mod native;
mod one_open_reservation;
