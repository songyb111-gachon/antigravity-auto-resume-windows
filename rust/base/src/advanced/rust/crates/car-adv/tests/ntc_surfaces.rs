//! Seat nt-c (v0.6.27 beta.2; NARROW-TRY-DESIGN 2.3 "PQ" and 2.6 "UA", DECISIONS.md "The seven narrowed capabilities"
//! Q-A/Q-B): what a person sees change where this PC keeps local evidence - prompt_queue's After this turn mark (the
//! card's `after_turn_failed` for a FAIL made only elsewhere, and `after_turn_local`, this PC's results in place of the
//! mark), usage_analytics' route over MTOK's standing and the last pass's check - and the words that say it, in every
//! language. A world that keeps no local evidence (every v0.6.26 world) answers v0.6.26's words key for key.
//!
//! The runtime is car-adv's real one over a scratch home (no Codex, no registry, no network); the world is the test's
//! `Edges` (the harness of `localproof_statement.rs`, seat nu2).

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
        "car-v0627-nt-c-surfaces-{case}-{}",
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

const NEWER: &str = "codex-cli 0.172.0";

/// What the evidence holds after `verified` delivered and `unknown` unconfirmed After this turn messages on `engine`.
fn after_turn(engine: &str, verified: usize, unknown: usize) -> Proofs {
    let proof = car_adv::engine::localproof::LocalProof::new(Box::new(
        car_adv::engine::localproof::MemoryFile::default(),
    ));
    for (count, outcome) in [(verified, Outcome::Verified), (unknown, Outcome::Unknown)] {
        for at in 0..count {
            assert!(proof.record_outcome(
                Route::PromptQueueAfterTurn,
                engine,
                outcome,
                T0 + at as f64
            ));
        }
    }
    proof.proofs(T0 + 10.0)
}

fn card(shared: &Shared) -> Value {
    shared.enter(|runtime| car_adv_control::control::prompts::view(runtime))
}

fn marks(found: &Value) -> (Option<&Value>, Option<&Value>, Option<&Value>) {
    (
        get(found, "after_turn_unproven"),
        get(found, "after_turn_failed"),
        get(found, "after_turn_local"),
    )
}

const T: Value = Value::Bool(true);
const F: Value = Value::Bool(false);

