//! v0.6.27 beta.2, seat nu-b, as a person meets it through car-adv's real runtime over a scratch home (no Codex, no
//! registry, no network); the world is the test's `Edges`, which says what the automatic check has come to on the new
//! Codex (`engine_checked`) and what old compatibility data is kept (`compat_data_old`) - and the product's own
//! `SystemEdges`, over the same kind of scratch home, reading `autocheck.json` and the advanced data's files.
//!
//! * NU9 (DECISIONS.md "The no-upkeep plan's questions" Q7): a capability on, not kept on, acknowledged for one Codex
//!   version, stays on across an update with the `engine_changed` notice where the check ran on the new version and
//!   nothing trips; it is held (stored on, read off, nothing written) while that check is to come; it turns off as in
//!   v0.6.26 where the check cannot tell and in every world but the product's.
//! * NU7 (Q4): Diagnostics' `compat_data` row only where an old document is kept; the product adopts an expired, newer
//!   download and labels it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::arming::{ArmRequest, Reacknowledge};
use car_adv_policy::measured::Table;
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Point;

const T0: f64 = 1_788_628_000.0;
const OLD: &str = "codex-cli 0.170.0";
const NEW: &str = "codex-cli 0.171.0";
const NEWER: &str = "codex-cli 0.172.0";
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

/// The test's world: the view's engine and compatibility word, the automatic check's word on it, the old data kept.
struct World {
    engine: Mutex<String>,
    compat: Mutex<&'static str>,
    reack: Mutex<Option<Reacknowledge>>,
    old: Mutex<Option<Value>>,
}

