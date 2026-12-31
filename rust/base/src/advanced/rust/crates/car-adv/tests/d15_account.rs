//! Seat d15e (D15-PANIC-PLAN 3.2, the "account-switch" job): a fault inside account_switch's switch or restart job, or
//! inside the saved accounts' Read usage, Add an account or Switch to this account job, settles the card as v0.6.26's
//! `except Exception` arm did (control/account.py, control/autoswitch.py), where before the job's thread ended and the
//! card kept "waiting" (or "restarting", "reading", "switching") until the watcher restarted. The harness is
//! `ntr_account.rs`'s; the cards' world is scripted and each of its slots can be told to panic. Scratch homes under
//! %TEMP%; no Codex is asked; seals are a stand-in, never DPAPI.
//!
//! Run: `cargo test --locked -p car-adv --test d15_account` (in src/advanced/rust).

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
        "car-v0627-d15-account-{case}-{}",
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

fn kept() -> Option<Option<Proofs>> {
    Some(Some(Proofs::default()))
}

// ------------------------------------------------------------------------------------- the scripted, panicking world

/// Which of the world's slots panic now (the test that sets them holds SERIAL).
#[derive(Default, Clone, Copy)]
struct Faults {
    switch: bool,
    read: bool,
    restart: bool,
    add: bool,
    put_in: bool,
    read_one: bool,
    /// The clock panics on the job's thread only (the stamp's and the journal's reads after a person's switch).
    clock: bool,
}

static FAULTS: Mutex<Faults> = Mutex::new(Faults {
    switch: false,
    read: false,
    restart: false,
    add: false,
    put_in: false,
    read_one: false,
    clock: false,
});

static SERIAL: Mutex<()> = Mutex::new(());

fn faults() -> Faults {
    *lock(&FAULTS)
}

fn clock() -> f64 {
    if faults().clock && std::thread::current().name() == Some("account-switch") {
        panic!("the clock failed on the job's thread");
    }
    T0
}

fn account_of(email: &str) -> Value {
    object(&[
        ("present", Value::Bool(true)),
        ("plan_word", Value::from("pro")),
        ("kind", Value::from("chatgpt")),
        ("email", Value::from(email)),
    ])
}

/// Each test's own Codex home (the scratch home's `codex`), answered through the product's codex_home seam.
static CODEX_HOMES: Mutex<Option<PathBuf>> = Mutex::new(None);

fn scripted() {
    static INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INSTALLED.get_or_init(|| {
        car_adv_codex::codex::live_profiles::install_seal(Box::new(|data: &[u8], _| {
            Ok(data.to_vec())
        }));
        car_adv_codex::codex::home::install_codex_home(Box::new(|_| {
            lock(&CODEX_HOMES)
                .as_ref()
                .map(|home| home.to_string_lossy().into_owned())
                .ok_or_else(|| car_adv::capabilities::Raised::new("OSError"))
        }));
        let mut world = car_adv_control::surfaces::World::bare();
        world.account_read = Arc::new(|_| {
            assert!(!faults().read, "the account read failed");
            account_of("new@example.com")
        });
        world.account_switch = Arc::new(|_| {
            assert!(!faults().switch, "the sign-in failed");
            car_adv_codex::codex::account::SIGNED_IN
        });
        world.restart_busy = Arc::new(|_| Vec::new());
        world.restart_run = Arc::new(|_| {
            assert!(!faults().restart, "the restart failed");
            (car_adv_codex::codex::restart::RESTARTED, None)
        });
        world.accounts_add = Arc::new(|_, _| {
            assert!(!faults().add, "the login failed");
            Ok(Some("added".to_owned()))
        });
        world.accounts_put_in = Arc::new(|_, _, _, _| {
            assert!(!faults().put_in, "the put-in failed");
            Ok(car_adv_codex::codex::swap::SWITCHED)
        });
        world.accounts_read_one = Arc::new(|_, _, _, _| {
            assert!(!faults().read_one, "the saved account's read failed");
            let mut found = Map::new();
            found.insert(Str::from("present"), Value::Bool(true));
            Ok(found)
        });
        world.accounts_busy = Arc::new(|_| false);
        world.other_engine = Arc::new(|| false);
        assert!(
            car_adv_control::surfaces::install_world(world),
            "installed once"
        );
    });
}

