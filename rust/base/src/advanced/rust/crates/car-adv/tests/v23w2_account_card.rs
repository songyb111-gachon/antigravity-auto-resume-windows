//! Seat v23w2 (v0.6.27-beta.6 live acceptance V26, note 4): with account_switch's card on screen the Dashboard's bridge
//! started a short codex.exe about every 5 s - the Advanced page reads the open card again with every read of the
//! window's, and every card read asked Codex through an App Server of its own. Now the card shows the last read Codex
//! answered again while what the account comes from is the same (`World::account_stamp`: the Codex home and the stamps
//! of its sign-in file and config) and it is younger than `account::READ_KEPT_FOR`; anything else asks Codex, as each read
//! did before. The harness is seat d15e's (`d15_account.rs`), copied whole so its private helpers serve; the cards'
//! world is scripted and counts its reads. Scratch homes under %TEMP%; no Codex is asked.
//!
//! Run: `cargo test --locked -p car-adv --test v23w2_account_card` (in src/advanced/rust).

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
use std::time::{Duration, Instant};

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
        "car-v0627-v23w2-account-{case}-{}",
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

fn clock() -> f64 {
    T0
}

static READS: Mutex<u64> = Mutex::new(0);
static EMAIL: Mutex<&'static str> = Mutex::new("one@example.com");
/// What the scripted world says the account comes from; None: it cannot tell.
static STAMP: Mutex<Option<&'static str>> = Mutex::new(Some("first"));
/// Whether Codex answers the read (false: it could not be asked).
static ANSWERS: Mutex<bool> = Mutex::new(true);

fn reads() -> u64 {
    *lock(&READS)
}

fn scripted() {
    static INSTALLED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INSTALLED.get_or_init(|| {
        let mut world = car_adv_control::surfaces::World::bare();
        world.account_read = Arc::new(|_| {
            *lock(&READS) += 1;
            if !*lock(&ANSWERS) {
                return car_adv_codex::codex::account::parse(&Value::Null);
            }
            object(&[
                ("present", Value::Bool(true)),
                ("plan_word", Value::from("pro")),
                ("kind", Value::from("chatgpt")),
                ("email", Value::from(*lock(&EMAIL))),
            ])
        });
        world.account_stamp = Some(Arc::new(|_| lock(&STAMP).map(str::to_owned)));
        world.account_switch = Arc::new(|_| car_adv_codex::codex::account::SIGNED_IN);
        world.restart_busy = Arc::new(|_| Vec::new());
        assert!(
            car_adv_control::surfaces::install_world(world),
            "installed once"
        );
    });
}

fn mask(card: &Value) -> Option<Value> {
    get(card, "mask").cloned()
}

/// One test: the world is the process's own.
#[test]
fn the_card_asks_codex_again_only_when_its_answer_may_have_changed() {
    scripted();
    let base = home("reads");
    let measured = table(&[(Measurement::Malr, Verdict::Pass, ENGINE)]);
    let shared = runtime(&base, &world(Some(ENGINE), kept(), &measured), measured);
    arm(&shared, Some(ENGINE));
    let card = || shared.enter(|runtime| account::view(runtime).expect("card"));

    // The page's reads while the card is on screen: Codex is asked once.
    let first = card();
    assert_eq!(
        get(&first, "present"),
        Some(&Value::Bool(true)),
        "{first:?}"
    );
    for _ in 0..11 {
        assert_eq!(card(), first, "the card shows the same answer");
    }
    assert_eq!(reads(), 1, "twelve reads of the card ask Codex once");

    // A sign-in made in Codex itself rewrites its sign-in file: the next read asks Codex and shows the new account.
    *lock(&EMAIL) = "two@example.com";
    *lock(&STAMP) = Some("second");
    let second = card();
    assert_eq!(reads(), 2);
    assert_ne!(
        mask(&second),
        mask(&first),
        "the new account at the next read"
    );
    card();
    assert_eq!(reads(), 2);

    // What was read is shown again for READ_KEPT_FOR and no longer.
    let now = Instant::now();
    shared.enter(|runtime| {
        account::card_read(
            runtime,
            now + account::READ_KEPT_FOR - Duration::from_secs(1),
        )
    });
    assert_eq!(reads(), 2, "within the time Codex is not asked");
    shared.enter(|runtime| {
        account::card_read(
            runtime,
            now + account::READ_KEPT_FOR + Duration::from_secs(1),
        )
    });
    assert_eq!(reads(), 3, "after it Codex is asked again");

    // A read Codex did not answer is never kept: each read asks again until it answers.
    *lock(&STAMP) = Some("third");
    *lock(&ANSWERS) = false;
    let unknown = card();
    assert_eq!(get(&unknown, "present"), Some(&Value::Null), "{unknown:?}");
    card();
    assert_eq!(reads(), 5, "no answer is kept");
    *lock(&ANSWERS) = true;
    card();
    card();
    assert_eq!(reads(), 6, "the answer once Codex gives it is kept");

    // A world that cannot tell what the account comes from asks Codex at every read, as v0.6.26's card did.
    *lock(&STAMP) = None;
    card();
    card();
    assert_eq!(reads(), 8);

    // A switch asks Codex itself, and the card reads Codex again once it has settled.
    *lock(&STAMP) = Some("fourth");
    card();
    assert_eq!(reads(), 9);
    shared.enter(|runtime| account::switch(runtime).expect("switch"));
    for _ in 0..500 {
        if shared
            .enter(|runtime| account::switching(runtime))
            .as_deref()
            != Some(account::WAITING)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(reads(), 10, "the sign-in's own read");
    let mut later = Map::new();
    later.insert(Str::from("now"), Value::Bool(false));
    shared.enter(|runtime| account::restart(runtime, &later).expect("not now"));
    let _ = std::fs::remove_dir_all(&base);
}