impl World {
    fn view(&self) -> Value {
        let mut capabilities = Map::new();
        for name in ["not_loaded_recovery", "loaded_state_detection"] {
            capabilities.insert(
                name.into(),
                object(&[
                    ("state", Value::from(*lock(&self.compat))),
                    ("reason", Value::from("local_checks_passed")),
                ]),
            );
        }
        object(&[
            ("status", Value::from("ok")),
            (
                "engine",
                object(&[
                    ("found", Value::Bool(true)),
                    ("version", Value::from(lock(&self.engine).as_str())),
                ]),
            ),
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
    fn engine_checked(&self, engine: Option<&str>) -> Reacknowledge {
        // None: the default's (v0.6.26's world).
        match *lock(&self.0.reack) {
            Some(word) => word,
            None => {
                let _ = engine;
                Reacknowledge::Off
            }
        }
    }
    fn compat_data_old(&self) -> Option<Value> {
        lock(&self.0.old).clone()
    }
}

/// v0.6.26's world: Edges whose NU7/NU9 methods are the trait's defaults.
struct TagEdges(TestEdges);

impl Edges for TagEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        self.0.default_view()
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        self.0.default_live_view()
    }
    fn table_for(&self, engine: Option<&str>) -> Result<Table, Unavailable> {
        self.0.table_for(engine)
    }
    fn checked_for(
        &self,
        engine: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        self.0.checked_for(engine)
    }
    fn sending_points(&self) -> Vec<Point> {
        self.0.sending_points()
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
        "car-v0627-nu-b-upkeep-{case}-{}",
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
/// M2 passed on the new version only: on the old one goal continuation is merely unmeasured (nothing trips).
fn measured() -> Table {
    [(Measurement::M2, (Verdict::Pass, NEW.to_owned()))]
        .into_iter()
        .collect()
}

fn world(engine: &str, reack: Option<Reacknowledge>) -> Arc<World> {
    Arc::new(World {
        engine: Mutex::new(engine.to_owned()),
        compat: Mutex::new("COMPATIBLE"),
        reack: Mutex::new(reack),
        old: Mutex::new(None),
    })
}

fn runtime_with(
    base: &Path,
    world: &Arc<World>,
    edges: Box<dyn Edges + Send + Sync>,
) -> Arc<Shared> {
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
    let table = measured();
    let options = Options {
        registry,
        clock: Arc::new(|| T0),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: {
            let world = Arc::clone(world);
            Some(Arc::new(move || Ok(world.view())))
        },
        measured: Some(Arc::new(move || Ok(table.clone()))),
        live: None,
        catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
        edges,
        maker: Arc::new(|_: &CapabilityDef, _: &car_config::Paths| None),
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    Shared::new(paths_of(base), options)
}

fn runtime(base: &Path, world: &Arc<World>) -> Arc<Shared> {
    runtime_with(base, world, Box::new(TestEdges(Arc::clone(world))))
}

fn definition(shared: &Shared, id: &str) -> CapabilityDef {
    shared.enter(|runtime| runtime.registry.get(id).expect("shipped").clone())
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

/// Turned on for the version the world names, not kept on, every warning shown confirmed.
fn arm(shared: &Shared, version: &str, keep_on: bool) {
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
                acknowledged_version: Value::from(version),
                warnings,
                also: Value::Null,
                keep_on: Value::Bool(keep_on),
                actor: Value::from("dashboard"),
            })
            .expect("arm")
    });
    assert_eq!(get(&answer, "done"), Some(&Value::Bool(true)), "{answer:?}");
}

fn read_states(shared: &Shared) {
    shared.enter(|runtime| {
        let _ = runtime.arming().read(None, None, &[]);
    });
}

fn stood(item: &Value) -> (String, String, Value, Value) {
    let word = |name: &str| match get(item, name) {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    (
        word("stored"),
        word("state"),
        get(item, "reason").cloned().unwrap_or(Value::Null),
        get(item, "notice").cloned().unwrap_or(Value::Null),
    )
}

/// Armed on OLD, then Codex is NEW: what the listing says after a read, in a world whose check says `reack`.
fn after_update(
    case: &str,
    reack: Option<Reacknowledge>,
    tag: bool,
) -> (Arc<World>, Arc<Shared>, PathBuf) {
    let base = home(case);
    let world = world(OLD, reack);
    let before = runtime(&base, &world);
    arm(&before, OLD, false);
    drop(before);
    *lock(&world.engine) = NEW.to_owned();
    let edges: Box<dyn Edges + Send + Sync> = if tag {
        Box::new(TagEdges(TestEdges(Arc::clone(&world))))
    } else {
        Box::new(TestEdges(Arc::clone(&world)))
    };
    let after = runtime_with(&base, &world, edges);
    read_states(&after);
    (world, after, base)
}

fn null() -> Value {
    Value::Null
}

#[test]
fn v0626s_world_turns_it_off_on_a_new_version() {
    for (case, reack, tag) in [
        ("tag", None, true),
        ("off", Some(Reacknowledge::Off), false),
    ] {
        let (_, shared, base) = after_update(case, reack, tag);
        assert_eq!(
            stood(&listed(&shared, GOAL)),
            (
                "off".to_owned(),
                "off".to_owned(),
                Value::from("engine_changed"),
                null()
            ),
            "{case}"
        );
        drop(shared);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn checked_clean_it_stays_on_with_the_notice_and_says_so_once() {
    let (world, shared, base) = after_update("checked", Some(Reacknowledge::Checked), false);
    let item = listed(&shared, GOAL);
    assert_eq!(
        stood(&item),
        (
            "armed".to_owned(),
            "armed".to_owned(),
            null(),
            Value::from("engine_changed")
        ),
        "{item:?}"
    );
    assert_eq!(get(&item, "keep_on"), Some(&Value::Bool(false)));
    // The person acknowledged the old version; it is not rewritten - turning it on again confirms the new one.
    assert_eq!(get(&item, "acknowledged_version"), Some(&Value::from(OLD)));
    // A second read writes nothing more (the notice does not rise).
    read_states(&shared);
    assert_eq!(stood(&listed(&shared, GOAL)), stood(&item));
    // A warning that trips still turns it off.
    *lock(&world.compat) = "INCOMPATIBLE";
    read_states(&shared);
    assert_eq!(
        stood(&listed(&shared, GOAL)),
        (
            "off".to_owned(),
            "off".to_owned(),
            Value::from("incompatible"),
            null()
        )
    );
    drop(shared);
    let _ = std::fs::remove_dir_all(&base);
}

/// Seat nufix (REVIEW-nu NUR-1, DECISIONS.md "REVIEW-nu's findings"): a warning the person confirmed when turning it on
/// for the old Codex never keeps it on where the new one trips it - off with the tripping reason, as with nothing
/// confirmed, whatever the automatic check's word (v0.6.26's world: off as a changed version).
#[test]
fn a_warning_confirmed_on_the_old_version_still_turns_it_off_on_the_new_one() {
    for reack in [
        Reacknowledge::Pending,
        Reacknowledge::Checked,
        Reacknowledge::CouldNotTell,
    ] {
        let base = home(&format!("confirmed-{reack:?}"));
        let world = world(OLD, Some(reack));
        *lock(&world.compat) = "INCOMPATIBLE";
        let shared = runtime(&base, &world);
        arm(&shared, OLD, false);
        read_states(&shared);
        assert_eq!(
            stood(&listed(&shared, GOAL)).1,
            "armed",
            "confirmed on the old version: on"
        );
        *lock(&world.engine) = NEW.to_owned();
        read_states(&shared);
        assert_eq!(
            stood(&listed(&shared, GOAL)),
            (
                "off".to_owned(),
                "off".to_owned(),
                Value::from("incompatible"),
                null()
            ),
            "{reack:?}"
        );
        drop(shared);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn pending_it_is_held_with_nothing_written_then_the_check_decides() {
    let (world, shared, base) = after_update("pending", Some(Reacknowledge::Pending), false);
    assert_eq!(
        stood(&listed(&shared, GOAL)),
        ("armed".to_owned(), "off".to_owned(), null(), null()),
        "stored on, read off, no reason, no notice"
    );
    *lock(&world.reack) = Some(Reacknowledge::Checked);
    read_states(&shared);
    assert_eq!(
        stood(&listed(&shared, GOAL)),
        (
            "armed".to_owned(),
            "armed".to_owned(),
            null(),
            Value::from("engine_changed")
        )
    );
    // Another update the check could not be made for: off, as v0.6.26.
    *lock(&world.engine) = NEWER.to_owned();
    *lock(&world.reack) = Some(Reacknowledge::Off);
    read_states(&shared);
    assert_eq!(
        stood(&listed(&shared, GOAL)),
        (
            "off".to_owned(),
            "off".to_owned(),
            Value::from("engine_changed"),
            null()
        )
    );
    drop(shared);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn kept_on_and_the_same_version_are_untouched() {
    for reack in [
        Reacknowledge::Off,
        Reacknowledge::Pending,
        Reacknowledge::Checked,
        Reacknowledge::CouldNotTell,
    ] {
        let base = home(&format!("kept-{reack:?}"));
        let kept = world(OLD, Some(reack));
        let shared = runtime(&base, &kept);
        arm(&shared, OLD, true);
        *lock(&kept.engine) = NEW.to_owned();
        read_states(&shared);
        assert_eq!(
            stood(&listed(&shared, GOAL)),
            (
                "armed".to_owned(),
                "armed".to_owned(),
                null(),
                Value::from("engine_changed")
            ),
            "kept on: v0.6.26's notice, {reack:?}"
        );
        drop(shared);
        let _ = std::fs::remove_dir_all(&base);
        let base = home(&format!("same-{reack:?}"));
        let same = world(NEW, Some(reack));
        let shared = runtime(&base, &same);
        arm(&shared, NEW, false);
        read_states(&shared);
        assert_eq!(
            stood(&listed(&shared, GOAL)),
            ("armed".to_owned(), "armed".to_owned(), null(), null()),
            "the acknowledged version: {reack:?}"
        );
        drop(shared);
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[test]
fn diagnostics_carry_the_old_data_only_where_it_is_kept() {
    let base = home("diagnostics");
    let world = world(NEW, None);
    let shared = runtime(&base, &world);
    let shown = shared.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime));
    assert_eq!(shown.get("compat_data"), None);
    let label = object(&[
        ("label", Value::from("old")),
        ("sequence", Value::from(5_i64)),
    ]);
    *lock(&world.old) = Some(label.clone());
    let shown = shared.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime));
    assert_eq!(shown.get("compat_data"), Some(&label));
    drop(shared);
    let tag = runtime_with(
        &base,
        &world,
        Box::new(TagEdges(TestEdges(Arc::clone(&world)))),
    );
    assert_eq!(
        tag.enter(|runtime| car_adv_control::surfaces::diagnostics(runtime))
            .get("compat_data"),
        None,
        "v0.6.26's world says nothing of it"
    );
    drop(tag);
    let _ = std::fs::remove_dir_all(&base);
}

// ------------------------------------------------------------------------------------- the product's own SystemEdges

fn system(base: &Path) -> (car_config::Paths, car_adv::product::edges::SystemEdges) {
    let paths = paths_of(base);
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../../..");
    let edges = car_adv::product::edges::SystemEdges::new(paths.clone(), &root, registry);
    (paths, edges)
}

fn record(engine: Option<&str>, results: &str, tried_at: f64) -> String {
    let engine = engine.map_or("null".to_owned(), |version| format!("\"{version}\""));
    let checked = if engine == "null" {
        "null".to_owned()
    } else {
        format!("{tried_at}")
    };
    format!(
        "{{\"format\": \"{}\", \"revision\": {}, \"key\": [\"d\", 1, 2], \"tries\": 1, \"tried_at\": {tried_at}, \
         \"engine\": {engine}, \"checked_at\": {checked}, \"results\": {results}, \"gone\": {{}}}}",
        car_adv_codex::autocheck::FORMAT,
        car_adv_codex::autocheck::REVISION
    )
}

#[test]
fn the_product_reads_the_automatic_checks_record() {
    let base = home("system-check");
    let (paths, edges) = system(&base);
    let now = car_adv::product::now();
    assert_eq!(
        edges.engine_checked(Some(NEW)),
        Reacknowledge::Pending,
        "no record yet"
    );
    std::fs::create_dir_all(&paths.advanced_dir).expect("advanced folder");
    let file = car_adv_codex::autocheck::record_path(Path::new(&paths.advanced_dir));
    for (written, wanted) in [
        (
            record(Some(OLD), "{\"m1\": \"pass\"}", now - 9_000.0),
            Reacknowledge::Pending,
        ),
        (
            record(Some(NEW), "{\"m1\": \"pass\"}", now - 9_000.0),
            Reacknowledge::Checked,
        ),
        // Seat nufix (REVIEW-nu NUR-N3): graded nothing could not tell (it was Off).
        (
            record(Some(NEW), "{}", now - 9_000.0),
            Reacknowledge::CouldNotTell,
        ),
        (record(None, "{}", now - 5.0), Reacknowledge::Pending),
        (record(None, "{}", now - 9_000.0), Reacknowledge::Off),
        ("{".to_owned(), Reacknowledge::Pending),
    ] {
        std::fs::write(&file, &written).expect("record");
        assert_eq!(edges.engine_checked(Some(NEW)), wanted, "{written}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_product_adopts_an_expired_newer_download_and_labels_it_old() {
    let base = home("system-data");
    let (paths, edges) = system(&base);
    let now = car_adv::product::now();
    let state = PathBuf::from(&paths.state_dir);
    std::fs::create_dir_all(&state).expect("state folder");
    let iso = |seconds: f64| {
        let days = (seconds / 86_400.0).floor() as i64;
        let rest = seconds as i64 - days * 86_400;
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        )
    };
    let published = now - 100.0 * 86_400.0;
    let recorded = format!("{}Z", &iso(published - 7200.0)[..16]);
    let evidence = car_adv_codex::compatdata::evidence_path(NEW, "mimg");
    let document = format!(
        "{{\"format\": \"{}\", \"sequence\": 7, \"published_at\": \"{}\", \"expires_at\": \"{}\", \
         \"min_product\": \"0.6.20\", \"engines\": [{{\"version\": \"{NEW}\", \"measurements\": {{\"mimg\": \
         {{\"verdict\": \"fail\", \"recorded_at\": \"{recorded}\", \"evidence\": \"{evidence}\"}}}}}}]}}",
        car_adv_codex::compatdata::FORMAT,
        iso(published),
        iso(now - 86_400.0)
    );
    std::fs::write(state.join(car_adv_codex::compatdata::DOWNLOAD), &document).expect("download");
    assert_eq!(edges.compat_data_old(), None, "a reader adopts nothing");
    let table = edges.table_for(Some(NEW)).expect("table");
    assert!(!state.join(car_adv_codex::compatdata::DOWNLOAD).exists());
    assert!(state.join(car_adv_codex::compatdata::ADOPTED).exists());
    assert_eq!(
        table.get(&Measurement::Mimg).map(|(verdict, _)| *verdict),
        Some(Verdict::Fail)
    );
    let shown = edges.compat_data_old().expect("labelled old");
    assert_eq!(get(&shown, "label"), Some(&Value::from("old")));
    assert_eq!(get(&shown, "sequence"), Some(&Value::from(7_i64)));
    let _ = std::fs::remove_dir_all(&base);
}

// ------------------------------------------------------------------------------------------------------ the words

/// The turn-on question's version line says what NU9 does, in every language, and the window's English fallback is the
/// catalog's English; the kept-on line the page shows for it (`page.kept.engine_changed`) is in every language already.
#[test]
fn every_language_says_an_update_keeps_it_on_unless_the_check_finds_a_problem() {
    let folder = locales();
    let english = read_catalog(&folder.join("en.json"));
    let said = english
        .get("page.confirm.version")
        .expect("the English line")
        .clone();
    assert!(said.contains("automatic check"), "{said}");
    // Seat nufix (REVIEW-nu NUR-4): a check that runs but cannot tell keeps it on, and the line says so.
    assert!(
        said.contains("cannot tell, it stays on") && said.contains("not been measured"),
        "{said}"
    );
    assert!(
        !said.contains("A new version of Codex turns it off"),
        "{said}"
    );
    let catalogs = Catalogs::new(locales(), Box::new(|| "en".to_owned()));
    let fallback = catalogs.words(Some("unknown")).expect("the page's words");
    assert_eq!(fallback.get("page.confirm.version"), Some(&said));
    let page = include_str!("../../car-adv-window/src/arm.rs");
    assert!(page.contains(r#"self.fill("confirm.version", "version", version)"#));
    let kept = include_str!("../../car-adv-window/src/keep_on.rs");
    assert!(kept.contains(r#"yes(m, "keep_on") || notice == "engine_changed""#));
    assert!(kept.contains(r#"self.w(&format!("kept.{notice}"))"#));
    let mut languages = 0;
    for entry in std::fs::read_dir(&folder).expect("locales") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        languages += 1;
        let table = read_catalog(&path);
        let line = table
            .get("page.confirm.version")
            .unwrap_or_else(|| panic!("{path:?}"));
        assert_eq!(line.matches("{version}").count(), 1, "{path:?}");
        assert_eq!(line.matches('{').count(), 1, "{path:?}: one placeholder");
        assert!(line.contains("Codex"), "{path:?}");
        let name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        if name != "en" {
            assert_ne!(line, &said, "{name} is in its own words");
        }
        assert!(
            table
                .get("page.kept.engine_changed")
                .is_some_and(|line| !line.trim().is_empty()),
            "{path:?}"
        );
    }
    assert_eq!(languages, 22);
}

fn read_catalog(path: &Path) -> std::collections::BTreeMap<String, String> {
    let text = std::fs::read_to_string(path).expect("a catalog");
    let Ok(Value::Object(map)) = &car_machine::json::from_str(&text) else {
        panic!("{path:?} is not an object")
    };
    map.iter()
        .filter_map(|(key, value)| match value {
            Value::Str(text) => Some((key.as_str()?.to_owned(), text.as_str()?.to_owned())),
            _ => None,
        })
        .collect()
}
