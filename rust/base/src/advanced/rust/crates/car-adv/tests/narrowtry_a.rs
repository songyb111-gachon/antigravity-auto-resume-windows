//! keep_going's and subagent_parent's narrowed routes on a Codex their measurement has no verdict for (v0.6.27 beta.2,
//! seat nt-a; NARROW-TRY-DESIGN 2.4 SP and 2.5 KG; DECISIONS.md "The seven narrowed capabilities" Q-A, Q-B).
//!
//! car-adv's real runtime over a scratch home (no Codex, no registry, no network): the arming, the continuations table,
//! P8's tick and errand and P2's records as core asks them; the codes made as the product makes them
//! (`make_narrowed`, the local evidence a `MemoryFile` the case can look into) or as every other world does (`make_with`,
//! v0.6.26's), over the case's own looks of a Codex home. Each case names the F-case of the design it holds.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::capabilities::Code;
use car_adv::engine::emptyreply::{LookWorld, Looks, Unreadable, Words};
use car_adv::engine::localproof::{LocalProof, MemoryFile, ProofFile};
use car_adv::engine::narrowlook::Narrowing;
use car_adv::engine::{keepgoing, subagent};
use car_adv::runtime::{Options, Shared};
use car_adv_codex::codex::lineage::Child;
use car_adv_codex::codex::turns::Turn;
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::arming::ArmRequest;
use car_adv_policy::measured::Table;
use car_adv_policy::proof::{Outcome, Route};
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Point, ReadFailed, View};

const T0: f64 = 1_800_000_000.0;
const ENGINE: &str = "0.155.0";
const OLDER: &str = "0.154.0";
const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const OTHER: &str = "0a1b2c3d-0001-7000-8000-000000000002";
const CHILD: &str = "0a1b2c3d-0001-7000-8000-000000000101";
const CHILD2: &str = "0a1b2c3d-0001-7000-8000-000000000102";

fn lock<T>(held: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(word: &str) -> Value {
    Value::Str(word.into())
}

fn object(pairs: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(*key), value.clone());
    }
    Value::Object(map)
}

// ------------------------------------------------------------------------------------------------ the case's Codex home

/// What the looks read: turns, plans, children, the conversations finished lately.
#[derive(Default)]
struct Home {
    turns: HashMap<String, Turn>,
    /// None: no plan; Some(Err): the plan raises.
    plans: HashMap<String, Result<Vec<String>, ()>>,
    /// Err: the lineage reading raises (a missing table or column).
    children: HashMap<String, Result<Vec<Child>, ()>>,
    recent: Vec<String>,
    /// Every children reading asked, in order.
    lineage_reads: usize,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Home>>);

