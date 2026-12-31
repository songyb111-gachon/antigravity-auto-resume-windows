//! Seat d15f (D15-PANIC-PLAN 1.1, after seat d15e): the request-thread `except Exception` arms of v0.6.26's
//! control/account.py and control/autoswitch.py. A panic inside one of them today leaves surfaces.answer, and the plug's
//! guard (car-policy `PlugHolder::ask`) counts a failed hook and answers DEFER, so the bridge says "unknown command" -
//! where v0.6.26 answered the card or the refusal, and where a switch, a restart, Read usage, Add an account or Switch to
//! this account had already been marked running, that card stayed busy until the watcher restarted. Each test reaches
//! one span through a seam the harness owns: the World's `spawn`, the measurements' table, the clock, the Codex home -
//! the last three armed by the World slot that runs just before the span, so nothing before it panics. The harness is
//! `ntr_account.rs`'s. Scratch homes under %TEMP%; no Codex is asked; seals are a stand-in, never DPAPI.
//!
//! Run: `cargo test --locked -p car-adv --test d15_request` (in src/advanced/rust).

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
        "car-v0627-d15-request-{case}-{}",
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
    // The waiting capabilities `measured` lets out are offered too (the saved accounts' switch).
    let mut definitions = car_adv_policy::registry::definitions();
    definitions.extend(car_adv_policy::registry::offered(&measured));
    let registry = Arc::new(Registry::new(definitions).expect("registry"));
    let options = Options {
        registry,
        clock: Arc::new(clock),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: {
            let world = Arc::clone(world);
            Some(Arc::new(move || Ok(world.view())))
        },
        measured: Some(Arc::new(move || measured_of(&measured))),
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

fn kept() -> Option<Option<Proofs>> {
    Some(Some(Proofs::default()))
}

// ------------------------------------------------------------------------------------- the scripted, panicking world

/// What panics now (the test that sets it holds SERIAL). `arm_*`: the World slot that runs just before the span sets
/// the fault itself.
#[derive(Clone, Copy)]
struct Faults {
    spawn: bool,
    arm_measured: bool,
    measured: bool,
    /// The next measurements' read panics, and only that one.
    measured_once: bool,
    arm_clock: bool,
    clock_on: Option<std::thread::ThreadId>,
    codex_home: bool,
}

const NONE: Faults = Faults {
    spawn: false,
    arm_measured: false,
    measured: false,
    measured_once: false,
    arm_clock: false,
    clock_on: None,
    codex_home: false,
};

static FAULTS: Mutex<Faults> = Mutex::new(NONE);

static SERIAL: Mutex<()> = Mutex::new(());

fn faults() -> Faults {
    *lock(&FAULTS)
}

/// The clock, which panics on the thread the restart's busy check armed it on.
fn clock() -> f64 {
    if faults().clock_on == Some(std::thread::current().id()) {
        panic!("the clock failed");
    }
    T0
}

/// The measurements' table (the runtime's `measured`): Some while it reads, a panic once armed.
fn measured_of(table: &Table) -> Result<Table, car_adv_policy::seam::Unavailable> {
    {
        let mut held = lock(&FAULTS);
        let once = std::mem::replace(&mut held.measured_once, false);
        assert!(
            !held.measured && !once,
            "the measurements could not be read"
        );
    }
    Ok(table.clone())
}

static CODEX_HOMES: Mutex<Option<PathBuf>> = Mutex::new(None);

fn scripted() {
    static INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INSTALLED.get_or_init(|| {
        car_adv_codex::codex::live_profiles::install_seal(Box::new(|data: &[u8], _| {
            Ok(data.to_vec())
        }));
        car_adv_codex::codex::home::install_codex_home(Box::new(|_| {
            assert!(!faults().codex_home, "the Codex home could not be told");
            lock(&CODEX_HOMES)
                .as_ref()
                .map(|home| home.to_string_lossy().into_owned())
                .ok_or_else(|| car_adv::capabilities::Raised::new("OSError"))
        }));
        let mut world = car_adv_control::surfaces::World::bare();
        world.account_read = Arc::new(|_| {
            let mut held = lock(&FAULTS);
            if held.arm_measured {
                held.measured = true;
            }
            object(&[
                ("present", Value::Bool(true)),
                ("plan_word", Value::from("pro")),
                ("kind", Value::from("chatgpt")),
                ("email", Value::from("new@example.com")),
            ])
        });
        world.account_switch = Arc::new(|_| car_adv_codex::codex::account::SIGNED_IN);
        world.restart_busy = Arc::new(|_| {
            let mut held = lock(&FAULTS);
            if held.arm_clock {
                held.clock_on = Some(std::thread::current().id());
            }
            Vec::new()
        });
        world.restart_run = Arc::new(|_| (car_adv_codex::codex::restart::RESTARTED, None));
        world.spawn = Arc::new(|job| {
            assert!(!faults().spawn, "the thread could not be started");
            std::thread::Builder::new()
                .name("account-switch".into())
                .spawn(job)
                .is_ok()
        });
        world.accounts_add = Arc::new(|_, _| Ok(Some("added".to_owned())));
        world.accounts_put_in = Arc::new(|_, _, _, _| Ok(car_adv_codex::codex::swap::SWITCHED));
        world.accounts_busy = Arc::new(|_| false);
        world.other_engine = Arc::new(|| false);
        assert!(
            car_adv_control::surfaces::install_world(world),
            "installed once"
        );
    });
}

fn passed() -> Table {
    table(&[
        (Measurement::Malr, Verdict::Pass, ENGINE),
        (Measurement::Mprofile, Verdict::Pass, ENGINE),
        (Measurement::Mswap, Verdict::Pass, ENGINE),
    ])
}

/// A scratch installation with account_switch armed (and the saved accounts' switch offered), `set` in force.
fn armed(case: &str, set: Faults) -> (Arc<Shared>, PathBuf) {
    scripted();
    *lock(&FAULTS) = NONE;
    let base = home(case);
    let codex = base.join("codex");
    std::fs::create_dir_all(&codex).expect("codex home");
    std::fs::write(codex.join("auth.json"), b"{}").expect("sign-in file");
    *lock(&CODEX_HOMES) = Some(codex);
    let shared = runtime(&base, &world(Some(ENGINE), kept(), &passed()), passed());
    arm(&shared, Some(ENGINE));
    *lock(&FAULTS) = set;
    (shared, base)
}

fn settled(
    shared: &Shared,
    busy: &str,
    which: impl Fn(&car_adv::runtime::Runtime) -> Option<String>,
) -> String {
    for _ in 0..500 {
        let now = shared.enter(&which);
        if now.as_deref() != Some(busy) {
            return now.unwrap_or_default();
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("still {busy}");
}

fn restart_now(shared: &Shared) -> Value {
    let mut now = Map::new();
    now.insert(Str::from("now"), Value::Bool(true));
    shared.enter(|runtime| account::restart(runtime, &now).expect("restart"))
}

fn word_of(card: &Value, name: &str) -> Option<String> {
    get(card, name).and_then(|word| match word {
        Value::Str(word) => word.as_str().map(str::to_owned),
        _ => None,
    })
}

fn accounts(runtime: &car_adv::runtime::Runtime) -> Value {
    car_adv_control::control::autoswitch::view(runtime, None, Some(Value::Null), Some(T0))
        .expect("the card")
}

fn unavailable(answer: &Value) {
    assert_eq!(
        get(answer, "refusal"),
        Some(&Value::from("state_unavailable")),
        "{answer:?}"
    );
}

// ------------------------------------------------------------------------------------------------ account_switch

/// account.py:78-82 (`offered`, `except Exception: return False`) as the card's button, and 88-91 (`failed`, the same):
/// a measurements' read that panics after the card's own account read offers no button and says no failure.
#[test]
fn the_card_whose_measurement_read_panics_offers_no_button() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        arm_measured: true,
        ..NONE
    };
    let (shared, _) = armed("button", faults);
    let card = shared.enter(|runtime| account::view(runtime).expect("card"));
    *lock(&FAULTS) = NONE;
    assert_eq!(get(&card, "done"), Some(&Value::Bool(true)), "{card:?}");
    assert_eq!(get(&card, "button"), Some(&Value::Bool(false)), "{card:?}");
    assert_eq!(
        get(&card, "measurement_failed"),
        Some(&Value::Bool(false)),
        "{card:?}"
    );
    assert_eq!(get(&card, "restart"), Some(&Value::Null), "{card:?}");
}

/// account.py:78-82 through the switch: a raise inside `offered` alone (the next `states` reads again) - `offered`
/// False, the capability still armed, SWITCH_UNMEASURED, as v0.6.26.
#[test]
fn a_switch_whose_measurement_read_panics_is_refused_unmeasured() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        measured_once: true,
        ..NONE
    };
    let (shared, _) = armed("offered", faults);
    let asked = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    *lock(&FAULTS) = NONE;
    assert_eq!(
        get(&asked, "refusal"),
        Some(&Value::from("switch_unmeasured")),
        "{asked:?}"
    );
    assert_eq!(
        shared.enter(|runtime| account::switching(runtime)),
        None,
        "nothing was left waiting"
    );
}

