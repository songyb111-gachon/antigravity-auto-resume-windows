//! Private calls, waits and claim bookkeeping under the same turn as the public plug.
//! These tests live outside the shipped tree and compile as children of runtime.
mod arming_r8_tests;
mod r8_claim;
mod r8_codes;
mod r8_latency;
mod r8_turn;

use super::Options;
use crate::capabilities::{Binding, Code, Maker, Raised, Said, Spoke};
use crate::measured::Table;
use crate::plug::AdvancedPlug;
use crate::registry;
use crate::seam::{Edges, Unavailable};
use crate::statement::Catalogs;
use crate::vocabulary::{AutoResult, Measurement, OptionKey};
use car_machine::json::{Map, Value};
use car_policy::plug::{Ledger, Plug, Point, View};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const NOW: f64 = 1_800_000_000.0;
const ID: &str = "headless_run";

struct Counter(Mutex<u64>);

impl crate::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

/// Nothing of the machine: no view, no measurement, nothing follows.
struct NoEdges;

impl Edges for NoEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _engine: Option<&str>) -> Result<Table, Unavailable> {
        Ok(Table::new())
    }
    fn checked_for(
        &self,
        _engine: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        Vec::new()
    }
    fn hook_follow(&self, _armed: bool) {}
    fn power_tasks_follow(&self, _armed: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _key: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _values: &std::collections::BTreeMap<String, std::collections::BTreeMap<OptionKey, i64>>,
        _windows: &[i64],
    ) -> (Option<String>, Option<String>) {
        (None, None)
    }
    fn usage_previews(&self, _now: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _words: &Value) -> Option<String> {
        None
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
}

struct NoView;

impl View for NoView {}

struct Home(std::path::PathBuf);
impl Home {
    fn new(case: &str) -> Self {
        // Two tests of one program may name the same case and run at once.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let one = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("car-v0629-r8-{case}-{}-{one}", std::process::id()));
        std::fs::create_dir(&dir).expect("fresh scratch home");
        Self(dir)
    }

    fn plug(&self, maker: Arc<Maker>) -> AdvancedPlug {
        let os = || car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let path = self.0.to_string_lossy();
        let paths = car_config::Paths::new(Some(&path), &path, &|_| None, os()).unwrap();
        AdvancedPlug::new(
            paths,
            Box::new(move || Options {
                registry: Arc::new(registry::shipped(false).unwrap()),
                clock: Arc::new(|| NOW),
                policy: Arc::new(|| Ok(crate::policy::none())),
                view: Some(Arc::new(|| Ok(Value::Object(Map::new())))),
                measured: Some(Arc::new(|| Ok(Table::new()))),
                live: None,
                catalogs: catalogs(),
                edges: Box::new(NoEdges),
                maker: maker.clone(),
                tokens: Arc::new(Counter(Mutex::new(0))),
                log: None,
                auto_check: None,
            }),
            Box::new(os),
        )
    }

    fn plain(&self) -> AdvancedPlug {
        self.plug(Arc::new(|_, _| Some(Box::new(Empty))))
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn catalogs() -> Catalogs {
    Catalogs::new(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src/codex_auto_resume_advanced/locales"),
        Box::new(|| "en".to_owned()),
    )
}

struct Empty;
impl Code for Empty {}
struct Absent;
impl Ledger for Absent {}