fn thread_of(value: &Value) -> String {
    match value {
        Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

impl Looks for Fake {
    fn recent(&self, _since: f64) -> Result<Vec<Value>, Unreadable> {
        Ok(lock(&self.0).recent.iter().map(|each| text(each)).collect())
    }
    fn latest(&self, thread_id: &Value) -> Result<Option<Turn>, Unreadable> {
        Ok(lock(&self.0).turns.get(&thread_of(thread_id)).cloned())
    }
    fn between(&self, _: &Value, _: &Value, _: &Value) -> Result<i64, Unreadable> {
        Ok(0)
    }
    fn plan_statuses(&self, thread_id: &Value) -> Result<Option<Vec<String>>, Unreadable> {
        match lock(&self.0).plans.get(&thread_of(thread_id)) {
            None => Ok(None),
            Some(Ok(statuses)) => Ok(Some(statuses.clone())),
            Some(Err(())) => Err(Unreadable),
        }
    }
    fn goal(&self, _thread_id: &Value) -> Result<Option<String>, Unreadable> {
        Ok(None)
    }
    fn own(&self, _thread_id: &Value, _widened: bool) -> Result<bool, Unreadable> {
        Ok(true)
    }
    fn children(&self, parent: &Value) -> Result<Vec<Child>, Unreadable> {
        let mut home = lock(&self.0);
        home.lineage_reads += 1;
        match home.children.get(&thread_of(parent)) {
            None => Ok(Vec::new()),
            Some(Ok(children)) => Ok(children.clone()),
            Some(Err(())) => Err(Unreadable),
        }
    }
}

fn turn(turn_id: &str, ordinal: i128, progress: bool) -> Turn {
    let mut kinds = vec![("userMessage".to_owned(), 1)];
    if progress {
        kinds.push(("agentMessage".to_owned(), 1));
    } else {
        kinds.push(("reasoning".to_owned(), 1));
    }
    Turn {
        turn_id: turn_id.to_owned(),
        status: "completed".to_owned(),
        errored: false,
        completed_at: Some(T0 as i64 - 100),
        final_agent: false,
        ordinal,
        kinds,
        started_at: None,
    }
}

fn child(thread: &str, status: &str) -> Child {
    Child {
        thread_id: thread.to_owned(),
        turn_id: text("c1"),
        status: text(status),
        category: if status == "failed" {
            text("usage_limit")
        } else {
            Value::Null
        },
    }
}

fn plan(words: &[&str]) -> Result<Vec<String>, ()> {
    Ok(words.iter().map(|word| (*word).to_owned()).collect())
}

// ------------------------------------------------------------------------------------------------ the runtime

struct TestEdges;

impl Edges for TestEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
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
    ) -> Result<BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        vec![Point::Gates, Point::Text, Point::Sender, Point::Unloaded]
    }
    fn hook_follow(&self, _: bool) {}
    fn power_tasks_follow(&self, _: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _: &BTreeMap<String, BTreeMap<OptionKey, i64>>,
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

struct TheView(f64);

impl View for TheView {
    fn now(&self) -> f64 {
        self.0
    }
    fn get(&self, _: &str) -> Result<Value, ReadFailed> {
        Ok(Value::Null)
    }
    fn records_in(&self, _: &[&str]) -> Result<Vec<Value>, ReadFailed> {
        Ok(Vec::new())
    }
    fn thread_enabled(&self, _: &str) -> Result<bool, ReadFailed> {
        Ok(true)
    }
}

fn locales() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales")
}

static CASES: AtomicU64 = AtomicU64::new(0);

fn scratch() -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "car-v0627-nt-a-narrowtry-{}-{}",
        std::process::id(),
        CASES.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("scratch home");
    base
}

/// Which code the case makes: v0.6.26's (`make_with`) or the product's (`make_narrowed`).
#[derive(Clone, Copy, PartialEq)]
enum Made {
    Plain,
    Narrowed,
}

/// One case's world: the runtime, its clock, the fake home, the evidence the narrowed code keeps.
struct Case {
    shared: Arc<Shared>,
    clock: Arc<Mutex<f64>>,
    home: Fake,
    file: Arc<SharedFile>,
    engine: Arc<Mutex<Option<String>>>,
    base: PathBuf,
}

/// A `MemoryFile` the case keeps a hand on while the store owns its box.
#[derive(Default)]
struct SharedFile(MemoryFile);

struct Handed(Arc<SharedFile>);

