//! REVIEW-adv F1 (REVIEW-int5b S1 again, through the plug): core's claim holds BEGIN IMMEDIATE on a connection the
//! advanced state is attached to (advanced.sqlite is reserved with it) and asks the plug (`claim_ledger`), while another
//! thread is inside a plug call (`surface`: the tray's move of the ceiling, `advanced_ceiling`) whose state write waits
//! for that very reservation. The tag: the claim answers at once and the other write lands once the claim commits.
//!
//! Shared by `advportfix`'s `gil` case and `tests/review7_attach.rs` (`#[path]`). Every path is the caller's scratch home.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use car_adv::capabilities::Code;
use car_adv::plug::AdvancedPlug;
use car_adv::runtime::Options;
use car_adv_machine::jsonx::object;
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey};
use car_adv_policy::measured::Table;
use car_adv_policy::registry;
use car_adv_policy::registry::CapabilityDef;
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Value};
use car_policy::plug::{Answer, Ledger, Plug, Point, Surface};

pub const NOW: f64 = 1_800_000_000.0;
const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

#[derive(Debug)]
pub struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

pub struct Counter(pub Mutex<u64>);

impl car_adv_store::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

/// Nothing of the machine: no view but the one handed in, no measurement, nothing follows.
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

/// core's connection as the plug's ledger is handed it: SQLite's own handle.
struct CoreLedger<'a>(&'a rusqlite::Connection);

impl Ledger for CoreLedger<'_> {
    fn lend(&mut self, with: &mut dyn FnMut(&dyn std::any::Any)) -> bool {
        with(self.0);
        true
    }
}

/// The plug over `home` as the tag's `AdvancedPlug(paths, registry=REGISTRY, clock=..., policy=NONE, view=...)`.
pub fn plug(home: &Path) -> AdvancedPlug {
    plug_with(home, Arc::new(|| NOW))
}

/// The same plug on the caller's clock (seat fix72: advtime's anchor case moves its clock).
pub fn plug_with(home: &Path, clock: car_adv::runtime::ClockSource) -> AdvancedPlug {
    let text = home.to_string_lossy().into_owned();
    let paths = car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths");
    let options = move || Options {
        registry: Arc::new(registry::shipped(false).expect("the shipped registry")),
        clock: Arc::clone(&clock),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: Some(Arc::new(|| Ok(Value::Object(Map::new())))),
        measured: Some(Arc::new(|| Ok(Table::new()))),
        live: None,
        catalogs: Catalogs::new(String::new(), Box::new(|| "en".to_owned())),
        edges: Box::new(NoEdges),
        maker: Arc::new(
            |_: &CapabilityDef, _: &car_config::Paths| -> Option<Box<dyn Code>> { None },
        ),
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    AdvancedPlug::new(
        paths,
        Box::new(options),
        Box::new(|| car_config::Os::here(false, Arc::new(Links))),
    )
}

fn ceiling(hourly: i64, generation: &Value) -> Value {
    object([
        ("command", "advanced-ceiling".into()),
        (
            "argument",
            object([
                ("global_hourly", hourly.into()),
                ("generation", generation.clone()),
            ]),
        ),
    ])
}

fn said<T: Into<Value>>(answer: Result<Answer<T>, car_policy::plug::HookFailed>) -> Value {
    match answer {
        Ok(Answer::Is(found)) => found.into(),
        Ok(Answer::Defer) => "DEFER".into(),
        Err(_) => "raised".into(),
    }
}

/// The scenario; what each side answered: the claim's answer, whether it came at once, the other write's answer and
/// the ceiling the state holds after both.
pub fn run(home: &Path) -> Value {
    let plug = Arc::new(plug(home));
    let generation = |plug: &AdvancedPlug| {
        plug.runtime()
            .enter(|runtime| runtime.state.meta())
            .map(|meta| car_adv_store::state::sql::get(&meta, "generation").clone())
            .unwrap_or(Value::Null)
    };
    let first = generation(&plug);
    let made = said(plug.surface(Surface::Bridge, &ceiling(5, &first)));
    let core = rusqlite::Connection::open(home.join("core.sqlite")).expect("core's connection");
    core.busy_timeout(Duration::from_secs(10))
        .expect("core's timeout");
    let attached = plug
        .runtime()
        .enter(|runtime| runtime.state.attach(&core))
        .unwrap_or(false);
    core.execute_batch("BEGIN IMMEDIATE").expect("core's claim");
    let next = generation(&plug);
    let writer = {
        let plug = Arc::clone(&plug);
        std::thread::spawn(move || said(plug.surface(Surface::Bridge, &ceiling(4, &next))))
    };
    std::thread::sleep(Duration::from_millis(300));
    let record = object([
        ("interruption_id", KEY.into()),
        ("thread_id", THREAD.into()),
        ("state", "waiting".into()),
        ("category", "usage_limit".into()),
    ]);
    let started = Instant::now();
    let claimed = match plug.claim_ledger(&mut CoreLedger(&core), &record, NOW, &[]) {
        Ok(Answer::Is(word)) => Value::from(word.as_str()),
        Ok(Answer::Defer) => "DEFER".into(),
        Err(_) => "raised".into(),
    };
    let waited = started.elapsed();
    core.execute_batch("COMMIT").expect("core's commit");
    let written = writer.join().unwrap_or_else(|_| "panicked".into());
    let after = plug
        .runtime()
        .enter(|runtime| runtime.state.meta())
        .map(|meta| car_adv_store::state::sql::get(&meta, "global_hourly").clone())
        .unwrap_or(Value::Null);
    plug.runtime().enter(|runtime| runtime.state.close());
    drop(core);
    object([
        ("made", made),
        ("attached", Value::Bool(attached)),
        ("claim", claimed),
        (
            "claim_came",
            if waited < Duration::from_secs(2) {
                "at once"
            } else {
                "late"
            }
            .into(),
        ),
        ("write", written),
        ("global_hourly", after),
    ])
}
