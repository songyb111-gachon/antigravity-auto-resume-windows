//! Seat acctmask (issue #74): the account card and the saved accounts' list read each address the same - masked among
//! the saved accounts (`accounts::masks`), or whole where account_auto_switch's Show full email addresses is on - and
//! nothing the product writes or hands a diagnostics bundle carries an address or a mask's extra letters. The harness is
//! seat nt-b's (`narrowtry_account.rs` by way of `ntr_account.rs`), copied whole so its private helpers serve. Scratch
//! homes under %TEMP%; the cards' world is scripted; the profiles' seal is the proxy's stand-in; no Codex is asked.
//!
//! Run: `cargo test --locked -p car-adv --test acctmask_card` (in src/advanced/rust).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_control::control::account;
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey};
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
    let base =
        std::env::temp_dir().join(format!("car-v0627-acctmask-{case}-{}", std::process::id()));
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

fn runtime(base: &Path, world: &Arc<World>, measured: Table) -> Arc<Shared> {
    // Seat acctmask: and the waiting capabilities, as once their measurements passed (account_auto_switch among them).
    let mut shipped = car_adv_policy::registry::definitions();
    shipped.extend(
        car_adv_policy::registry::waiting()
            .into_iter()
            .map(|(definition, _)| definition),
    );
    let registry = Arc::new(Registry::new(shipped).expect("registry"));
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

fn kept() -> Option<Option<Proofs>> {
    Some(Some(Proofs::default()))
}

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
        // Seat fullemail2: and Switch to this account on the saved accounts' card - a scratch Codex home with a sign-in
        // file, a put-in that switches, and a job thread that says when it has ended.
        car_adv_codex::codex::home::install_codex_home(Box::new(|_| {
            lock(&CODEX_HOME)
                .as_ref()
                .map(|home| home.to_string_lossy().into_owned())
                .ok_or_else(|| car_adv::capabilities::Raised::new("OSError"))
        }));
        world.accounts_put_in = Arc::new(|_, _, _, _| Ok(car_adv_codex::codex::swap::SWITCHED));
        world.accounts_busy = Arc::new(|_| false);
        world.spawn = Arc::new(|job| {
            std::thread::Builder::new()
                .name("account-switch".into())
                .spawn(move || {
                    job();
                    SWITCH_ENDED.store(true, std::sync::atomic::Ordering::SeqCst);
                })
                .is_ok()
        });
        assert!(
            car_adv_control::surfaces::install_world(world),
            "installed once"
        );
    });
}

static SERIAL: Mutex<()> = Mutex::new(());
/// Seat fullemail2: the scratch Codex home of the case running, and whether the switch's job has ended.
static CODEX_HOME: Mutex<Option<PathBuf>> = Mutex::new(None);
static SWITCH_ENDED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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

// ------------------------------------------------------------------ seat acctmask (#74)

const ACCOUNTS: &str = "account_auto_switch";
const SAVED: [&str; 3] = ["umeyir@gmail.com", "ugur@gmail.com", "zed@example.org"];

/// The profiles' seal for this process: the stand-in the advanced proxy uses (the bytes as they are), never DPAPI.
fn plain_seal() {
    car_adv_codex::codex::live_profiles::install_seal(Box::new(|data: &[u8], _| Ok(data.to_vec())));
}

/// A scratch home with SAVED kept as saved accounts, account_switch on, the card reading `card_email`.
fn with_accounts(case: &str, card_email: &str) -> (PathBuf, Arc<Shared>) {
    scripted();
    plain_seal();
    *lock(&READS) = vec![account(card_email)];
    let base = home(case);
    let codex = base.join("codex");
    std::fs::create_dir_all(&codex).expect("codex home");
    std::fs::write(codex.join("auth.json"), b"{}").expect("sign-in file");
    *lock(&CODEX_HOME) = Some(codex);
    let measured = Table::new();
    let shared = runtime(&base, &world(Some(ENGINE), kept(), &measured), measured);
    let store = car_adv_control::control::autoswitch::saved(&paths_of(&base));
    for email in SAVED {
        store
            .save(
                br#"{"tokens": {"a": 1}}"#,
                &Value::from(email),
                &Value::from("plus"),
            )
            .expect("saved");
    }
    arm(&shared, Some(ENGINE));
    (base, shared)
}

