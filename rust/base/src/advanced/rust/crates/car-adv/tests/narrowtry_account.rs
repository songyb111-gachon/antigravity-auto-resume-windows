//! Seat nt-b (v0.6.27 beta.2; NARROW-TRY-DESIGN 2.7 AS, DECISIONS.md "The seven narrowed capabilities"): account_switch's
//! Sign out / Sign in / Restart button on a Codex MALR did not pass on. In a world that keeps local evidence (the
//! product's) the button is offered where MALR neither passed nor failed on the Codex in force (a FAIL made on another
//! Codex no longer narrows, Q-B), on a known engine, with the card's `unmeasured` mark; after Restart the account is
//! read back, and one that is not the account the sign-in read ends `not_followed` (no second restart offered). A FAIL
//! on the engine in force, an engine that cannot be told and v0.6.26's world keep the button hidden.
//!
//! The runtime is car-adv's real one over a scratch home; the cards' world is the test's (no Codex is asked: the
//! account reads, the switch and the restart are scripted), installed once for this process.
//!
//! Run: `cargo test --locked -p car-adv --test narrowtry_account` (in src/advanced/rust).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_control::control::account;
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::arming::ArmRequest;
use car_adv_policy::measured::Table;
use car_adv_policy::proof::Proofs;
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Point;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const OLDER: &str = "codex-cli 0.167.0-alpha.3.2";
const ID: &str = "account_switch";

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
    table: Mutex<Table>,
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
        Ok(lock(&self.0.table).clone())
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
        "car-v0627-nt-b-account-{case}-{}",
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

fn world(engine: Option<&str>, seen: Option<Option<Proofs>>, measured: &Table) -> Arc<World> {
    Arc::new(World {
        engine: engine.map(str::to_owned),
        seen: Mutex::new(seen),
        table: Mutex::new(measured.clone()),
    })
}

fn definition(shared: &Shared) -> CapabilityDef {
    shared.enter(|runtime| runtime.registry.get(ID).expect("shipped").clone())
}

/// account_switch turned on as a person does it in the Dashboard, the warnings it shows confirmed.
fn arm(shared: &Shared, engine: Option<&str>) {
    let definition = definition(shared);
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
                capability: Value::from(ID),
                state: Value::from("armed"),
                revision: Value::from(definition.revision),
                generation,
                acknowledged_version: engine.map_or(Value::Null, Value::from),
                warnings,
                also: Value::Null,
                keep_on: Value::Bool(false),
                actor: Value::from("dashboard"),
            })
            .expect("arm")
    });
    assert_eq!(get(&answer, "done"), Some(&Value::Bool(true)), "{answer:?}");
}

fn card(shared: &Shared) -> Value {
    shared.enter(|runtime| account::view(runtime).expect("the card"))
}

/// The card of an armed account_switch in a world: the engine, the evidence (None: v0.6.26's world) and the table.
fn armed_card(
    case: &str,
    engine: Option<&str>,
    seen: Option<Option<Proofs>>,
    measured: Table,
) -> Value {
    // A card reads the account through the process's one world: the tests that read take turns.
    let _serial = lock(&SERIAL);
    let shared = runtime(&home(case), &world(engine, seen, &measured), measured);
    arm(&shared, engine);
    card(&shared)
}

fn kept() -> Option<Option<Proofs>> {
    Some(Some(Proofs::default()))
}

#[test]
fn as_offered_where_malr_is_unsettled_in_a_world_that_keeps_evidence() {
    let found = armed_card("unsettled", Some(ENGINE), kept(), Table::new());
    assert_eq!(get(&found, "button"), Some(&Value::Bool(true)), "{found:?}");
    assert_eq!(get(&found, "unmeasured"), Some(&Value::Bool(true)));
    assert_eq!(get(&found, "measurement_failed"), Some(&Value::Bool(false)));
    // An unreadable file is still a world that keeps evidence: the button rests on no record (self-checked).
    let unreadable = armed_card("unreadable", Some(ENGINE), Some(None), Table::new());
    assert_eq!(get(&unreadable, "button"), Some(&Value::Bool(true)));
    // A PASS on another Codex is unsettled here.
    let other = table(&[(Measurement::Malr, Verdict::Pass, OLDER)]);
    let found = armed_card("passelsewhere", Some(ENGINE), kept(), other);
    assert_eq!(get(&found, "button"), Some(&Value::Bool(true)));
}