#[test]
fn a_world_with_no_local_evidence_answers_v0626s_marks() {
    let cases: [(Table, (Value, Value)); 4] = [
        (Table::new(), (T, F)),
        (table(&[(Measurement::Mt, Verdict::Fail, OLDER)]), (T, T)),
        (table(&[(Measurement::Mt, Verdict::Fail, ENGINE)]), (T, T)),
        (table(&[(Measurement::Mt, Verdict::Pass, ENGINE)]), (F, F)),
    ];
    for (index, (measured, (unproven, failed))) in cases.into_iter().enumerate() {
        let base = home(&format!("none-{index}"));
        let shared = runtime(&base, &world(Some(ENGINE), None), measured);
        let found = card(&shared);
        assert_eq!(
            marks(&found),
            (Some(&unproven), Some(&failed), None),
            "{index}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}

/// A card case: its name, the table, what the evidence holds, and the card's (unproven, failed, local).
type Case = (
    &'static str,
    Table,
    Option<Option<Proofs>>,
    (Value, Value, Option<Value>),
);

#[test]
fn this_pcs_results_replace_the_mark_and_a_fail_elsewhere_is_no_failure() {
    let local = |worked: i64, unknown: i64| {
        object(&[
            ("engine", Value::from(ENGINE)),
            ("worked", Value::from(worked)),
            ("unknown", Value::from(unknown)),
        ])
    };
    let seen = Some(Some(after_turn(ENGINE, 3, 1)));
    let cases: [Case; 9] = [
        // Unmeasured here, results seen: shown in place of the mark.
        (
            "unmeasured",
            Table::new(),
            seen.clone(),
            (T, F, Some(local(3, 1))),
        ),
        // Q-B: a FAIL made on another Codex is no failure here; the results are shown.
        (
            "fail elsewhere",
            table(&[(Measurement::Mt, Verdict::Fail, OLDER)]),
            seen.clone(),
            (T, F, Some(local(3, 1))),
        ),
        // A PASS made elsewhere is unmeasured here.
        (
            "pass elsewhere",
            table(&[(Measurement::Mt, Verdict::Pass, OLDER)]),
            seen.clone(),
            (T, F, Some(local(3, 1))),
        ),
        // A FAIL made here stays a failure, whatever was seen; a PASS here is no mark at all.
        (
            "fail here",
            table(&[(Measurement::Mt, Verdict::Fail, ENGINE)]),
            seen.clone(),
            (T, T, None),
        ),
        (
            "pass here",
            table(&[(Measurement::Mt, Verdict::Pass, ENGINE)]),
            seen.clone(),
            (F, F, None),
        ),
        // Nothing seen on this engine (another engine's results only): the plain mark.
        (
            "other engine",
            Table::new(),
            Some(Some(after_turn(NEWER, 2, 0))),
            (T, F, None),
        ),
        (
            "empty",
            Table::new(),
            Some(Some(Proofs::default())),
            (T, F, None),
        ),
        // Evidence that cannot be read: v0.6.26's words (a FAIL made anywhere is a failure).
        (
            "unreadable fail elsewhere",
            table(&[(Measurement::Mt, Verdict::Fail, OLDER)]),
            Some(None),
            (T, T, None),
        ),
        ("unreadable", Table::new(), Some(None), (T, F, None)),
    ];
    for (name, measured, seen, (unproven, failed, shown)) in cases {
        let base = home(&name.replace(' ', "-"));
        let shared = runtime(&base, &world(Some(ENGINE), seen), measured);
        let found = card(&shared);
        assert_eq!(
            marks(&found),
            (Some(&unproven), Some(&failed), shown.as_ref()),
            "{name}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
    // The Codex cannot be told: no result can be keyed to it, and a FAIL is a failure.
    let base = home("no-engine");
    let shared = runtime(
        &base,
        &world(None, Some(Some(after_turn(ENGINE, 1, 0)))),
        table(&[(Measurement::Mt, Verdict::Fail, OLDER)]),
    );
    assert_eq!(marks(&card(&shared)), (Some(&T), Some(&T), None));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_analytics_route_reads_mtok_here_and_the_last_pass() {
    use car_adv_control::control::analytics::rules::{ROUTE, route, route_here};
    let failed_twice = || {
        let proof = car_adv::engine::localproof::LocalProof::new(Box::new(
            car_adv::engine::localproof::MemoryFile::default(),
        ));
        proof.record_outcome(ROUTE, ENGINE, Outcome::Unknown, T0);
        proof.record_outcome(ROUTE, ENGINE, Outcome::Contradicted, T0 + 600.0);
        proof.proofs(T0 + 601.0)
    };
    let cases: [(&str, Table, Option<Option<Proofs>>, &str); 7] = [
        (
            "none fail elsewhere",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            None,
            "lifetime",
        ),
        (
            "fail elsewhere",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            Some(Some(Proofs::default())),
            "per_day",
        ),
        (
            "fail elsewhere failed twice",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            Some(Some(failed_twice())),
            "lifetime",
        ),
        (
            "unmeasured failed twice",
            Table::new(),
            Some(Some(failed_twice())),
            "lifetime",
        ),
        (
            "fail here",
            table(&[(Measurement::Mtok, Verdict::Fail, ENGINE)]),
            Some(Some(Proofs::default())),
            "lifetime",
        ),
        (
            "pass here failed twice",
            table(&[(Measurement::Mtok, Verdict::Pass, ENGINE)]),
            Some(Some(failed_twice())),
            "per_day",
        ),
        (
            "unreadable fail elsewhere",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            Some(None),
            "lifetime",
        ),
    ];
    for (name, measured, seen, wanted) in cases {
        let base = home(&format!("ua-{}", name.replace(' ', "-")));
        let shared = runtime(&base, &world(Some(ENGINE), seen), measured);
        let way =
            shared.enter(
                |runtime| match runtime.arming().local_standing(Measurement::Mtok) {
                    Some(here) => {
                        route_here(here.standing, here.record(ROUTE), here.seen.is_some())
                    }
                    None => {
                        let verdict = runtime.arming().verdict("mtok").ok().flatten();
                        route(&verdict.map_or(Value::Null, Value::from))
                    }
                },
            );
        assert_eq!(way, wanted, "{name}");
        let _ = std::fs::remove_dir_all(&base);
    }
}

fn locales_words() -> Catalogs {
    Catalogs::new(locales(), Box::new(|| "en".to_owned()))
}

#[test]
fn every_language_says_this_pcs_after_this_turn_line_in_its_own_words() {
    let catalogs = locales_words();
    let english = catalogs.own("en").expect("utf-8").expect("en");
    for locale in car_words::l10n::LOCALES {
        let own = catalogs.own(locale).expect("utf-8").expect("a catalog");
        let words = catalogs.words(Some(locale)).expect("utf-8");
        let said = own
            .get("page.queue.local")
            .unwrap_or_else(|| panic!("{locale} has no page.queue.local"));
        let mut found = car_words::l10n::placeholders(said);
        found.sort();
        found.dedup();
        assert_eq!(found, ["unknown", "worked"], "{locale}");
        assert_eq!(
            words.get("page.queue.local"),
            Some(said),
            "{locale}: advanced-words hands it"
        );
        if *locale != "en" {
            assert_ne!(said, &english["page.queue.local"], "{locale} is English");
        }
        // The three statements that changed are each longer than the tag's sentence they extend, in every language.
        for key in [
            "statement.prompt_queue.risks",
            "statement.usage_analytics.does",
            "statement.goal_continuation.does",
        ] {
            let text = own
                .get(key)
                .unwrap_or_else(|| panic!("{locale} has no {key}"));
            assert!(
                car_words::l10n::placeholders(text).is_empty(),
                "{locale} {key}"
            );
            if *locale != "en" {
                assert_ne!(text, &english[key], "{locale} {key} is English");
            }
        }
    }
}

/// Seat ntc (v0.6.27 beta.6; NARROW-TRY-DESIGN 2.6 "the narrower route, decided at runtime"): the analytics card's
/// answer names the route its lifetime totals came from - `route_by` "check" where this PC's own check decided them (two
/// failed passes in a row on an unmeasured Codex or one MTOK failed on only elsewhere), absent where a measurement did
/// (a FAIL made here, unreadable evidence, a world that keeps none: v0.6.26's answer) and on the per-day route.
/// A world of the card test: its name, MTOK's table, the evidence, the route and `route_by` wanted.
type CardCase = (
    &'static str,
    Table,
    Option<Option<Proofs>>,
    &'static str,
    Option<Value>,
);

#[test]
fn the_analytics_card_says_which_route_its_lifetime_totals_came_from() {
    let failed_twice = || {
        let proof = car_adv::engine::localproof::LocalProof::new(Box::new(
            car_adv::engine::localproof::MemoryFile::default(),
        ));
        let route = car_adv_control::control::analytics::rules::ROUTE;
        proof.record_outcome(route, ENGINE, Outcome::Unknown, T0);
        proof.record_outcome(route, ENGINE, Outcome::Contradicted, T0 + 600.0);
        proof.proofs(T0 + 601.0)
    };
    let check = Some(Value::from("check"));
    let cases: [CardCase; 7] = [
        (
            "unmeasured failed twice",
            Table::new(),
            Some(Some(failed_twice())),
            "lifetime",
            check.clone(),
        ),
        (
            "fail elsewhere failed twice",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            Some(Some(failed_twice())),
            "lifetime",
            check.clone(),
        ),
        (
            "fail here failed twice",
            table(&[(Measurement::Mtok, Verdict::Fail, ENGINE)]),
            Some(Some(failed_twice())),
            "lifetime",
            None,
        ),
        (
            "unreadable fail elsewhere",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            Some(None),
            "lifetime",
            None,
        ),
        (
            "no evidence fail elsewhere",
            table(&[(Measurement::Mtok, Verdict::Fail, OLDER)]),
            None,
            "lifetime",
            None,
        ),
        (
            "pass here failed twice",
            table(&[(Measurement::Mtok, Verdict::Pass, ENGINE)]),
            Some(Some(failed_twice())),
            "per_day",
            None,
        ),
        (
            "unmeasured clean",
            Table::new(),
            Some(Some(Proofs::default())),
            "per_day",
            None,
        ),
    ];
    for (name, measured, seen, wanted, by) in cases {
        let base = home(&format!("ntc-card-{}", name.replace(' ', "-")));
        let codex = base.join("codex");
        std::fs::create_dir_all(&codex).expect("scratch Codex home");
        let paths = paths_of(&base);
        // The card reads the Codex home the watcher was told of: the scratch one, never this PC's.
        car_adv_codex::codex::inuse::tell(
            &paths.home,
            &codex.join("codex.exe").to_string_lossy(),
            &codex.to_string_lossy(),
            &car_config::Os::here(false, Arc::new(NoLinks)),
        )
        .expect("told");
        let shared = runtime(&base, &world(Some(ENGINE), seen), measured);
        let found = shared
            .enter(|runtime| car_adv_control::control::analytics::aggregate(runtime, 7, T0))
            .map(|(found, _)| found)
            .unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(
            found.get("route"),
            Some(&Value::from(wanted)),
            "{name}: route"
        );
        assert_eq!(found.get("route_by").cloned(), by, "{name}: route_by");
        car_adv_codex::codex::inuse::forget(&paths.home);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn every_language_says_the_lifetime_totals_came_from_this_pcs_check() {
    let catalogs = locales_words();
    let english = catalogs.own("en").expect("utf-8").expect("en");
    for locale in car_words::l10n::LOCALES {
        let own = catalogs.own(locale).expect("utf-8").expect("a catalog");
        let words = catalogs.words(Some(locale)).expect("utf-8");
        for key in [
            "page.analytics.lifetime_checked",
            "page.analytics.lifetime_only",
        ] {
            let said = own
                .get(key)
                .unwrap_or_else(|| panic!("{locale} has no {key}"));
            assert!(
                car_words::l10n::placeholders(said).is_empty(),
                "{locale} {key}"
            );
            assert_eq!(
                words.get(key),
                Some(said),
                "{locale}: advanced-words hands {key}"
            );
            if *locale != "en" {
                assert_ne!(said, &english[key], "{locale} {key} is English");
            }
        }
        // The two routes are told apart in every language.
        assert_ne!(
            own["page.analytics.lifetime_checked"], own["page.analytics.lifetime_only"],
            "{locale}"
        );
    }
}
