//! Diagnostics' `local_proof` rows (v0.6.27 beta.6, seat localproof; NARROW-TRY-DESIGN section 3: "Diagnostics: one
//! `local_proof` row per capability; the export carries the counts"): the status the Dashboard's Diagnostics page reads
//! and the export's `diagnostics` carry the same map - one entry per narrowed capability the registry offers, with what
//! this PC proved of it on the Codex in force - only in a world that keeps local evidence and only where something was
//! ever seen (or the record cannot be read). Every other status and export - every world of v0.6.26, an installation
//! that never took one of these routes - is the tag's key for key.
//!
//! The runtime is car-adv's real one over a scratch home (no Codex, no registry, no network); the world is the test's
//! `Edges`, which says what the evidence holds (`local_proofs`; the product's reads `localproof.json`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::measured::Table;
use car_adv_policy::proof::{Outcome, Proofs, Route};
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Point;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const OLDER: &str = "codex-cli 0.167.0-alpha.3.2";

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

fn get<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(name),
        _ => None,
    }
}

/// The world: the view's engine, and what the evidence holds (None: a world that keeps none; Some(None): unreadable).
struct World {
    engine: Option<String>,
    seen: Mutex<Option<Option<Proofs>>>,
}

impl World {
    fn view(&self) -> Value {
        let engine = match &self.engine {
            Some(version) => object(&[
                ("found", Value::Bool(true)),
                ("version", Value::from(version.as_str())),
            ]),
            None => object(&[("found", Value::Bool(false))]),
        };
        object(&[
            ("status", Value::from("ok")),
            ("engine", engine),
            ("capabilities", Value::Object(Map::new())),
        ])
    }
}

struct TestEdges(Arc<World>);

impl Edges for TestEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Ok(self.0.view())
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _: Option<&str>) -> Result<Table, Unavailable> {
        Ok(Table::new())
    }
    fn checked_for(
        &self,
        _: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        vec![Point::Gates, Point::Sender, Point::Unloaded]
    }
    fn hook_follow(&self, _: bool) {}
    fn power_tasks_follow(&self, _: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _: &std::collections::BTreeMap<String, std::collections::BTreeMap<OptionKey, i64>>,
        _: &[i64],
    ) -> (Option<String>, Option<String>) {
        (None, None)
    }
    fn usage_previews(&self, _: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _: &Value) -> Option<String> {
        None
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
    fn local_proofs(&self) -> Option<Option<Proofs>> {
        lock(&self.0.seen).clone()
    }
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

struct Counter(Mutex<u64>);

impl car_adv_store::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = lock(&self.0);
        *held += 1;
        let width = count * 2;
        let padded = format!("{:0>width$x}", *held);
        padded[padded.len() - width..].to_owned()
    }
}

fn locales() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
}

fn home(case: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "car-v0627-localproof-diag-{case}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("scratch home");
    base
}

fn paths_of(base: &Path) -> car_config::Paths {
    let home = base.to_string_lossy().into_owned();
    car_config::Paths::new(
        Some(&home),
        &home,
        &|_| None,
        car_config::Os::here(false, Arc::new(NoLinks)),
    )
    .expect("paths")
}

fn table(rows: &[(Measurement, Verdict, &str)]) -> Table {
    rows.iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

fn runtime(base: &Path, world: &Arc<World>, measured: Table) -> Arc<Shared> {
    runtime_without(base, world, measured, &[])
}

/// The runtime with every shipped capability but `hidden` (a build's table that does not let them out).
fn runtime_without(
    base: &Path,
    world: &Arc<World>,
    measured: Table,
    hidden: &[&str],
) -> Arc<Shared> {
    let offered: Vec<CapabilityDef> = car_adv_policy::registry::definitions()
        .into_iter()
        .filter(|definition| !hidden.contains(&definition.id.as_str()))
        .collect();
    let registry = Arc::new(Registry::new(offered).expect("registry"));
    let options = Options {
        registry,
        clock: Arc::new(|| T0),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: {
            let world = Arc::clone(world);
            Some(Arc::new(move || Ok(world.view())))
        },
        measured: Some(Arc::new(move || Ok(measured.clone()))),
        live: None,
        catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
        edges: Box::new(TestEdges(Arc::clone(world))),
        maker: Arc::new(|_: &CapabilityDef, _: &car_config::Paths| None),
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    Shared::new(paths_of(base), options)
}

fn world(engine: Option<&str>, seen: Option<Option<Proofs>>) -> Arc<World> {
    Arc::new(World {
        engine: engine.map(str::to_owned),
        seen: Mutex::new(seen),
    })
}

fn status(shared: &Shared) -> Map {
    shared.enter(|runtime| car_adv_control::surfaces::status(runtime).expect("status"))
}

fn diagnostics(shared: &Shared) -> Map {
    shared.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime))
}

/// keep_going: three verified and one unknown on the engine in force, the unknown last; subagent_parent: one
/// contradicted; prompt_queue: two verified on an older engine only.
fn seen() -> Proofs {
    let proof = car_adv::engine::localproof::LocalProof::new(Box::new(
        car_adv::engine::localproof::MemoryFile::default(),
    ));
    let mut at = T0 - 600.0;
    let mut add = |route: Route, engine: &str, outcome: Outcome| {
        at += 1.0;
        assert!(proof.record_outcome(route, engine, outcome, at));
    };
    for outcome in [
        Outcome::Verified,
        Outcome::Verified,
        Outcome::Verified,
        Outcome::Unknown,
    ] {
        add(Route::KeepGoingFullCount, ENGINE, outcome);
    }
    add(Route::SubagentFollowUp, ENGINE, Outcome::Contradicted);
    add(Route::PromptQueueAfterTurn, OLDER, Outcome::Verified);
    add(Route::PromptQueueAfterTurn, OLDER, Outcome::Verified);
    proof.proofs(T0)
}

