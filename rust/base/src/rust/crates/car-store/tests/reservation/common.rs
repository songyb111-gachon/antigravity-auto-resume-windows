//! A private folder with two SQLite files and no path defaults outside the test run.
use car_machine::json::{Map, Str, Value};
use car_store::{Store, session::Links};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
pub const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
pub const NOW: f64 = 1_700_000_100.0;

pub fn scratch(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-proof-{}-{}-{name}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&folder).unwrap();
    folder
}

pub fn key(index: usize) -> String {
    format!("{:02x}", index + 1).repeat(32)
}

pub fn turn(index: usize) -> String {
    format!("0a1b2c3d-0002-7000-8000-{index:012}")
}

pub fn record(index: usize, category: &str) -> Map {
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

pub struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

pub struct Home(pub PathBuf);
impl Home {
    pub fn new(name: &str) -> Self {
        Self(scratch(name))
    }
    pub fn store(&self) -> Store {
        Store::open(&self.0, Arc::new(StdLinks)).unwrap()
    }
    pub fn raw(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.0.join("state.sqlite")).unwrap()
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