/// A scratch installation with account_switch armed (MALR as `measured` says), the faults `set` in force.
fn armed(case: &str, measured: Table, set: Faults) -> (Arc<Shared>, PathBuf) {
    scripted();
    *lock(&FAULTS) = Faults::default();
    let base = home(case);
    let codex = base.join("codex");
    std::fs::create_dir_all(&codex).expect("codex home");
    std::fs::write(codex.join("auth.json"), b"{}").expect("sign-in file");
    *lock(&CODEX_HOMES) = Some(codex);
    let shared = runtime(&base, &world(Some(ENGINE), kept(), &measured), measured);
    arm(&shared, Some(ENGINE));
    *lock(&FAULTS) = set;
    (shared, base)
}

fn passed() -> Table {
    table(&[(Measurement::Malr, Verdict::Pass, ENGINE)])
}

/// The word `which` reads once it is no longer `busy` (five seconds at most; a job that died keeps it for good).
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
    panic!("still {busy}: the job ended without settling the card");
}

/// Read usage's state under the runtime's own home: `Paths` resolves the folder (`Path.resolve()`), so on a runner whose
/// TEMP is spelled short (`C:\Users\RUNNER~1\...`) the scratch folder as made is not the key the job writes under.
fn reading_state(runtime: &car_adv::runtime::Runtime) -> Option<String> {
    car_adv_control::control::autoswitch::reading_of(Path::new(&runtime.paths.home))
        .and_then(|reading| reading.state)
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

// ------------------------------------------------------------------------------- account_switch's switch and restart

/// account.py:153-156 `try: outcome = work(paths) except Exception: outcome = account.FAILED`.
#[test]
fn a_sign_in_that_panics_is_recorded_failed() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        switch: true,
        ..Faults::default()
    };
    let (shared, _) = armed("switch", passed(), faults);
    let asked = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        get(&asked, "switch"),
        Some(&Value::from("waiting")),
        "{asked:?}"
    );
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "failed"
    );
    let card = shared.enter(|runtime| account::view(runtime).expect("card"));
    assert_eq!(
        get(&card, "switch"),
        Some(&Value::from("failed")),
        "{card:?}"
    );
    // Nothing is left waiting: the switch may be asked again.
    *lock(&FAULTS) = Faults::default();
    let again = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        get(&again, "switch"),
        Some(&Value::from("waiting")),
        "{again:?}"
    );
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
}

/// account.py:159-163: the sign-in's read, `except Exception: shown = _shown(account.parse(None))` - signed in, the
/// restart asked, the card's account unknown.
#[test]
fn a_sign_in_read_that_panics_keeps_signed_in_with_no_account() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        read: true,
        ..Faults::default()
    };
    let (shared, _) = armed("signinread", passed(), faults);
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
    assert_eq!(
        shared
            .enter(|runtime| account::restarting(runtime))
            .as_deref(),
        Some(account::ASK)
    );
    let card = shared.enter(|runtime| account::view(runtime).expect("card"));
    assert_eq!(get(&card, "present"), Some(&Value::Null), "{card:?}");
    assert_eq!(get(&card, "restart"), Some(&Value::from("ask")), "{card:?}");
}

/// account.py:211-214 `try: outcome, how = work(paths) except Exception: outcome, how = restarts.FAILED, None`.
#[test]
fn a_restart_that_panics_is_recorded_failed() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed("restart", passed(), Faults::default());
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
    lock(&FAULTS).restart = true;
    let asked = restart_now(&shared);
    assert_eq!(
        get(&asked, "restart"),
        Some(&Value::from("restarting")),
        "{asked:?}"
    );
    let failed = car_adv_codex::codex::restart::FAILED;
    assert_eq!(
        settled(&shared, account::RESTARTING, |runtime| account::restarting(
            runtime
        )),
        failed
    );
    let card = shared.enter(|runtime| account::view(runtime).expect("card"));
    assert_eq!(
        get(&card, "restart"),
        Some(&Value::from(failed)),
        "{card:?}"
    );
}

/// Seat nt-b's read-back (no v0.6.26 twin): a read that panics is one that failed, as the sign-in's read above - the
/// restart stays `restarted` (NTR-4: nothing showed the old account).
#[test]
fn a_restart_read_back_that_panics_stays_restarted() {
    let _serial = lock(&SERIAL);
    let (shared, _) = armed("readback", Table::new(), Faults::default());
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        settled(&shared, account::WAITING, |runtime| account::switching(
            runtime
        )),
        "signed_in"
    );
    lock(&FAULTS).read = true;
    restart_now(&shared);
    assert_eq!(
        settled(&shared, account::RESTARTING, |runtime| account::restarting(
            runtime
        )),
        "restarted"
    );
}

// -------------------------------------------------------------------------- the saved accounts' jobs (autoswitch.py)