fn generation(shared: &Shared) -> Value {
    shared.enter(|runtime| {
        runtime
            .state
            .meta()
            .ok()
            .and_then(|meta| meta.get("generation").cloned())
            .unwrap_or(Value::Null)
    })
}

fn set_full(shared: &Shared, value: Value) -> Value {
    let generation = generation(shared);
    shared.enter(|runtime| {
        runtime.arming().set_option(
            &Value::from(ACCOUNTS),
            &Value::from("full_email"),
            &value,
            &generation,
            &Value::from("dashboard"),
        )
    })
}

fn full_value(shared: &Shared) -> Value {
    shared.enter(|runtime| {
        runtime
            .state
            .options(&Value::from(ACCOUNTS))
            .expect("options")
            .get("full_email")
            .cloned()
            .unwrap_or(Value::Null)
    })
}

/// Each saved account's row in the Dashboard's list: its address as shown, by the address it was saved with.
fn rows(shared: &Shared) -> std::collections::BTreeMap<String, Value> {
    let answer = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::view(runtime, None, Some(Value::Null), Some(T0))
            .expect("the list")
    });
    let store = shared.enter(|runtime| car_adv_control::control::autoswitch::saved(&runtime.paths));
    let Some(Value::Array(listed)) = get(&answer, "profiles") else {
        panic!("no profiles in {answer:?}");
    };
    listed
        .iter()
        .map(|row| {
            let id = get(row, "id").cloned().unwrap_or(Value::Null);
            let email = store
                .get(&id)
                .expect("kept")
                .get("email")
                .cloned()
                .unwrap_or(Value::Null);
            let email = match &email {
                Value::Str(text) => text.as_str().unwrap_or_default().to_owned(),
                _ => String::new(),
            };
            (email, get(row, "mask").cloned().unwrap_or(Value::Null))
        })
        .collect()
}

fn mask_of(card: &Value) -> Value {
    get(card, "mask").cloned().unwrap_or(Value::Null)
}

#[test]
fn acctmask_full_email_is_off_by_default_round_trips_and_refuses_what_it_does_not_have() {
    let _serial = lock(&SERIAL);
    let (_base, shared) = with_accounts("option", SAVED[0]);
    let listed = shared
        .enter(|runtime| runtime.registry.get(ACCOUNTS).cloned())
        .expect("offered");
    let option = listed
        .options
        .iter()
        .find(|option| option.key == OptionKey::FullEmail)
        .expect("account_auto_switch has Show full email addresses");
    assert_eq!(
        (option.choices.clone(), option.default, option.custom),
        (vec![1, 2], 2, None)
    );
    assert_eq!(full_value(&shared), Value::from(2), "off by default");
    for refused in [
        Value::from(3),
        Value::from(0),
        Value::from("1"),
        Value::Bool(true),
        Value::Null,
    ] {
        let answer = set_full(&shared, refused.clone());
        assert_eq!(
            get(&answer, "done"),
            Some(&Value::Bool(false)),
            "{refused:?} -> {answer:?}"
        );
        assert_eq!(
            full_value(&shared),
            Value::from(2),
            "{refused:?} left it as it was"
        );
    }
    let answer = set_full(&shared, Value::from(1));
    assert_eq!(get(&answer, "done"), Some(&Value::Bool(true)), "{answer:?}");
    assert_eq!(full_value(&shared), Value::from(1));
    assert!(shared.enter(|runtime| car_adv_control::control::autoswitch::full_email(runtime)));
    let answer = set_full(&shared, Value::from(2));
    assert_eq!(get(&answer, "done"), Some(&Value::Bool(true)), "{answer:?}");
    assert!(!shared.enter(|runtime| car_adv_control::control::autoswitch::full_email(runtime)));
}

