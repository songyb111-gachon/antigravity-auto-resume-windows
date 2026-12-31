//! The local evidence's statement field as a person sees it (v0.6.27 beta, seat nu2; NARROW-TRY-DESIGN section 3):
//! a narrowed capability's statement gains `local` beside `check` only in a world that keeps local evidence and only
//! where that evidence holds a record of one of its routes on the Codex in force (or cannot be read). Every other
//! statement - every world of v0.6.26, every capability with nothing seen - is the tag's key for key.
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
        "car-v0627-nu2-statement-{case}-{}",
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
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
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

fn statement(shared: &Shared, id: &str) -> Value {
    let definition = shared.enter(|runtime| runtime.registry.get(id).expect("shipped").clone());
    shared.enter(|runtime| {
        runtime
            .arming()
            .statement(&definition, Some("en"))
            .expect("the catalogs are UTF-8")
    })
}

/// Three verified readings of keep_going's plan on `engine`.
fn kept(engine: &str) -> Proofs {
    let proof = car_adv::engine::localproof::LocalProof::new(Box::new(
        car_adv::engine::localproof::MemoryFile::default(),
    ));
    for at in 0..3 {
        assert!(proof.record_outcome(
            Route::KeepGoingFullCount,
            engine,
            Outcome::Verified,
            T0 + f64::from(at)
        ));
    }
    proof.proofs(T0 + 3.0)
}

/// Every shipped capability's statement in a world that keeps no evidence, and in one whose evidence holds nothing for
/// the Codex in force: the same, key for key, with no `local`.
#[test]
fn nothing_seen_is_v0626s_statement_key_for_key() {
    let base = home("none");
    let ids: Vec<String> = car_adv_policy::registry::definitions()
        .into_iter()
        .map(|definition| definition.id)
        .collect();
    let plain = runtime(&base, &world(Some(ENGINE), None), Table::new());
    let empty = runtime(
        &home("empty"),
        &world(Some(ENGINE), Some(Some(Proofs::default()))),
        Table::new(),
    );
    let elsewhere = runtime(
        &home("elsewhere"),
        &world(Some(ENGINE), Some(Some(kept(OLDER)))),
        Table::new(),
    );
    let unknown_engine = runtime(
        &home("noengine"),
        &world(None, Some(Some(kept(ENGINE)))),
        Table::new(),
    );
    let plain_unknown = runtime(&home("plainnoengine"), &world(None, None), Table::new());
    for id in &ids {
        let tag = statement(&plain, id);
        assert_eq!(get(&tag, "local"), None, "{id}");
        assert_eq!(statement(&empty, id), tag, "{id}: an empty file");
        assert_eq!(
            statement(&elsewhere, id),
            tag,
            "{id}: another engine's record"
        );
        assert_eq!(
            statement(&unknown_engine, id),
            statement(&plain_unknown, id),
            "{id}: the engine cannot be told"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_record_on_the_engine_in_force_shows_beside_the_check_and_nowhere_else() {
    let base = home("record");
    let seen = world(Some(ENGINE), Some(Some(kept(ENGINE))));
    let shared = runtime(&base, &seen, Table::new());
    let plain = runtime(
        &home("record-plain"),
        &world(Some(ENGINE), None),
        Table::new(),
    );
    let said = statement(&shared, "keep_going");
    let local = get(&said, "local").expect("local").clone();
    assert_eq!(get(&local, "engine"), Some(&Value::from(ENGINE)));
    assert_eq!(get(&local, "readable"), Some(&Value::Bool(true)));
    let Some(Value::Array(routes)) = get(&local, "routes") else {
        panic!("{local:?}")
    };
    assert_eq!(routes.len(), 1);
    assert_eq!(
        get(&routes[0], "route"),
        Some(&Value::from("keep_going.full_count"))
    );
    assert_eq!(get(&routes[0], "wide"), Some(&Value::Bool(true)));
    assert_eq!(
        get(&routes[0], "because"),
        Some(&Value::from("verified_here"))
    );
    // Everything else of the statement is the tag's.
    let mut without = said.clone();
    if let Value::Object(map) = &mut without {
        map.shift_remove("local");
    }
    assert_eq!(without, statement(&plain, "keep_going"));
    // The other capabilities have nothing seen: no field.
    for id in [
        "reset_credit",
        "parallel_dispatch",
        "goal_continuation",
        "crash_restart",
    ] {
        assert_eq!(get(&statement(&shared, id), "local"), None, "{id}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_fail_on_the_engine_in_force_is_shown_narrow_and_one_made_elsewhere_lets_the_record_decide() {
    let here = runtime(
        &home("failhere"),
        &world(Some(ENGINE), Some(Some(kept(ENGINE)))),
        table(&[(Measurement::Mk, Verdict::Fail, ENGINE)]),
    );
    let local = get(&statement(&here, "keep_going"), "local")
        .expect("local")
        .clone();
    let Some(Value::Array(routes)) = get(&local, "routes") else {
        panic!("{local:?}")
    };
    assert_eq!(get(&routes[0], "standing"), Some(&Value::from("fail_here")));
    assert_eq!(get(&routes[0], "wide"), Some(&Value::Bool(false)));
    let older = runtime(
        &home("failolder"),
        &world(Some(ENGINE), Some(Some(kept(ENGINE)))),
        table(&[(Measurement::Mk, Verdict::Fail, OLDER)]),
    );
    let local = get(&statement(&older, "keep_going"), "local")
        .expect("local")
        .clone();
    let Some(Value::Array(routes)) = get(&local, "routes") else {
        panic!("{local:?}")
    };
    assert_eq!(
        get(&routes[0], "standing"),
        Some(&Value::from("fail_elsewhere"))
    );
    assert_eq!(get(&routes[0], "wide"), Some(&Value::Bool(true)));
}

#[test]
fn an_unreadable_file_is_said_on_every_narrowed_capability_and_opens_nothing() {
    let shared = runtime(
        &home("unreadable"),
        &world(Some(ENGINE), Some(None)),
        Table::new(),
    );
    for route in car_adv_policy::proof::ROUTES {
        let local = get(&statement(&shared, route.capability), "local")
            .unwrap_or_else(|| panic!("{}", route.capability))
            .clone();
        assert_eq!(get(&local, "readable"), Some(&Value::Bool(false)));
    }
    let local = get(&statement(&shared, "keep_going"), "local")
        .unwrap()
        .clone();
    let Some(Value::Array(routes)) = get(&local, "routes") else {
        panic!("{local:?}")
    };
    assert_eq!(get(&routes[0], "because"), Some(&Value::from("unreadable")));
    assert_eq!(get(&statement(&shared, "crash_restart"), "local"), None);
}
