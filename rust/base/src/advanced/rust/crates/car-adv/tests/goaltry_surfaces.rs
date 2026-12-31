//! #70's Goal try as a person sees it (v0.6.27 beta, seat GF3; GOAL-FALLBACK-DESIGN 2.4, 2.5 and 4): goal_continuation's
//! statement and listing warn of M2b as a part and say what the tries came to on the Codex in force (`tried`), and
//! Diagnostics carries the per-engine counts (`goal_tries`) - content-free, an engine's version and numbers only.
//!
//! The runtime is car-adv's real one over a scratch home (no Codex, no registry, no network); the world is the test's
//! `Edges`, which says whether it can try (`goal_try`, the product's answers true) and what the tries came to
//! (`goal_tries`, the product's reads `goaltries.json`). A world that cannot try is v0.6.26's: nothing here differs there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::arming::ArmRequest;
use car_adv_policy::measured::Table;
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_adv_policy::try_result::{Came, Results, WINDOW_SECONDS};
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Point;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.168.0-alpha.2";
const OTHER: &str = "codex-cli 0.167.0-alpha.3.2";
const GOAL: &str = "goal_continuation";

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

fn words(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|each| match each {
                Value::Str(text) => text.as_str().map(str::to_owned),
                Value::Object(map) => match map.get("warning") {
                    Some(Value::Str(text)) => text.as_str().map(str::to_owned),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The test's world: the view's engine (None: Codex cannot be told), whether it can try, what the tries came to.
struct World {
    engine: Option<String>,
    can_try: bool,
    tries: Mutex<Vec<Results>>,
}

impl World {
    fn view(&self) -> Value {
        let mut capabilities = Map::new();
        for name in ["not_loaded_recovery", "loaded_state_detection"] {
            capabilities.insert(
                name.into(),
                object(&[
                    ("state", Value::from("COMPATIBLE")),
                    ("reason", Value::from("local_checks_passed")),
                ]),
            );
        }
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
            ("capabilities", Value::Object(capabilities)),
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
    fn goal_try(&self) -> bool {
        self.0.can_try
    }
    fn goal_tries(&self) -> Vec<Results> {
        lock(&self.0.tries).clone()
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

/// A scratch home of the case's own.
fn home(case: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "car-v0627-gf3-surfaces-{case}-{}",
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

/// A measured table: each (measurement, verdict, the Codex it was made on).
fn table(rows: &[(Measurement, Verdict, &str)]) -> Table {
    rows.iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

/// The real runtime over `base`, every shipped capability in its registry, the world and the table given.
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

fn world(engine: Option<&str>, can_try: bool) -> Arc<World> {
    Arc::new(World {
        engine: engine.map(str::to_owned),
        can_try,
        tries: Mutex::new(Vec::new()),
    })
}

fn definition(shared: &Shared, id: &str) -> CapabilityDef {
    shared.enter(|runtime| runtime.registry.get(id).expect("shipped").clone())
}

fn statement(shared: &Shared, id: &str) -> Value {
    let definition = definition(shared, id);
    shared.enter(|runtime| {
        runtime
            .arming()
            .statement(&definition, Some("en"))
            .expect("the catalogs are UTF-8")
    })
}

fn listed(shared: &Shared, id: &str) -> Value {
    let listing = shared.enter(|runtime| runtime.arming().listing());
    match get(&listing, "capabilities") {
        Some(Value::Array(items)) => items
            .iter()
            .find(|each| get(each, "id") == Some(&Value::from(id)))
            .cloned()
            .expect("listed"),
        _ => panic!("no capabilities in {listing:?}"),
    }
}

fn tried(engine: &str, counts: [i64; 3], last: Option<(&str, f64)>) -> Value {
    object(&[
        ("engine", Value::from(engine)),
        ("worked", Value::from(counts[0])),
        ("did_not", Value::from(counts[1])),
        ("unknown", Value::from(counts[2])),
        (
            "last",
            last.map_or(Value::Null, |(word, _)| Value::from(word)),
        ),
        (
            "last_at",
            last.map_or(Value::Null, |(_, at)| Value::Float(at)),
        ),
        ("window_seconds", Value::from(150_i64)),
    ])
}

/// M2 passed on the engine in force: only the try's part (M2b) can be unmeasured.
fn m2_here() -> Table {
    table(&[(Measurement::M2, Verdict::Pass, ENGINE)])
}

#[test]
fn a_world_that_cannot_try_shows_exactly_v0626() {
    let base = home("cannot");
    let shared = runtime(&base, &world(Some(ENGINE), false), m2_here());
    let said = statement(&shared, GOAL);
    assert_eq!(get(&said, "tried"), None, "no key at all: {said:?}");
    assert_eq!(
        words(get(&said, "warnings").and_then(|w| get(w, "items"))),
        Vec::<String>::new()
    );
    assert_eq!(
        get(get(&said, "check").expect("check"), "grade"),
        Some(&Value::from("measured"))
    );
    let item = listed(&shared, GOAL);
    assert_eq!(get(&item, "tried"), None);
    assert_eq!(words(get(&item, "measurements")), vec!["m2"]);
    assert_eq!(words(get(&item, "warnings")), Vec::<String>::new());
    assert_eq!(get(&item, "check"), Some(&Value::from("measured")));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_unmeasured_engine_warns_of_m2b_as_a_part_and_says_it_was_not_tried_yet() {
    let base = home("unmeasured");
    let shared = runtime(&base, &world(Some(ENGINE), true), m2_here());
    let said = statement(&shared, GOAL);
    assert_eq!(get(&said, "tried"), Some(&tried(ENGINE, [0, 0, 0], None)));
    assert_eq!(
        words(get(&said, "warnings").and_then(|w| get(w, "items"))),
        vec!["unmeasured"]
    );
    // The route's own measurement passed here; the check line no longer says "measured" for the whole of it.
    assert_ne!(
        get(get(&said, "check").expect("check"), "grade"),
        Some(&Value::from("measured"))
    );
    let item = listed(&shared, GOAL);
    assert_eq!(get(&item, "tried"), Some(&tried(ENGINE, [0, 0, 0], None)));
    assert_eq!(words(get(&item, "measurements")), vec!["m2b", "m2"]);
    assert_eq!(words(get(&item, "warnings")), vec!["unmeasured"]);
    // The revision stays the tag's (the maintainer's Q4): a person who turned it on keeps it on.
    assert_eq!(get(&said, "revision"), Some(&Value::from(2_i64)));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_counts_are_the_engine_in_force_s_alone() {
    let base = home("counts");
    let world = world(Some(ENGINE), true);
    *lock(&world.tries) = vec![
        Results {
            engine: OTHER.into(),
            worked: 9,
            did_not: 9,
            unknown: 9,
            last: Some(Came::Unknown),
            last_at: Some(T0 - 9.0),
        },
        Results {
            engine: ENGINE.into(),
            worked: 3,
            did_not: 2,
            unknown: 1,
            last: Some(Came::DidNot),
            last_at: Some(T0 - 60.5),
        },
    ];
    let shared = runtime(&base, &world, m2_here());
    let want = tried(ENGINE, [3, 2, 1], Some(("did_not", T0 - 60.5)));
    assert_eq!(get(&statement(&shared, GOAL), "tried"), Some(&want));
    assert_eq!(get(&listed(&shared, GOAL), "tried"), Some(&want));
    // Another engine's tries only: this one was not tried yet.
    lock(&world.tries).remove(1);
    assert_eq!(
        get(&statement(&shared, GOAL), "tried"),
        Some(&tried(ENGINE, [0, 0, 0], None))
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_settled_m2b_or_an_unknown_engine_has_no_tries_to_tell() {
    let cases: [(&str, Option<&str>, Table, Vec<&str>); 5] = [
        // A PASS made on this very Codex: v0.6.26's channel, no try, nothing to warn of.
        (
            "pass",
            Some(ENGINE),
            table(&[
                (Measurement::M2, Verdict::Pass, ENGINE),
                (Measurement::M2b, Verdict::Pass, ENGINE),
            ]),
            vec![],
        ),
        // A FAIL made on this very Codex narrows, as v0.6.26: warned of as the part's failure.
        (
            "fail",
            Some(ENGINE),
            table(&[
                (Measurement::M2, Verdict::Pass, ENGINE),
                (Measurement::M2b, Verdict::Fail, ENGINE),
            ]),
            vec!["measurement_failed"],
        ),
        // v0.6.27 beta.2 (seat nt-c, Q-B "and M2b"): a FAIL made only on another Codex no longer narrows - that one is
        // tried, and the part's failure is still warned of (the warning and its confirmation unchanged).
        (
            "fail_elsewhere",
            Some(ENGINE),
            table(&[
                (Measurement::M2, Verdict::Pass, ENGINE),
                (Measurement::M2b, Verdict::Fail, OTHER),
            ]),
            vec!["measurement_failed"],
        ),
        // Codex cannot be told: no try (DEFER), and the engine's own warning.
        (
            "unknown",
            None,
            m2_here(),
            vec!["unmeasured", "engine_unknown"],
        ),
        // A PASS on another Codex is unsettled: that one is tried (not this case's null).
        (
            "elsewhere",
            Some(ENGINE),
            table(&[
                (Measurement::M2, Verdict::Pass, ENGINE),
                (Measurement::M2b, Verdict::Pass, OTHER),
            ]),
            vec!["unmeasured"],
        ),
    ];
    for (name, engine, measured, warned) in cases {
        let base = home(name);
        let shared = runtime(&base, &world(engine, true), measured);
        let said = statement(&shared, GOAL);
        let want = if name == "elsewhere" || name == "fail_elsewhere" {
            tried(ENGINE, [0, 0, 0], None)
        } else {
            Value::Null
        };
        assert_eq!(get(&said, "tried"), Some(&want), "{name}");
        let shown = words(get(&said, "warnings").and_then(|w| get(w, "items")));
        for warning in &warned {
            assert!(shown.contains(&(*warning).to_owned()), "{name}: {shown:?}");
        }
        if warned.is_empty() {
            assert_eq!(shown, Vec::<String>::new(), "{name}");
        }
        assert_eq!(get(&listed(&shared, GOAL), "tried"), Some(&want), "{name}");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn no_other_capability_gains_a_word_or_a_part() {
    let base = home("others");
    let can = runtime(&base, &world(Some(ENGINE), true), m2_here());
    let cannot_base = home("others-cannot");
    let cannot = runtime(&cannot_base, &world(Some(ENGINE), false), m2_here());
    for definition in car_adv_policy::registry::definitions()
        .into_iter()
        .filter(|each| each.id != GOAL)
    {
        let (with, without) = (
            statement(&can, &definition.id),
            statement(&cannot, &definition.id),
        );
        assert_eq!(with, without, "{}", definition.id);
        assert_eq!(get(&with, "tried"), None, "{}", definition.id);
        let (with, without) = (
            listed(&can, &definition.id),
            listed(&cannot, &definition.id),
        );
        assert_eq!(with, without, "{}", definition.id);
    }
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&cannot_base);
}

/// goal_continuation turned on as a person does it in the Dashboard, the warnings it shows confirmed.
fn arm(shared: &Shared) {
    let definition = definition(shared, GOAL);
    let answer = shared.enter(|runtime| {
        let warnings = Value::Array(
            runtime
                .arming()
                .warnings(&definition, None)
                .into_iter()
                .map(|word| Value::from(word.as_str()))
                .collect(),
        );
        let generation = runtime
            .state
            .meta()
            .ok()
            .and_then(|meta| meta.get("generation").cloned())
            .unwrap_or(Value::Null);
        runtime
            .arming()
            .arm(&ArmRequest {
                capability: Value::from(GOAL),
                state: Value::from("armed"),
                revision: Value::from(definition.revision),
                generation,
                acknowledged_version: Value::from(ENGINE),
                warnings,
                also: Value::Null,
                keep_on: Value::Bool(false),
                actor: Value::from("dashboard"),
            })
            .expect("arm")
    });
    assert_eq!(get(&answer, "done"), Some(&Value::Bool(true)), "{answer:?}");
}

#[test]
fn turned_on_before_the_beta_it_stays_on_and_turning_it_on_now_confirms_the_part() {
    // On in v0.6.26's world (no part to confirm), then the beta's: the new warning is a part's, never a tripwire.
    let base = home("stays");
    let before = runtime(&base, &world(Some(ENGINE), false), m2_here());
    arm(&before);
    drop(before);
    let after = runtime(&base, &world(Some(ENGINE), true), m2_here());
    let item = listed(&after, GOAL);
    assert_eq!(get(&item, "state"), Some(&Value::from("armed")), "{item:?}");
    assert_eq!(get(&item, "notice"), Some(&Value::Null));
    assert_eq!(words(get(&item, "warnings")), vec!["unmeasured"]);
    assert_eq!(
        words(get(&item, "confirmed_warnings")),
        Vec::<String>::new()
    );
    drop(after);
    // Turned on in the beta's world: what the statement showed is what the person confirms.
    let fresh = home("confirms");
    let shared = runtime(&fresh, &world(Some(ENGINE), true), m2_here());
    arm(&shared);
    let item = listed(&shared, GOAL);
    assert_eq!(get(&item, "state"), Some(&Value::from("armed")));
    assert_eq!(words(get(&item, "confirmed_warnings")), vec!["unmeasured"]);
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&fresh);
}

#[test]
fn the_window_the_words_name_is_the_try_s() {
    assert_eq!(WINDOW_SECONDS, 150.0);
}

fn diagnostics(shared: &Shared) -> Map {
    shared.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime))
}

#[test]
fn diagnostics_carry_each_engine_s_counts_only_where_a_try_was_made() {
    let base = home("diagnostics");
    let trying = world(Some(ENGINE), true);
    let shared = runtime(&base, &trying, m2_here());
    assert_eq!(diagnostics(&shared).get("goal_tries"), None, "never tried");
    *lock(&trying.tries) = vec![
        Results {
            engine: OTHER.into(),
            worked: 0,
            did_not: 0,
            unknown: 1,
            last: Some(Came::Unknown),
            last_at: Some(T0 - 7200.0),
        },
        Results {
            engine: ENGINE.into(),
            worked: 1,
            did_not: 4,
            unknown: 0,
            last: Some(Came::Worked),
            last_at: Some(T0 - 30.25),
        },
    ];
    let engine = |name: &str, counts: [i64; 3], last: &str, at: f64| {
        object(&[
            ("engine", Value::from(name)),
            ("worked", Value::from(counts[0])),
            ("did_not", Value::from(counts[1])),
            ("unknown", Value::from(counts[2])),
            ("last", Value::from(last)),
            ("last_at", Value::Float(at)),
        ])
    };
    let want = object(&[
        ("window_seconds", Value::from(150_i64)),
        (
            "engines",
            Value::Array(vec![
                engine(OTHER, [0, 0, 1], "unknown", T0 - 7200.0),
                engine(ENGINE, [1, 4, 0], "worked", T0 - 30.25),
            ]),
        ),
    ]);
    let shown = diagnostics(&shared);
    assert_eq!(shown.get("goal_tries"), Some(&want));
    // Whatever the Codex in force: Diagnostics is the record, not the statement's line.
    let _ = std::fs::remove_dir_all(&base);
    let other = home("diagnostics-cannot");
    let cannot = world(Some(ENGINE), false);
    *lock(&cannot.tries) = lock(&trying.tries).clone();
    assert_eq!(
        diagnostics(&runtime(&other, &cannot, m2_here())).get("goal_tries"),
        None,
        "a world that cannot try says nothing of tries"
    );
    let _ = std::fs::remove_dir_all(&other);
}

#[test]
fn the_product_reads_goaltries_json_without_writing_and_keeps_only_the_results() {
    use car_adv::engine::goaltry::{FILE, GoalTries, goal_digest, key_of};
    let base = home("real");
    let paths = paths_of(&base);
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
    let edges = car_adv::product::edges::SystemEdges::new(paths.clone(), &base, registry);
    assert!(edges.goal_try());
    assert_eq!(edges.goal_tries(), Vec::<Results>::new(), "no file");
    // The watcher's own writer: one try in flight, one ended.
    let tries = GoalTries::real(&paths);
    assert!(tries.begin(
        &key_of("interruption-planted-1"),
        ENGINE,
        &goal_digest("goal-planted"),
        T0
    ));
    assert!(tries.begin(
        &key_of("interruption-planted-2"),
        ENGINE,
        &goal_digest("goal-planted"),
        T0
    ));
    tries.ended(
        &key_of("interruption-planted-2"),
        Came::DidNot,
        true,
        T0 + 400.0,
    );
    let file = Path::new(&paths.advanced_dir).join(FILE);
    let before = std::fs::read(&file).expect("written");
    let text = String::from_utf8(before.clone()).expect("utf-8");
    for planted in ["interruption-planted", "goal-planted"] {
        assert!(!text.contains(planted), "{planted} in {text}");
    }
    let found = edges.goal_tries();
    assert_eq!(
        found,
        vec![Results {
            engine: ENGINE.into(),
            worked: 0,
            did_not: 1,
            unknown: 0,
            last: Some(Came::DidNot),
            last_at: Some(T0 + 400.0),
        }]
    );
    // Read, never written: a surface does not expire the entries the watcher keeps.
    assert_eq!(std::fs::read(&file).expect("still there"), before);
    // Damaged or too large: no tries (E10's reading).
    for damaged in [
        b"{not json".to_vec(),
        br#"{"format": "car-goal-tries/2", "engines": [], "pending": []}"#.to_vec(),
        vec![b' '; 70_000],
    ] {
        std::fs::write(&file, &damaged).expect("write");
        assert_eq!(edges.goal_tries(), Vec::<Results>::new());
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The five words of the tried line, as the Advanced features page reads them (`advanced-words`).
const TRIED_KEYS: [(&str, &[&str]); 5] = [
    ("page.tried.none", &["{engine}"]),
    (
        "page.tried.counts",
        &["{did_not}", "{engine}", "{unknown}", "{worked}"],
    ),
    ("page.tried.last.worked", &["{when}"]),
    ("page.tried.last.did_not", &["{when}"]),
    ("page.tried.last.unknown", &["{when}"]),
];

#[test]
fn every_language_says_the_tried_line_and_the_window_in_its_own_words() {
    let catalogs = Catalogs::new(locales(), Box::new(|| "en".to_owned()));
    let english = catalogs.own("en").expect("utf-8").expect("en");
    let seconds = format!("{}", WINDOW_SECONDS as i64);
    for locale in car_words::l10n::LOCALES {
        let own = catalogs.own(locale).expect("utf-8").expect("a catalog");
        let words = catalogs.words(Some(locale)).expect("utf-8");
        for (key, wanted) in TRIED_KEYS {
            let said = own
                .get(key)
                .unwrap_or_else(|| panic!("{locale} has no {key}"));
            let mut found = car_words::l10n::placeholders(said);
            found.sort();
            found.dedup();
            let found: Vec<String> = found.iter().map(|name| format!("{{{name}}}")).collect();
            assert_eq!(found, wanted.to_vec(), "{locale} {key}");
            assert_eq!(
                words.get(key),
                Some(said),
                "{locale}: advanced-words hands {key}"
            );
            if *locale != "en" {
                assert_ne!(said, &english[key], "{locale} {key} is English");
            }
        }
        // The statement names the try's window once in each field that tells of it, as the number the try waits.
        for field in ["does", "risks"] {
            let key = format!("statement.{GOAL}.{field}");
            let said = &own[&key];
            assert!(said.contains(&seconds), "{locale} {key}: {said}");
            assert!(!said.contains("{seconds}"), "{locale} {key}");
            assert!(said.contains("M2b"), "{locale} {key}");
        }
    }
}

/// Seat tl (v0.6.27-beta.2): the Timeline dialog's Detail cell for a Goal try taken back is core's own sentence for the
/// reason (car-words' catalogs, `reason.channel_not_taken`), carried to the advanced window as a page word - the same
/// sentence in every one of the 22 languages, English included, never a second wording of it.
#[test]
fn the_timeline_says_core_s_words_for_a_take_back_in_every_language() {
    const PAGE: &str = "page.timeline.channel_not_taken";
    let catalogs = Catalogs::new(locales(), Box::new(|| "en".to_owned()));
    let english = catalogs.own("en").expect("utf-8").expect("en");
    for locale in car_words::l10n::LOCALES {
        let own = catalogs.own(locale).expect("utf-8").expect("a catalog");
        let core = car_words::l10n::text("reason.channel_not_taken", locale, &[])
            .expect("core has the reason's words");
        assert_eq!(
            own.get(PAGE),
            Some(&core),
            "{locale}: the page's word is core's sentence"
        );
        assert_eq!(
            catalogs.words(Some(locale)).expect("utf-8").get(PAGE),
            Some(&core),
            "{locale}: advanced-words hands it to the window"
        );
        assert!(
            car_words::l10n::placeholders(&core).is_empty(),
            "{locale}: no field to fill"
        );
        if *locale != "en" {
            assert_ne!(&core, &english[PAGE], "{locale} is English");
        }
    }
}

/// Seat beta1 (the first beta's open item (a)): since GF-R's GFR-3n a tries file that is there but cannot be read, or is
/// damaged, is REFUSED by the watcher - no try is made while it stands, and it is never overwritten. Diagnostics says
/// so (`goal_tries.unreadable`), so a person who wonders why goal continuation never tries on an unmeasured Codex can
/// see the reason; the statement and every other surface are unchanged. A missing file is no tries (nothing to say);
/// a readable one shows its engines with no such key.
#[test]
fn diagnostics_say_when_the_tries_file_is_there_but_refused() {
    use car_adv::engine::goaltry::{FILE, GoalTries, goal_digest, key_of};
    let base = home("refused");
    let paths = paths_of(&base);
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
    let trying = world(Some(ENGINE), true);
    let measured = m2_here();
    let options = Options {
        registry: Arc::clone(&registry),
        clock: Arc::new(|| T0),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: {
            let world = Arc::clone(&trying);
            Some(Arc::new(move || Ok(world.view())))
        },
        measured: Some(Arc::new(move || Ok(measured.clone()))),
        live: None,
        catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
        edges: Box::new(car_adv::product::edges::SystemEdges::new(
            paths.clone(),
            &base,
            registry,
        )),
        maker: Arc::new(|_: &CapabilityDef, _: &car_config::Paths| None),
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    let shared = Shared::new(paths.clone(), options);
    assert_eq!(diagnostics(&shared).get("goal_tries"), None, "no file");
    let file = Path::new(&paths.advanced_dir).join(FILE);
    let refused = object(&[
        ("window_seconds", Value::from(150_i64)),
        ("engines", Value::Array(Vec::new())),
        ("unreadable", Value::Bool(true)),
    ]);
    std::fs::create_dir_all(&paths.advanced_dir).expect("advanced folder");
    for damaged in [
        b"{not json".to_vec(),
        br#"{"format": "car-goal-tries/2", "engines": [], "pending": []}"#.to_vec(),
        br#"{"format": "car-goal-tries/1", "engines": 3, "pending": "x"}"#.to_vec(),
        vec![b' '; 70_000],
    ] {
        std::fs::write(&file, &damaged).expect("write");
        assert_eq!(
            diagnostics(&shared).get("goal_tries"),
            Some(&refused),
            "{:?}",
            String::from_utf8_lossy(&damaged[..damaged.len().min(40)])
        );
        // What the watcher's own GoalTries makes of the same file: refused, no try, the bytes kept.
        let watcher = GoalTries::real(&paths);
        assert!(!watcher.begin(
            &key_of("interruption-refused"),
            ENGINE,
            &goal_digest("goal-refused"),
            T0
        ));
        assert_eq!(std::fs::read(&file).expect("kept"), damaged);
    }
    // A folder where the file goes: there, and cannot be read.
    std::fs::remove_file(&file).expect("remove");
    std::fs::create_dir(&file).expect("a folder in its place");
    assert_eq!(diagnostics(&shared).get("goal_tries"), Some(&refused));
    std::fs::remove_dir(&file).expect("remove the folder");
    // Readable again (the watcher writes it): its engines, and no `unreadable` key.
    let watcher = GoalTries::real(&paths);
    assert!(watcher.begin(
        &key_of("interruption-good"),
        ENGINE,
        &goal_digest("goal-good"),
        T0
    ));
    watcher.ended(&key_of("interruption-good"), Came::Worked, true, T0 + 30.0);
    let shown = diagnostics(&shared);
    let tries = shown.get("goal_tries").expect("a try was made");
    assert_eq!(get(tries, "unreadable"), None, "{tries:?}");
    assert_eq!(
        get(tries, "engines").map(|engines| match engines {
            Value::Array(items) => items.len(),
            _ => 0,
        }),
        Some(1)
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Seat goaldiag (beta.2; GOAL-FALLBACK-DESIGN 4): the Dashboard's Diagnostics page shows the tries, so the status the
/// window reads carries the same `goal_tries` Diagnostics' export does - only where a try was made (or the record is
/// refused), never in a world that cannot try, and content-free: an engine's version, counts, a result word and a time.
#[test]
fn the_status_carries_the_tries_diagnostics_shows_and_nothing_else_of_them() {
    let base = home("status");
    let trying = world(Some(ENGINE), true);
    let shared = runtime(&base, &trying, m2_here());
    let status = |shared: &Shared| {
        shared.enter(|runtime| car_adv_control::surfaces::status(runtime).expect("status"))
    };
    assert_eq!(
        status(&shared).get("goal_tries"),
        None,
        "never tried: no key"
    );
    *lock(&trying.tries) = vec![
        Results {
            engine: OTHER.into(),
            worked: 0,
            did_not: 2,
            unknown: 1,
            last: Some(Came::DidNot),
            last_at: Some(T0 - 7200.0),
        },
        Results {
            engine: ENGINE.into(),
            worked: 3,
            did_not: 0,
            unknown: 0,
            last: Some(Came::Worked),
            last_at: Some(T0 - 30.25),
        },
    ];
    let shown = status(&shared);
    let tries = shown
        .get("goal_tries")
        .expect("tried: the status carries it");
    assert_eq!(
        Some(tries),
        diagnostics(&shared).get("goal_tries"),
        "the export's record, whole"
    );
    // F15: nothing but the engine's version, numbers, a result word and a time.
    let said =
        car_machine::json::to_string(tries, &car_machine::json::Options::new()).expect("json");
    for never in [
        "thread",
        "goal\"",
        "queue",
        "conversation",
        "key",
        "pending",
        "path",
    ] {
        assert!(!said.contains(never), "{never} in {said}");
    }
    let _ = std::fs::remove_dir_all(&base);
    let other = home("status-cannot");
    let cannot = world(Some(ENGINE), false);
    *lock(&cannot.tries) = lock(&trying.tries).clone();
    assert_eq!(
        status(&runtime(&other, &cannot, m2_here())).get("goal_tries"),
        None,
        "a world that cannot try: v0.6.26's status"
    );
    let _ = std::fs::remove_dir_all(&other);
}

/// The Diagnostics page's words (seat goaldiag): the design's title and row, the three result words `{last}` names and
/// the line for a record that cannot be read - in every language the edition ships, its own words, the same
/// placeholders, handed to the window by `advanced-words`.
const DIAGNOSTICS_KEYS: [(&str, &[&str]); 6] = [
    ("page.diagnostics.goal_tries.title", &[]),
    (
        "page.diagnostics.goal_tries.row",
        &[
            "{did_not}",
            "{engine}",
            "{last}",
            "{unknown}",
            "{when}",
            "{worked}",
        ],
    ),
    ("page.diagnostics.goal_tries.last.worked", &[]),
    ("page.diagnostics.goal_tries.last.did_not", &[]),
    ("page.diagnostics.goal_tries.last.unknown", &[]),
    ("page.diagnostics.goal_tries.unreadable", &[]),
];

#[test]
fn every_language_says_the_diagnostics_tries_in_its_own_words() {
    let catalogs = Catalogs::new(locales(), Box::new(|| "en".to_owned()));
    let english = catalogs.own("en").expect("utf-8").expect("en");
    assert_eq!(
        english["page.diagnostics.goal_tries.title"],
        "Goal continuation tries (M2b not measured)"
    );
    assert_eq!(
        english["page.diagnostics.goal_tries.row"],
        "{engine}: worked {worked}, did not work {did_not}, unknown {unknown}; last: {last}, {when}"
    );
    for locale in car_words::l10n::LOCALES {
        let own = catalogs.own(locale).expect("utf-8").expect("a catalog");
        let words = catalogs.words(Some(locale)).expect("utf-8");
        for (key, wanted) in DIAGNOSTICS_KEYS {
            let said = own
                .get(key)
                .unwrap_or_else(|| panic!("{locale} has no {key}"));
            assert!(!said.trim().is_empty(), "{locale} {key}");
            let mut found = car_words::l10n::placeholders(said);
            found.sort();
            found.dedup();
            let found: Vec<String> = found.iter().map(|name| format!("{{{name}}}")).collect();
            assert_eq!(found, wanted.to_vec(), "{locale} {key}");
            assert_eq!(
                words.get(key),
                Some(said),
                "{locale}: advanced-words hands {key}"
            );
            if *locale != "en" {
                assert_ne!(said, &english[key], "{locale} {key} is English");
            }
        }
    }
}