#[test]
fn acctmask_the_card_and_its_row_read_the_same_masked_or_whole() {
    let _serial = lock(&SERIAL);
    let (_base, shared) = with_accounts("agree", SAVED[0]);
    let listed = rows(&shared);
    assert_eq!(listed[SAVED[0]], Value::from("um•••@g•••.com"));
    assert_eq!(listed[SAVED[1]], Value::from("ug•••@g•••.com"));
    assert_eq!(
        listed[SAVED[2]],
        Value::from("z•••@e•••.org"),
        "no collision: v0.6.26's mask"
    );
    assert_eq!(mask_of(&card(&shared)), listed[SAVED[0]]);

    // An account in use that is not saved is masked among the saved ones too.
    *lock(&READS) = vec![account("umut@gmail.com")];
    assert_eq!(mask_of(&card(&shared)), Value::from("umu•••@g•••.com"));
    *lock(&READS) = vec![account(SAVED[0])];

    assert_eq!(
        get(&set_full(&shared, Value::from(1)), "done"),
        Some(&Value::Bool(true))
    );
    let listed = rows(&shared);
    for email in SAVED {
        assert_eq!(
            listed[email],
            Value::from(email),
            "the whole address where it is asked for"
        );
    }
    assert_eq!(mask_of(&card(&shared)), Value::from(SAVED[0]));

    // The card kept after a switch signs in (its restart asked) reads as its row does.
    assert_eq!(
        get(&set_full(&shared, Value::from(2)), "done"),
        Some(&Value::Bool(true))
    );
    *lock(&READS) = vec![account(SAVED[1])];
    let switched = shared.enter(|runtime| account::switch(runtime).expect("switch"));
    assert_eq!(
        get(&switched, "switch"),
        Some(&Value::from("waiting")),
        "{switched:?}"
    );
    wait(&shared, account::WAITING, |runtime| {
        account::switching(runtime)
    });
    *lock(&READS) = vec![account(SAVED[2])];
    let kept = card(&shared);
    assert_eq!(get(&kept, "restart"), Some(&Value::from("ask")), "{kept:?}");
    assert_eq!(mask_of(&kept), Value::from("ug•••@g•••.com"), "{kept:?}");
}

/// Every file under `base` but the saved accounts' own (which keep the address, sealed), as bytes.
fn written(base: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut folders = vec![base.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("listed").flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path
                    .file_name()
                    .is_some_and(|name| name == car_adv_store::profiles::FOLDER)
                {
                    continue;
                }
                folders.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                found.push((path, bytes));
            }
        }
    }
    found
}

fn carries(bytes: &[u8], word: &str) -> bool {
    let wide: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes
        .windows(word.len())
        .any(|part| part == word.as_bytes())
        || bytes
            .windows(wide.len())
            .any(|part| part == wide.as_slice())
}

#[test]
fn acctmask_diagnostics_logs_and_the_state_stay_masked_whatever_the_setting() {
    let _serial = lock(&SERIAL);
    let (base, shared) = with_accounts("redact", SAVED[0]);
    assert_eq!(
        get(&set_full(&shared, Value::from(1)), "done"),
        Some(&Value::Bool(true))
    );
    // The Dashboard shows the whole addresses...
    assert_eq!(rows(&shared)[SAVED[1]], Value::from(SAVED[1]));
    assert_eq!(mask_of(&card(&shared)), Value::from(SAVED[0]));
    // ... and nothing the product writes or hands a diagnostics bundle carries one, nor the masks' extra letters.
    let diagnostics = shared.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime));
    let shown = car_machine::json::to_string(
        &Value::Object(diagnostics),
        &car_machine::json::Options::wire(),
    )
    .expect("diagnostics as JSON");
    let words = ["umeyir", "ugur", "zed@", "um\u{2022}", "ug\u{2022}"];
    for word in words {
        assert!(
            !shown.contains(word),
            "the diagnostics carry {word:?}: {shown}"
        );
    }
    let files = written(&base);
    assert!(
        files
            .iter()
            .any(|(path, _)| path.extension().is_some_and(|ext| ext == "sqlite")),
        "{files:?}"
    );
    for (path, bytes) in &files {
        for word in words {
            assert!(!carries(bytes, word), "{} carries {word:?}", path.display());
        }
    }
}