fn accounts(runtime: &car_adv::runtime::Runtime) -> Value {
    car_adv_control::control::autoswitch::view(runtime, None, Some(Value::Null), Some(T0))
        .expect("the card")
}

/// autoswitch.py:207-211 and 238-241: Read usage's `try: ended = read_all(...) except Exception: ended = UNKNOWN`, and
/// read_all's `try: current = identity(read_real()) except Exception: current = None` (UNKNOWN as well).
#[test]
fn a_read_usage_whose_account_read_panics_ends_unknown() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        read: true,
        ..Faults::default()
    };
    let (shared, _) = armed("readusage", passed(), faults);
    let asked = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::read(runtime, Some(T0)).expect("read")
    });
    assert_eq!(
        get(&asked, "started"),
        Some(&Value::Bool(true)),
        "{asked:?}"
    );
    let ended = settled(&shared, "reading", reading_state);
    assert_eq!(ended, "unknown");
}

/// autoswitch.py:207-211 alone: a saved account's own read raised past read_all's `except Locked` - UNKNOWN, the saved
/// accounts' lock let go (the next Read usage of an hour later is not held).
#[test]
fn a_read_usage_whose_saved_account_read_panics_ends_unknown() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        read_one: true,
        ..Faults::default()
    };
    let (shared, base) = armed("readone", passed(), Faults::default());
    let store = car_adv_control::control::autoswitch::saved(&paths_of(&base));
    store
        .save(
            br#"{"auth_mode":"chatgpt"}"#,
            &Value::from("other@example.com"),
            &Value::from("pro"),
        )
        .expect("a saved account");
    *lock(&FAULTS) = faults;
    shared.enter(|runtime| {
        car_adv_control::control::autoswitch::read(runtime, Some(T0)).expect("read")
    });
    let ended = settled(&shared, "reading", reading_state);
    assert_eq!(ended, "unknown");
    assert!(
        store.locked(0.0, || Ok(())).is_ok(),
        "the saved accounts are let go"
    );
}

/// autoswitch.py:288-292 `try: added = run(...) is not None except Exception: added = False`.
#[test]
fn an_add_that_panics_is_not_added() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        add: true,
        ..Faults::default()
    };
    let (shared, _) = armed("add", passed(), faults);
    let asked =
        shared.enter(|runtime| car_adv_control::control::autoswitch::add(runtime).expect("add"));
    assert_eq!(
        get(&asked, "add_state"),
        Some(&Value::from("waiting")),
        "{asked:?}"
    );
    let ended = settled(&shared, "waiting", |runtime| {
        word_of(&accounts(runtime), "add_state")
    });
    assert_eq!(ended, "not_added");
}

/// A person's Switch to this account on a saved account (`id`) of a scratch installation.
fn switch_to(case: &str, set: Faults) -> String {
    // The saved accounts' switch is offered where its own measurements passed too.
    let measured = table(&[
        (Measurement::Malr, Verdict::Pass, ENGINE),
        (Measurement::Mprofile, Verdict::Pass, ENGINE),
        (Measurement::Mswap, Verdict::Pass, ENGINE),
    ]);
    let (shared, base) = armed(case, measured, Faults::default());
    let store = car_adv_control::control::autoswitch::saved(&paths_of(&base));
    let id = store
        .save(
            br#"{"auth_mode":"chatgpt"}"#,
            &Value::from("other@example.com"),
            &Value::from("pro"),
        )
        .expect("a saved account");
    *lock(&FAULTS) = set;
    let mut argument = Map::new();
    argument.insert(Str::from("id"), Value::from(id.as_str()));
    let asked = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::switch(runtime, &Value::Object(argument))
            .expect("switch")
    });
    assert_eq!(
        get(&asked, "switch_state"),
        Some(&Value::from("switching")),
        "{asked:?}"
    );
    settled(&shared, "switching", |runtime| {
        word_of(&accounts(runtime), "switch_state")
    })
}

/// autoswitch.py:416-419 `try: outcome, _closed = code.put_in(...) except Exception: outcome = "failed"`.
#[test]
fn a_switch_to_whose_put_in_panics_is_failed() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        put_in: true,
        ..Faults::default()
    };
    assert_eq!(switch_to("putin", faults), "failed");
}

/// autoswitch.py:423-427 (the stamp, `except Exception: pass`) and 355-363 (`_journal`, each capability's `except
/// Exception: pass`): the switch done is still told switched.
#[test]
fn a_switch_to_whose_stamp_and_journal_panic_is_still_switched() {
    let _serial = lock(&SERIAL);
    let faults = Faults {
        clock: true,
        ..Faults::default()
    };
    assert_eq!(switch_to("stamp", faults), "switched");
}