impl ProofFile for Handed {
    fn read(&self) -> Option<Value> {
        self.0.0.read()
    }
    fn present(&self) -> bool {
        self.0.0.present()
    }
    fn write(&self, value: &Value) -> bool {
        self.0.0.write(value)
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        self.shared.enter(|runtime| runtime.state.close());
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn table(rows: &[(Measurement, Verdict, &str)]) -> Table {
    rows.iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

impl Case {
    fn new(capability: &str, made: Made, measured: Table) -> Case {
        Case::with_file(capability, made, measured, Arc::new(SharedFile::default()))
    }

    fn with_file(capability: &str, made: Made, measured: Table, file: Arc<SharedFile>) -> Case {
        let base = scratch();
        let home = base.to_string_lossy().into_owned();
        let paths = car_config::Paths::new(
            Some(&home),
            &home,
            &|_| None,
            car_config::Os::here(false, Arc::new(NoLinks)),
        )
        .expect("paths");
        let definition = car_adv_policy::registry::definitions()
            .into_iter()
            .find(|definition| definition.id == capability)
            .expect("a shipped capability");
        let registry = Arc::new(Registry::new(vec![definition]).expect("registry"));
        let clock = Arc::new(Mutex::new(T0));
        let fake = Fake::default();
        let engine = Arc::new(Mutex::new(Some(ENGINE.to_owned())));
        let catalogs = Arc::new(Catalogs::new(locales(), Box::new(|| "en".to_owned())));
        let words: Words = Arc::new(
            move |key: &str, locale: Option<&str>, fields: &[(&str, String)]| {
                catalogs.text(key, locale, fields).ok().flatten()
            },
        );
        let world = LookWorld {
            looks: Arc::new(fake.clone()),
            words,
        };
        let proof = Arc::new(LocalProof::new(Box::new(Handed(Arc::clone(&file)))));
        let narrowing = {
            let (engine, measured) = (Arc::clone(&engine), measured.clone());
            Narrowing {
                proof,
                engine: Arc::new(move || lock(&engine).clone()),
                table: Arc::new(move |_| Some(measured.clone())),
            }
        };
        let view = object(&[
            ("status", text("ok")),
            (
                "engine",
                object(&[("found", Value::Bool(true)), ("version", text(ENGINE))]),
            ),
            (
                "capabilities",
                object(&[
                    (
                        "thread_eligibility",
                        object(&[("state", text("COMPATIBLE"))]),
                    ),
                    (
                        "outcome_observation",
                        object(&[("state", text("COMPATIBLE"))]),
                    ),
                    (
                        "not_loaded_recovery",
                        object(&[("state", text("COMPATIBLE"))]),
                    ),
                ]),
            ),
        ]);
        let ticking = Arc::clone(&clock);
        let options = Options {
            registry,
            clock: Arc::new(move || *lock(&ticking)),
            policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
            view: Some(Arc::new(move || Ok(view.clone()))),
            measured: Some(Arc::new(move || Ok(measured.clone()))),
            live: None,
            catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
            edges: Box::new(TestEdges),
            maker: Arc::new(
                move |definition: &CapabilityDef,
                      paths: &car_config::Paths|
                      -> Option<Box<dyn Code>> {
                    match (definition.id.as_str(), made) {
                        ("keep_going", Made::Plain) => keepgoing::make_with(paths, world.clone()),
                        ("keep_going", Made::Narrowed) => {
                            keepgoing::make_narrowed(paths, world.clone(), narrowing.clone())
                        }
                        ("subagent_parent", Made::Plain) => {
                            subagent::make_with(paths, world.clone())
                        }
                        ("subagent_parent", Made::Narrowed) => {
                            subagent::make_narrowed(paths, world.clone(), narrowing.clone())
                        }
                        _ => None,
                    }
                },
            ),
            tokens: Arc::new(Counter(Mutex::new(0))),
            log: None,
            auto_check: None,
        };
        let shared = Shared::new(paths, options);
        let case = Case {
            shared,
            clock,
            home: fake,
            file,
            engine,
            base,
        };
        case.arm(capability);
        case
    }

    /// Armed as a person arms it: confirming the warnings its statement shows.
    fn arm(&self, capability: &str) {
        self.shared.enter(|runtime| {
            let definition = runtime.registry.get(capability).expect("shipped").clone();
            let generation = runtime
                .state
                .meta()
                .ok()
                .and_then(|meta| meta.get("generation").cloned())
                .unwrap_or(Value::Null);
            let warnings = Value::Array(
                runtime
                    .arming()
                    .warnings(&definition, None)
                    .into_iter()
                    .map(|word| text(word.as_str()))
                    .collect(),
            );
            let answer = runtime
                .arming()
                .arm(&ArmRequest {
                    capability: text(capability),
                    state: text("armed"),
                    revision: Value::from(definition.revision),
                    generation,
                    acknowledged_version: text(ENGINE),
                    warnings,
                    also: Value::Null,
                    keep_on: Value::Bool(false),
                    actor: text("dashboard"),
                })
                .expect("armed");
            assert!(
                matches!(&answer, Value::Object(map) if map.get("done") == Some(&Value::Bool(true))),
                "{answer:?}"
            );
        });
    }

    fn now(&self) -> f64 {
        *lock(&self.clock)
    }

    fn at(&self, seconds: f64) {
        *lock(&self.clock) = T0 + seconds;
    }

    /// P8: the tick and, where it answered an errand, the errand run (outside the runtime, as core runs it). Whether
    /// an errand was answered.
    fn look(&self) -> bool {
        let view = TheView(self.now());
        let errands = self
            .shared
            .enter(|runtime| runtime.tick(&view))
            .expect("tick");
        let Some(errands) = errands else { return false };
        let mut guards = |body: &mut dyn FnMut(bool) -> Value| Ok(body(true));
        car_policy::plug::Errand::run(&errands, &view, &mut guards).expect("errand");
        true
    }

    /// P2: the words of every continuation of the capability's waiting.
    fn waiting(&self) -> Vec<String> {
        let view = TheView(self.now());
        self.shared
            .enter(|runtime| runtime.records(&view))
            .expect("records")
            .iter()
            .map(|record| match record {
                Value::Object(map) => match map.get("words").or_else(|| map.get("prompt")) {
                    Some(Value::Str(words)) => words.as_str().unwrap_or_default().to_owned(),
                    _ => format!("{record:?}"),
                },
                _ => format!("{record:?}"),
            })
            .collect()
    }

    fn keep(&self, thread: &str, count: i64, used: usize) {
        self.shared.enter(|runtime| {
            runtime
                .state
                .set_keep_going(&text(thread), &Value::from(count), &Value::Null)
                .expect("kept");
            for _ in 0..used {
                runtime
                    .state
                    .keep_going_used(&text(thread), &Value::Null)
                    .expect("used");
            }
        });
    }

    /// The local evidence as the store wrote it: (verified, contradicted, unknown, streak) of `route` on `engine`.
    fn record(&self, route: Route, engine: &str) -> Option<(i64, i64, i64, i64)> {
        let written = self.file.0.read()?;
        let proofs = car_adv_policy::proof::Proofs::parse(&written)?;
        proofs.record(route, engine).map(|record| {
            (
                record.verified,
                record.contradicted,
                record.unknown,
                record.streak,
            )
        })
    }

    fn written(&self) -> bool {
        self.file.0.present()
    }
}

/// keep_going's conversation THREAD, kept with a count of 5 of which 3 are used, its latest turn made progress.
fn keep_case(made: Made, measured: Table, plan_now: Option<Result<Vec<String>, ()>>) -> Case {
    let case = Case::new("keep_going", made, measured);
    {
        let mut home = lock(&case.home.0);
        home.turns.insert(THREAD.to_owned(), turn("t1", 5, true));
        if let Some(found) = plan_now {
            home.plans.insert(THREAD.to_owned(), found);
        }
    }
    case.keep(THREAD, 5, 3);
    case
}

fn sent(case: &Case) -> usize {
    case.waiting().len()
}

// ------------------------------------------------------------------------------------------------ keep_going (KG)

/// KF1: a plan every step of which reads as a known status - the person's count, not three; the reading kept verified.
#[test]
fn kf1_clean_plan_keeps_the_persons_count() {
    let case = keep_case(
        Made::Narrowed,
        Table::new(),
        Some(plan(&["completed", "in_progress", "pending"])),
    );
    assert!(case.look());
    assert_eq!(sent(&case), 1, "the fourth continuation of five goes");
    assert_eq!(
        case.record(Route::KeepGoingFullCount, ENGINE),
        Some((1, 0, 0, 1))
    );
    // v0.6.26's code, same world: three at most, nothing kept.
    let plain = keep_case(
        Made::Plain,
        Table::new(),
        Some(plan(&["completed", "in_progress", "pending"])),
    );
    assert!(plain.look());
    assert_eq!(sent(&plain), 0);
    assert!(!plain.written());
}

/// KF2: a status the reader does not know - three, and the engine's streak cleared (contradicted).
#[test]
fn kf2_unknown_status_keeps_to_three_and_clears_the_engine() {
    let file = Arc::new(SharedFile::default());
    let seed = LocalProof::new(Box::new(Handed(Arc::clone(&file))));
    for at in 0..3 {
        assert!(seed.record_outcome(
            Route::KeepGoingFullCount,
            ENGINE,
            Outcome::Verified,
            T0 - 10.0 + f64::from(at)
        ));
    }
    let case = Case::with_file("keep_going", Made::Narrowed, Table::new(), file);
    lock(&case.home.0)
        .turns
        .insert(THREAD.to_owned(), turn("t1", 5, true));
    lock(&case.home.0)
        .plans
        .insert(THREAD.to_owned(), plan(&["pending", "unknown"]));
    case.keep(THREAD, 5, 3);
    assert!(case.look());
    assert_eq!(sent(&case), 0, "three at most");
    assert_eq!(
        case.record(Route::KeepGoingFullCount, ENGINE),
        Some((3, 1, 0, 0))
    );
}

/// KF3 and KF4: no plan - the person's count only where the engine's record holds K verified readings in a row.
#[test]
fn kf3_kf4_no_plan_follows_the_engines_record() {
    let fresh = keep_case(Made::Narrowed, Table::new(), None);
    assert!(fresh.look());
    assert_eq!(sent(&fresh), 0, "KF4: a fresh engine keeps to three");
    assert!(
        !fresh.written(),
        "nothing is kept for a conversation with no plan"
    );

    let file = Arc::new(SharedFile::default());
    let seed = LocalProof::new(Box::new(Handed(Arc::clone(&file))));
    for at in 0..2 {
        assert!(seed.record_outcome(
            Route::KeepGoingFullCount,
            ENGINE,
            Outcome::Verified,
            T0 - 10.0 + f64::from(at)
        ));
    }
    let two = Case::with_file(
        "keep_going",
        Made::Narrowed,
        Table::new(),
        Arc::clone(&file),
    );
    lock(&two.home.0)
        .turns
        .insert(THREAD.to_owned(), turn("t1", 5, true));
    two.keep(THREAD, 5, 3);
    assert!(two.look());
    assert_eq!(sent(&two), 0, "two readings in a row are not K");
    drop(two);

    assert!(seed.record_outcome(
        Route::KeepGoingFullCount,
        ENGINE,
        Outcome::Verified,
        T0 - 5.0
    ));
    let three = Case::with_file("keep_going", Made::Narrowed, Table::new(), file);
    lock(&three.home.0)
        .turns
        .insert(THREAD.to_owned(), turn("t1", 5, true));
    three.keep(THREAD, 5, 3);
    assert!(three.look());
    assert_eq!(
        sent(&three),
        1,
        "KF3: K verified readings on this engine open the no-plan route"
    );
}

/// KF5: the engine changed - another engine's record opens nothing; on the engine it was made on it opens.
#[test]
fn kf5_another_engines_record_opens_nothing() {
    for (engine, expected) in [(ENGINE, 0), (OLDER, 1)] {
        let file = Arc::new(SharedFile::default());
        let seed = LocalProof::new(Box::new(Handed(Arc::clone(&file))));
        for at in 0..3 {
            assert!(seed.record_outcome(
                Route::KeepGoingFullCount,
                OLDER,
                Outcome::Verified,
                T0 - 10.0 + f64::from(at)
            ));
        }
        let case = Case::with_file("keep_going", Made::Narrowed, Table::new(), file);
        *lock(&case.engine) = Some(engine.to_owned());
        lock(&case.home.0)
            .turns
            .insert(THREAD.to_owned(), turn("t1", 5, true));
        case.keep(THREAD, 5, 3);
        assert!(case.look());
        assert_eq!(sent(&case), expected, "engine {engine}");
    }
}

/// KF6: a damaged file - refused, never overwritten; the per-conversation check still holds, the no-plan row keeps to
/// three.
#[test]
fn kf6_damaged_file_per_conversation_check_only() {
    let file = Arc::new(SharedFile::default());
    *lock(&file.0.text) = Some("{not json".to_owned());
    let case = Case::with_file(
        "keep_going",
        Made::Narrowed,
        Table::new(),
        Arc::clone(&file),
    );
    {
        let mut home = lock(&case.home.0);
        home.turns.insert(THREAD.to_owned(), turn("t1", 5, true));
        home.turns.insert(OTHER.to_owned(), turn("t1", 5, true));
        home.plans.insert(THREAD.to_owned(), plan(&["pending"]));
    }
    case.keep(THREAD, 5, 3);
    case.keep(OTHER, 5, 3);
    assert!(case.look());
    let words = case.waiting();
    assert_eq!(
        words.len(),
        1,
        "the clean plan's conversation alone: {words:?}"
    );
    assert_eq!(
        lock(&file.0.text).as_deref(),
        Some("{not json"),
        "never overwritten"
    );
}

/// KF7: a restart - the record persisted opens the no-plan route in a new process.
#[test]
fn kf7_restart_keeps_the_record() {
    let file = Arc::new(SharedFile::default());
    let first = Case::with_file(
        "keep_going",
        Made::Narrowed,
        Table::new(),
        Arc::clone(&file),
    );
    for (index, thread) in [THREAD, OTHER, "0a1b2c3d-0001-7000-8000-000000000003"]
        .iter()
        .enumerate()
    {
        lock(&first.home.0)
            .turns
            .insert((*thread).to_owned(), turn("t1", 5, true));
        lock(&first.home.0)
            .plans
            .insert((*thread).to_owned(), plan(&["pending", "completed"]));
        first.keep(thread, 5, index);
    }
    assert!(first.look());
    assert_eq!(
        first.record(Route::KeepGoingFullCount, ENGINE),
        Some((3, 0, 0, 3))
    );
    drop(first);
    let second = Case::with_file("keep_going", Made::Narrowed, Table::new(), file);
    lock(&second.home.0)
        .turns
        .insert(THREAD.to_owned(), turn("t1", 5, true));
    second.keep(THREAD, 5, 3);
    assert!(second.look());
    assert_eq!(sent(&second), 1);
}

/// A PASS here and a FAIL here answer v0.6.26's, and the file is never read or written; a FAIL made on another Codex is
/// unsettled (Q-B).
#[test]
fn pass_here_fail_here_are_v0626s_and_fail_elsewhere_is_unsettled() {
    let clean = || Some(plan(&["pending"]));
    let pass = keep_case(
        Made::Narrowed,
        table(&[(Measurement::Mk, Verdict::Pass, ENGINE)]),
        clean(),
    );
    assert!(pass.look());
    assert_eq!(sent(&pass), 1);
    assert!(!pass.written());
    let fail = keep_case(
        Made::Narrowed,
        table(&[(Measurement::Mk, Verdict::Fail, ENGINE)]),
        clean(),
    );
    assert!(fail.look());
    assert_eq!(
        sent(&fail),
        0,
        "a FAIL here keeps to three whatever the plan"
    );
    assert!(!fail.written());
    let elsewhere = keep_case(
        Made::Narrowed,
        table(&[(Measurement::Mk, Verdict::Fail, OLDER)]),
        clean(),
    );
    assert!(elsewhere.look());
    assert_eq!(sent(&elsewhere), 1);
    let plain = keep_case(
        Made::Plain,
        table(&[(Measurement::Mk, Verdict::Fail, OLDER)]),
        clean(),
    );
    assert!(plain.look());
    assert_eq!(sent(&plain), 0, "v0.6.26 narrows on a FAIL anywhere");
}

/// An engine that cannot be told keeps no evidence: the per-conversation check alone (a clean plan, the person's
/// count; the store never written). The count itself is the state's: a fifth use ends the row, as in v0.6.26.
#[test]
fn no_engine_keeps_nothing_and_checks_the_plan_alone() {
    let case = keep_case(Made::Narrowed, Table::new(), Some(plan(&["pending"])));
    *lock(&case.engine) = None;
    assert!(case.look());
    assert_eq!(sent(&case), 1);
    assert!(!case.written());
    let blind = keep_case(Made::Narrowed, Table::new(), None);
    *lock(&blind.engine) = None;
    assert!(blind.look());
    assert_eq!(sent(&blind), 0, "no plan and no engine: three");
}

// ------------------------------------------------------------------------------------------------ subagent_parent (SP)

fn subagent_case(made: Made, measured: Table) -> Case {
    let case = Case::new("subagent_parent", made, measured);
    {
        let mut home = lock(&case.home.0);
        home.recent = vec![THREAD.to_owned()];
        home.turns.insert(THREAD.to_owned(), turn("t1", 5, true));
        home.children.insert(
            THREAD.to_owned(),
            Ok(vec![child(CHILD, "failed"), child(CHILD2, "completed")]),
        );
    }
    case
}

/// SF1: the same stopped child seen on two looks 61 s apart - one follow-up, kept verified; v0.6.26's code never looks.
#[test]
fn sf1_seen_twice_one_follow_up() {
    let case = subagent_case(Made::Narrowed, Table::new());
    assert!(case.look());
    assert_eq!(sent(&case), 0, "one look is not two");
    case.at(61.0);
    assert!(case.look());
    let words = case.waiting();
    assert_eq!(words.len(), 1, "{words:?}");
    assert!(
        words[0].contains(CHILD) && !words[0].contains(CHILD2),
        "{words:?}"
    );
    assert_eq!(
        case.record(Route::SubagentFollowUp, ENGINE),
        Some((1, 0, 0, 1))
    );
    case.at(122.0);
    assert!(case.look());
    assert_eq!(sent(&case), 1, "never twice for one parent turn");

    let plain = subagent_case(Made::Plain, Table::new());
    assert!(!plain.look(), "v0.6.26: no look until MS passed");
    plain.at(61.0);
    assert!(!plain.look());
    assert_eq!(lock(&plain.home.0).lineage_reads, 0);
}

/// SF2: seen once, then gone - nothing; seen again later starts again.
#[test]
fn sf2_seen_once_then_gone_sends_nothing() {
    let case = subagent_case(Made::Narrowed, Table::new());
    assert!(case.look());
    lock(&case.home.0)
        .children
        .insert(THREAD.to_owned(), Ok(vec![child(CHILD2, "completed")]));
    case.at(61.0);
    assert!(case.look());
    lock(&case.home.0)
        .children
        .insert(THREAD.to_owned(), Ok(vec![child(CHILD, "failed")]));
    case.at(122.0);
    assert!(case.look());
    assert_eq!(
        sent(&case),
        0,
        "the second sighting after a gap is a first one"
    );
    case.at(183.0);
    assert!(case.look());
    assert_eq!(sent(&case), 1);
}

/// The second look's distance is empty_response's thirty seconds (looks are a minute apart at most often).
#[test]
fn the_second_look_is_thirty_seconds() {
    assert_eq!(subagent::SECOND_LOOK, 30.0);
}

/// SF4: the lineage reading raises (a missing table) - nothing, kept contradicted; an unknown status word - the same.
#[test]
fn sf4_a_reading_that_fails_its_check_adds_nothing() {
    let case = subagent_case(Made::Narrowed, Table::new());
    lock(&case.home.0)
        .children
        .insert(THREAD.to_owned(), Err(()));
    assert!(case.look());
    case.at(61.0);
    assert!(case.look());
    assert_eq!(sent(&case), 0);
    assert_eq!(
        case.record(Route::SubagentFollowUp, ENGINE),
        Some((0, 2, 0, 0))
    );

    let odd = subagent_case(Made::Narrowed, Table::new());
    lock(&odd.home.0).children.insert(
        THREAD.to_owned(),
        Ok(vec![child(CHILD, "failed"), child(CHILD2, "paused")]),
    );
    assert!(odd.look());
    odd.at(61.0);
    assert!(odd.look());
    assert_eq!(sent(&odd), 0, "a status word the reader does not know");
    assert_eq!(
        odd.record(Route::SubagentFollowUp, ENGINE),
        Some((0, 2, 0, 0))
    );
}

/// SF5: a restart between the two looks - the first sighting was memory only; it starts again.
#[test]
fn sf5_restart_between_the_looks_starts_again() {
    let file = Arc::new(SharedFile::default());
    let first = Case::with_file(
        "subagent_parent",
        Made::Narrowed,
        Table::new(),
        Arc::clone(&file),
    );
    let plant = |case: &Case| {
        let mut home = lock(&case.home.0);
        home.recent = vec![THREAD.to_owned()];
        home.turns.insert(THREAD.to_owned(), turn("t1", 5, true));
        home.children
            .insert(THREAD.to_owned(), Ok(vec![child(CHILD, "failed")]));
    };
    plant(&first);
    assert!(first.look());
    drop(first);
    let second = Case::with_file("subagent_parent", Made::Narrowed, Table::new(), file);
    plant(&second);
    second.at(61.0);
    assert!(second.look());
    assert_eq!(sent(&second), 0);
    second.at(122.0);
    assert!(second.look());
    assert_eq!(sent(&second), 1);
}

/// MS PASS here: v0.6.26's look (one look is enough, nothing kept); MS FAIL here: no look at all; MS FAIL on another
/// Codex: the self-checked look (Q-B).
#[test]
fn ms_pass_here_fail_here_and_elsewhere() {
    let pass = subagent_case(
        Made::Narrowed,
        table(&[(Measurement::Ms, Verdict::Pass, ENGINE)]),
    );
    assert!(pass.look());
    assert_eq!(sent(&pass), 1, "v0.6.26 follows up on the first look");
    assert!(!pass.written());
    let fail = subagent_case(
        Made::Narrowed,
        table(&[(Measurement::Ms, Verdict::Fail, ENGINE)]),
    );
    assert!(!fail.look());
    fail.at(61.0);
    assert!(!fail.look());
    assert!(!fail.written());
    let elsewhere = subagent_case(
        Made::Narrowed,
        table(&[(Measurement::Ms, Verdict::Fail, OLDER)]),
    );
    assert!(elsewhere.look());
    elsewhere.at(61.0);
    assert!(elsewhere.look());
    assert_eq!(sent(&elsewhere), 1);
}

/// A table that cannot be read widens nothing.
#[test]
fn no_table_no_wider_route() {
    let narrowing = Narrowing {
        proof: Arc::new(LocalProof::new(Box::new(MemoryFile::default()))),
        engine: Arc::new(|| Some(ENGINE.to_owned())),
        table: Arc::new(|_| None),
    };
    assert_eq!(narrowing.unsettled(Route::SubagentFollowUp, T0), None);
    assert_eq!(narrowing.unsettled(Route::KeepGoingFullCount, T0), None);
}

// ------------------------------------------------------------------------------------------------ the words

/// Every advanced language says both routes (seat nt-a): keep_going's `does` names MK, the three and a FAIL on the
/// version; subagent_parent's names MS and the two looks; both `risks` say what is kept on this computer and name the
/// measurement. English holds the exact sentences.
#[test]
fn every_language_says_both_routes() {
    let mut seen = 0;
    for entry in std::fs::read_dir(locales()).expect("locales") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|found| found.to_str()) != Some("json") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("catalog");
        let catalog = car_machine::json::from_str(&text).expect("JSON");
        let word = |key: &str| match &catalog {
            Value::Object(map) => match map.get(key) {
                Some(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
                _ => panic!("{} has no {key}", path.display()),
            },
            _ => panic!("not an object"),
        };
        let (kg, kg_risks) = (
            word("statement.keep_going.does"),
            word("statement.keep_going.risks"),
        );
        let (sp, sp_risks) = (
            word("statement.subagent_parent.does"),
            word("statement.subagent_parent.risks"),
        );
        let name = path.display().to_string();
        assert_eq!(kg.matches("MK").count(), 2, "{name}: {kg}");
        assert!(kg.matches('3').count() >= 2, "{name}: {kg}");
        assert_eq!(sp.matches("MS").count(), 2, "{name}: {sp}");
        assert!(
            kg_risks.contains("MK") && kg_risks.contains("Codex"),
            "{name}"
        );
        assert!(
            sp_risks.contains("MS") && sp_risks.contains("Codex"),
            "{name}"
        );
        if name.ends_with("en.json") {
            assert!(kg.contains(
                "unless the conversation's plan is read with every step's status understood; a conversation with no \
                 plan gets the count you chose once three plans in a row have been read that way"
            ));
            assert!(sp.contains("two looks at least half a minute apart"));
            assert!(kg_risks.contains("never counts as a measurement"));
            assert!(sp_risks.contains("a reading that does not check out sends nothing"));
        }
        seen += 1;
    }
    assert_eq!(seen, 22, "every advanced language");
}