/// account.py:126-130 (`_count`, `except Exception: pass`): the restart asked is counted after it was marked
/// restarting; a count that panics still starts it.
#[test]
fn a_restart_whose_count_panics_still_runs() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed("count", NONE);
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
    lock(&FAULTS).arm_clock = true;
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| restart_now(&shared)));
    *lock(&FAULTS) = NONE;
    let asked = asked.expect("the restart was answered");
    assert_eq!(
        get(&asked, "restart"),
        Some(&Value::from("restarting")),
        "{asked:?}"
    );
    assert_eq!(
        settled(&shared, account::RESTARTING, |runtime| account::restarting(
            runtime
        )),
        "restarted"
    );
}

/// account.py:170-175: a start that raised - FAILED, STATE_UNAVAILABLE; nothing left waiting.
#[test]
fn a_switch_whose_start_panics_is_failed() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed(
        "switchstart",
        Faults {
            spawn: true,
            ..NONE
        },
    );
    let asked = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    *lock(&FAULTS) = NONE;
    unavailable(&asked);
    assert_eq!(
        shared
            .enter(|runtime| account::switching(runtime))
            .as_deref(),
        Some("failed")
    );
}

/// account.py:221-226: a start that raised - restarts.FAILED, STATE_UNAVAILABLE; nothing left restarting.
#[test]
fn a_restart_whose_start_panics_is_failed() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed("restartstart", NONE);
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
    lock(&FAULTS).spawn = true;
    let asked = restart_now(&shared);
    *lock(&FAULTS) = NONE;
    unavailable(&asked);
    assert_eq!(
        shared
            .enter(|runtime| account::restarting(runtime))
            .as_deref(),
        Some(car_adv_codex::codex::restart::FAILED)
    );
}