#[test]
fn qb_a_fail_on_another_codex_offers_it_and_keeps_the_failed_word() {
    let failed = table(&[(Measurement::Malr, Verdict::Fail, OLDER)]);
    let found = armed_card("failelsewhere", Some(ENGINE), kept(), failed);
    assert_eq!(get(&found, "button"), Some(&Value::Bool(true)), "{found:?}");
    assert_eq!(get(&found, "unmeasured"), Some(&Value::Bool(true)));
    assert_eq!(get(&found, "measurement_failed"), Some(&Value::Bool(true)));
}

#[test]
fn a_fail_here_no_engine_and_v0626s_world_keep_it_hidden() {
    let here = table(&[(Measurement::Malr, Verdict::Fail, ENGINE)]);
    for (case, engine, seen, measured) in [
        ("failhere", Some(ENGINE), kept(), here),
        ("noengine", None, kept(), Table::new()),
        ("tag", Some(ENGINE), None, Table::new()),
    ] {
        let found = armed_card(case, engine, seen, measured);
        assert_eq!(get(&found, "button"), Some(&Value::Bool(false)), "{case}");
        assert_eq!(get(&found, "unmeasured"), None, "{case}");
        assert_eq!(get(&found, "restart"), Some(&Value::Null), "{case}");
    }
}

#[test]
fn a_pass_here_is_v0626s_button_with_no_mark() {
    let passed = table(&[(Measurement::Malr, Verdict::Pass, ENGINE)]);
    for (case, seen) in [("pass", kept()), ("passtag", None)] {
        let found = armed_card(case, Some(ENGINE), seen, passed.clone());
        assert_eq!(get(&found, "button"), Some(&Value::Bool(true)), "{case}");
        assert_eq!(get(&found, "unmeasured"), None, "{case}");
    }
}

#[test]
fn off_is_refused_as_before() {
    let _serial = lock(&SERIAL);
    let shared = runtime(
        &home("off"),
        &world(Some(ENGINE), kept(), &Table::new()),
        Table::new(),
    );
    let found = card(&shared);
    assert_eq!(
        get(&found, "refusal"),
        Some(&Value::from("not_on")),
        "{found:?}"
    );
    let switched = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(get(&switched, "refusal"), Some(&Value::from("not_on")));
}

// ------------------------------------------------------------------ the switch and the restart, read back

/// The account reads the scripted world answers, in order (the last one repeats).
static READS: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn account(email: &str) -> Value {
    object(&[
        ("present", Value::Bool(true)),
        ("plan_word", Value::from("pro")),
        ("kind", Value::from("chatgpt")),
        ("email", Value::from(email)),
    ])
}

/// The cards' world, installed once for this process: the reads above, a switch that signs in, a restart that works.
fn scripted() {
    static INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INSTALLED.get_or_init(|| {
        let mut world = car_adv_control::surfaces::World::bare();
        world.account_read = Arc::new(|_| {
            let mut reads = lock(&READS);
            if reads.len() > 1 {
                reads.remove(0)
            } else {
                reads.first().cloned().unwrap_or(Value::Null)
            }
        });
        world.account_switch = Arc::new(|_| car_adv_codex::codex::account::SIGNED_IN);
        world.restart_busy = Arc::new(|_| Vec::new());
        world.restart_run = Arc::new(|_| (car_adv_codex::codex::restart::RESTARTED, None));
        assert!(
            car_adv_control::surfaces::install_world(world),
            "installed once"
        );
    });
}

static SERIAL: Mutex<()> = Mutex::new(());