// ------------------------------------------------------------------ seat fullemail2 (#74 follow-up)

fn id_of(shared: &Shared, email: &str) -> Value {
    let store = shared.enter(|runtime| car_adv_control::control::autoswitch::saved(&runtime.paths));
    store
        .ids()
        .into_iter()
        .map(Value::from)
        .find(|id| {
            store
                .get(id)
                .ok()
                .and_then(|found| found.get("email").cloned())
                .is_some_and(|found| found == Value::from(email))
        })
        .expect("saved")
}

fn accounts_answer(shared: &Shared) -> Value {
    shared.enter(|runtime| {
        car_adv_control::control::autoswitch::view(runtime, None, Some(Value::Null), Some(T0))
            .expect("the list")
    })
}

/// The one setting is the automatic switch's option, read and written while that capability was never turned on:
/// account_switch's card (on) and the saved accounts' list both follow it.
#[test]
fn fullemail2_an_automatic_switch_never_turned_on_does_not_block_it() {
    let _serial = lock(&SERIAL);
    let (_base, shared) = with_accounts("unarmed", SAVED[0]);
    let state = shared.enter(|runtime| runtime.states(true, &[]).state_of(ACCOUNTS));
    assert_ne!(
        state,
        car_adv_machine::vocabulary::ArmingState::Armed,
        "account_auto_switch is not on here"
    );
    assert_eq!(mask_of(&card(&shared)), Value::from("um•••@g•••.com"));
    assert_eq!(
        get(&set_full(&shared, Value::from(1)), "done"),
        Some(&Value::Bool(true))
    );
    assert_eq!(mask_of(&card(&shared)), Value::from(SAVED[0]));
    assert_eq!(rows(&shared)[SAVED[2]], Value::from(SAVED[2]));
}

/// Switch to this account's ending names the account as its row reads now: turned on after the switch began, the
/// whole address - never the mask it was asked with.
#[test]
fn fullemail2_the_switch_ending_names_the_account_as_its_row_reads_now() {
    let _serial = lock(&SERIAL);
    let (_base, shared) = with_accounts("ending", SAVED[0]);
    let target = id_of(&shared, SAVED[1]);
    SWITCH_ENDED.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut argument = Map::new();
    argument.insert(Str::from("id"), target);
    let asked = shared.enter(|runtime| {
        car_adv_control::control::autoswitch::switch(runtime, &Value::Object(argument))
            .expect("switch")
    });
    assert_eq!(
        get(&asked, "switch_state"),
        Some(&Value::from("switching")),
        "{asked:?}"
    );
    assert_eq!(
        get(&asked, "switch_mask"),
        Some(&Value::from("ug•••@g•••.com"))
    );
    for _ in 0..500 {
        if SWITCH_ENDED.load(std::sync::atomic::Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        SWITCH_ENDED.load(std::sync::atomic::Ordering::SeqCst),
        "the switch ended"
    );
    assert_eq!(
        get(&set_full(&shared, Value::from(1)), "done"),
        Some(&Value::Bool(true))
    );
    let answer = accounts_answer(&shared);
    assert_ne!(
        get(&answer, "switch_state"),
        Some(&Value::from("switching")),
        "{answer:?}"
    );
    assert_eq!(
        get(&answer, "switch_mask"),
        Some(&Value::from(SAVED[1])),
        "{answer:?}"
    );
}