// ------------------------------------------------------------------------------------------------ saved accounts

/// autoswitch.py:214-219: Read usage's start that raised - UNKNOWN, STATE_UNAVAILABLE; nothing left reading.
#[test]
fn a_read_usage_whose_start_panics_is_unknown() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed(
        "readstart",
        Faults {
            spawn: true,
            ..NONE
        },
    );
    let asked = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::read(runtime, Some(T0)).expect("read")
    });
    *lock(&FAULTS) = NONE;
    unavailable(&asked);
    // Under the runtime's own home: `Paths` resolves the folder, so a short-spelled TEMP (a runner's) is another key.
    let home = shared.enter(|runtime| PathBuf::from(&runtime.paths.home));
    let reading =
        car_adv_control::control::autoswitch::reading_of(&home).and_then(|reading| reading.state);
    assert_eq!(reading.as_deref(), Some("unknown"));
}

/// autoswitch.py:295-300: Add an account's start that raised - NOT_ADDED, STATE_UNAVAILABLE.
#[test]
fn an_add_whose_start_panics_is_not_added() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed(
        "addstart",
        Faults {
            spawn: true,
            ..NONE
        },
    );
    let asked =
        shared.enter(|runtime| car_adv_control::control::autoswitch::add(runtime).expect("add"));
    *lock(&FAULTS) = NONE;
    unavailable(&asked);
    let card = shared.enter(accounts);
    assert_eq!(
        word_of(&card, "add_state").as_deref(),
        Some("not_added"),
        "{card:?}"
    );
}

/// autoswitch.py:436-440: Switch to this account's start that raised - the switching entry dropped, STATE_UNAVAILABLE.
#[test]
fn a_switch_to_whose_start_panics_leaves_nothing_switching() {
    let _serial = lock(&SERIAL);
    let (shared, base) = armed("switchtostart", NONE);
    let store = car_adv_control::control::autoswitch::saved(&paths_of(&base));
    let id = store
        .save(
            br#"{"auth_mode":"chatgpt"}"#,
            &Value::from("other@example.com"),
            &Value::from("pro"),
        )
        .expect("a saved account");
    lock(&FAULTS).spawn = true;
    let mut argument = Map::new();
    argument.insert(Str::from("id"), Value::from(id.as_str()));
    let asked = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::switch(runtime, &Value::Object(argument))
            .expect("switch")
    });
    *lock(&FAULTS) = NONE;
    unavailable(&asked);
    let card = shared.enter(accounts);
    assert_eq!(get(&card, "switch_state"), Some(&Value::Null), "{card:?}");
}

/// autoswitch.py:108-112: the card's sign-in word, `_codex_home(runtime)` inside the try - UNREADABLE.
#[test]
fn the_accounts_card_whose_codex_home_panics_says_unreadable() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed(
        "usable",
        Faults {
            codex_home: true,
            ..NONE
        },
    );
    let card = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shared.enter(accounts)));
    *lock(&FAULTS) = NONE;
    let card = card.expect("the card was answered");
    assert_eq!(
        word_of(&card, "store").as_deref(),
        Some("unreadable"),
        "{card:?}"
    );
}

/// autoswitch.py:319-323: Delete all's Codex home, `except Exception: codex_home = None` - the saved accounts still go.
#[test]
fn a_delete_all_whose_codex_home_panics_still_deletes() {
    let _serial = lock(&SERIAL);
    let (shared, base) = armed("deleteall", NONE);
    let store = car_adv_control::control::autoswitch::saved(&paths_of(&base));
    store
        .save(
            br#"{"auth_mode":"chatgpt"}"#,
            &Value::from("other@example.com"),
            &Value::from("pro"),
        )
        .expect("a saved account");
    lock(&FAULTS).codex_home = true;
    let argument = object(&[("all", Value::Bool(true))]);
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        shared.enter(|runtime| {
            car_adv_control::control::autoswitch::delete(runtime, &argument).expect("delete")
        })
    }));
    *lock(&FAULTS) = NONE;
    let asked = asked.expect("the delete was answered");
    assert_eq!(get(&asked, "deleted"), Some(&Value::from(1)), "{asked:?}");
    assert!(store.ids().is_empty());
}