fn entries(proved: &Value) -> Vec<Value> {
    match get(proved, "capabilities") {
        Some(Value::Array(entries)) => entries.clone(),
        other => panic!("{other:?}"),
    }
}

fn entry(proved: &Value, capability: &str) -> Value {
    entries(proved)
        .into_iter()
        .find(|each| get(each, "capability") == Some(&Value::from(capability)))
        .unwrap_or_else(|| panic!("{capability} in {proved:?}"))
}

fn int(number: i64) -> Value {
    Value::from(number)
}

#[test]
fn a_world_that_keeps_no_evidence_or_has_seen_nothing_carries_no_key() {
    for (case, seen) in [("none", None), ("empty", Some(Some(Proofs::default())))] {
        let base = home(case);
        let shared = runtime(&base, &world(Some(ENGINE), seen), Table::new());
        assert_eq!(status(&shared).get("local_proof"), None, "{case}: status");
        assert_eq!(
            diagnostics(&shared).get("local_proof"),
            None,
            "{case}: export"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn the_status_and_the_export_carry_the_same_counts_one_entry_a_capability() {
    let base = home("seen");
    let shared = runtime(
        &base,
        &world(Some(ENGINE), Some(Some(seen()))),
        Table::new(),
    );
    let shown = status(&shared);
    let proved = shown
        .get("local_proof")
        .expect("the status carries it")
        .clone();
    assert_eq!(
        Some(&proved),
        diagnostics(&shared).get("local_proof"),
        "the export's counts, whole"
    );
    assert_eq!(get(&proved, "engine"), Some(&Value::from(ENGINE)));
    assert_eq!(get(&proved, "readable"), Some(&Value::Bool(true)));
    let names: Vec<Value> = entries(&proved)
        .iter()
        .map(|each| get(each, "capability").cloned().unwrap_or(Value::Null))
        .collect();
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique, names, "one entry a capability");
    assert!(
        !names.contains(&Value::from("goal_continuation")),
        "its tries have their own card"
    );
    // Seat b6fix: nothing records the account switch or parallel workers, so neither the status nor the export names
    // them ("none yet" of them would be false).
    for absent in ["account_switch", "parallel_dispatch"] {
        assert!(!names.contains(&Value::from(absent)), "{absent}: {names:?}");
    }
    let keep = entry(&proved, "keep_going");
    assert_eq!(get(&keep, "verified"), Some(&int(3)));
    assert_eq!(get(&keep, "unknown"), Some(&int(1)));
    assert_eq!(get(&keep, "contradicted"), Some(&int(0)));
    assert_eq!(get(&keep, "last"), Some(&Value::from("unknown")));
    assert_eq!(get(&keep, "last_at"), Some(&Value::Float(T0 - 596.0)));
    assert_eq!(
        get(&keep, "wide"),
        Some(&Value::Bool(false)),
        "the unknown closed it"
    );
    let sub = entry(&proved, "subagent_parent");
    assert_eq!(get(&sub, "contradicted"), Some(&int(1)));
    assert_eq!(get(&sub, "last"), Some(&Value::from("contradicted")));
    // Another engine's records are not this one's: none yet.
    let queue = entry(&proved, "prompt_queue");
    assert_eq!(get(&queue, "verified"), Some(&int(0)));
    assert_eq!(get(&queue, "last"), Some(&Value::Null));
    // Content-free: an engine's version, names, counts, words and a time.
    let said =
        car_machine::json::to_string(&proved, &car_machine::json::Options::new()).expect("json");
    for never in [
        "thread",
        "conversation",
        "key",
        "pending",
        "path",
        "\\\\",
        "Users",
    ] {
        assert!(!said.contains(never), "{never} in {said}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_capability_the_build_does_not_offer_is_never_named() {
    let base = home("hidden");
    let shared = runtime_without(
        &base,
        &world(Some(ENGINE), Some(Some(seen()))),
        Table::new(),
        &["account_switch", "keep_going"],
    );
    let proved = status(&shared)
        .get("local_proof")
        .expect("local_proof")
        .clone();
    let said =
        car_machine::json::to_string(&proved, &car_machine::json::Options::new()).expect("json");
    assert!(!said.contains("account_switch"), "{said}");
    assert!(!said.contains("keep_going"), "{said}");
    assert!(said.contains("subagent_parent"), "{said}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_unreadable_record_is_said_with_no_counts_and_a_fail_here_is_read_as_the_statement_reads_it() {
    let base = home("unreadable");
    let shared = runtime(&base, &world(Some(ENGINE), Some(None)), Table::new());
    let proved = diagnostics(&shared)
        .get("local_proof")
        .expect("local_proof")
        .clone();
    assert_eq!(get(&proved, "readable"), Some(&Value::Bool(false)));
    assert!(entries(&proved).is_empty());
    assert_eq!(status(&shared).get("local_proof"), Some(&proved));
    let _ = std::fs::remove_dir_all(&base);
    let failed = home("failhere");
    let shared = runtime(
        &failed,
        &world(Some(ENGINE), Some(Some(seen()))),
        table(&[(Measurement::Mk, Verdict::Fail, ENGINE)]),
    );
    let keep = entry(
        status(&shared).get("local_proof").expect("local_proof"),
        "keep_going",
    );
    assert_eq!(get(&keep, "standing"), Some(&Value::from("fail_here")));
    assert_eq!(get(&keep, "because"), Some(&Value::from("failed_here")));
    let _ = std::fs::remove_dir_all(&failed);
}