fn wait(
    shared: &Shared,
    busy: &str,
    which: fn(&car_adv::runtime::Runtime) -> Option<String>,
) -> String {
    for _ in 0..500 {
        let now = shared.enter(which);
        if now.as_deref() != Some(busy) {
            return now.unwrap_or_default();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("still {busy}");
}

/// Switch then Restart on an unsettled Codex with the reads `reads`: (the switch's word, the restart's word).
fn switch_and_restart(case: &str, measured: Table, reads: Vec<Value>) -> (String, String, Value) {
    let _serial = lock(&SERIAL);
    scripted();
    *lock(&READS) = reads;
    let shared = runtime(
        &home(case),
        &world(Some(ENGINE), kept(), &measured),
        measured,
    );
    arm(&shared, Some(ENGINE));
    let switched = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        get(&switched, "switch"),
        Some(&Value::from("waiting")),
        "{switched:?}"
    );
    let signed = wait(&shared, account::WAITING, |runtime| {
        account::switching(runtime)
    });
    let mut now = Map::new();
    now.insert(Str::from("now"), Value::Bool(true));
    let asked = shared.enter(|runtime| account::restart(runtime, &now).expect("restart"));
    assert_eq!(
        get(&asked, "restart"),
        Some(&Value::from("restarting")),
        "{asked:?}"
    );
    let restarted = wait(&shared, account::RESTARTING, |runtime| {
        account::restarting(runtime)
    });
    (signed, restarted, card(&shared))
}

#[test]
fn af1_af4_the_restart_is_read_back() {
    let (signed, restarted, found) = switch_and_restart(
        "followed",
        Table::new(),
        vec![account("new@example.com"), account("new@example.com")],
    );
    assert_eq!(
        (signed.as_str(), restarted.as_str()),
        ("signed_in", "restarted")
    );
    assert_eq!(get(&found, "restart"), Some(&Value::from("restarted")));
    let (_, restarted, found) = switch_and_restart(
        "notfollowed",
        Table::new(),
        vec![account("new@example.com"), account("old@example.com")],
    );
    assert_eq!(restarted, account::NOT_FOLLOWED);
    assert_eq!(get(&found, "restart"), Some(&Value::from("not_followed")));
    assert_eq!(
        get(&found, "button"),
        Some(&Value::Bool(true)),
        "the switch is offered again, no restart"
    );
    // A PASS on the engine in force: the restart is v0.6.26's, not read back.
    let passed = table(&[(Measurement::Malr, Verdict::Pass, ENGINE)]);
    let (_, restarted, _) = switch_and_restart(
        "passnotread",
        passed,
        vec![account("new@example.com"), account("old@example.com")],
    );
    assert_eq!(restarted, "restarted");
}

/// b2fix (beta.2 review): the restart is judged by the account's identity (its address, in any case), not by the card's
/// view of it. Codex refreshes its sign-in at start and the plan comes with it, so the same account may read back with
/// another plan word: that is still the account the sign-in read. Two addresses the card masks alike are not.
#[test]
fn af4_the_restart_is_judged_by_the_accounts_identity() {
    let planned = |email: &str, plan: &str| {
        let mut found = account(email);
        if let Value::Object(map) = &mut found {
            map.insert(Str::from("plan_word"), Value::from(plan));
        }
        found
    };
    let (_, restarted, found) = switch_and_restart(
        "planchanged",
        Table::new(),
        vec![
            planned("new@example.com", "plus"),
            planned("New@Example.com", "pro"),
        ],
    );
    assert_eq!(restarted, "restarted", "same account, another plan word");
    assert_eq!(get(&found, "restart"), Some(&Value::from("restarted")));
    let (_, restarted, _) = switch_and_restart(
        "maskedalike",
        Table::new(),
        vec![account("ann@example.com"), account("amy@example.com")],
    );
    assert_eq!(
        restarted,
        account::NOT_FOLLOWED,
        "another account, masked alike"
    );
}
