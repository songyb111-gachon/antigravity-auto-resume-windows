//! Start the 5-hour window early's last start on the status (v0.6.27-beta.8, Discussion #76, seat logs76): while
//! window_anchor stands on, the status the Dashboard reads carries `window_anchor_last` - when it last started a window,
//! how that start's request ended (its own journal code, the first at or after the start), and that turn's input and
//! output tokens where Codex reported them, only beside an end. Before any start, or while it is off, no key; the
//! view's own `window_anchor` stays the tag's, key for key.
//!
//! The runtime is car-adv's real one over a scratch home (no Codex, no registry, no network); the stamps and journal
//! lines are written as the capability writes them (`stamp`, `counted`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::runtime::{Options, Shared};
use car_adv_control::surfaces::{ANCHOR_LAST, anchor_last_of};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey, Verdict};
use car_adv_policy::arming::ArmRequest;
use car_adv_policy::measured::Table;
use car_adv_policy::registry::{CapabilityDef, Registry};
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::Point;

const T0: f64 = 1_788_628_000.0;
const ENGINE: &str = "codex-cli 0.171.0";
const CAP: &str = "window_anchor";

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

fn int(number: i64) -> Value {
    Value::from(number)
}

struct World;

impl World {
    fn view() -> Value {
        let mut capabilities = Map::new();
        capabilities.insert(
            "usage_probe".into(),
            object(&[
                ("state", Value::from("COMPATIBLE")),
                ("reason", Value::from("local_checks_passed")),
            ]),
        );
        object(&[
            ("status", Value::from("ok")),
            (
                "engine",
                object(&[
                    ("found", Value::Bool(true)),
                    ("version", Value::from(ENGINE)),
                ]),
            ),
            ("capabilities", Value::Object(capabilities)),
        ])
    }
}

struct TestEdges;

impl Edges for TestEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Ok(World::view())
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
        "car-v0627-logs76-anchor-last-{case}-{}",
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

fn runtime(base: &Path) -> Arc<Shared> {
    let registry =
        Arc::new(Registry::new(car_adv_policy::registry::definitions()).expect("registry"));
    let measured: Table = [(Measurement::Manchor, (Verdict::Pass, ENGINE.to_owned()))]
        .into_iter()
        .collect();
    let options = Options {
        registry,
        clock: Arc::new(|| T0),
        policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
        view: Some(Arc::new(|| Ok(World::view()))),
        measured: Some(Arc::new(move || Ok(measured.clone()))),
        live: None,
        catalogs: Catalogs::new(locales(), Box::new(|| "en".to_owned())),
        edges: Box::new(TestEdges),
        maker: Arc::new(|_: &CapabilityDef, _: &car_config::Paths| None),
        tokens: Arc::new(Counter(Mutex::new(0))),
        log: None,
        auto_check: None,
    };
    Shared::new(paths_of(base), options)
}

/// window_anchor turned on as a person does it in the Dashboard, the warnings it shows confirmed.
fn arm(shared: &Shared) {
    arm_it(shared, CAP);
}

fn arm_it(shared: &Shared, id: &str) {
    let definition = shared.enter(|runtime| runtime.registry.get(id).expect("shipped").clone());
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
                capability: Value::from(id),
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

fn stamp(shared: &Shared, key: OptionKey, value: i64) {
    shared.enter(|runtime| {
        assert!(
            runtime
                .state
                .stamp(&Value::from(CAP), &Value::from(key.as_str()), &int(value))
                .expect("stamped")
        );
    });
}

fn journal(shared: &Shared, code: &str, at: f64) {
    shared.enter(|runtime| {
        assert!(
            runtime
                .state
                .counted(&Value::from(CAP), &Value::from(code), &Value::Float(at))
                .expect("counted")
        );
    });
}

fn status(shared: &Shared) -> Map {
    shared.enter(|runtime| car_adv_control::surfaces::status(runtime).expect("status"))
}

fn last(at: Value, result: Option<&str>, input: Option<i64>, output: Option<i64>) -> Option<Value> {
    Some(object(&[
        ("at", at),
        ("result", result.map_or(Value::Null, Value::from)),
        ("input_tokens", input.map_or(Value::Null, int)),
        ("output_tokens", output.map_or(Value::Null, int)),
    ]))
}

#[test]
fn no_start_no_line() {
    for started in [Value::Null, int(0), Value::Float(T0), Value::from("1")] {
        assert_eq!(
            anchor_last_of(&started, &[("fixed", T0)], &int(5), &int(5)),
            None,
            "{started:?}"
        );
    }
}

#[test]
fn the_first_end_at_or_after_the_start_is_the_start_s_and_brings_its_tokens() {
    let at = T0 as i64 - 600;
    let ends = [
        ("failed", T0 - 900.0),
        ("unfixed", T0 - 300.0),
        ("fixed", T0 - 480.0),
        ("timed_out", T0 - 100.0),
    ];
    assert_eq!(
        anchor_last_of(&int(at), &ends, &int(24138), &int(5)),
        last(int(at), Some("fixed"), Some(24138), Some(5)),
        "the earlier end of the earlier start is not this one's"
    );
    // An end at the very second of the start is the start's.
    assert_eq!(
        anchor_last_of(
            &int(at),
            &[("timed_out", at as f64)],
            &Value::Null,
            &Value::Null
        ),
        last(int(at), Some("timed_out"), None, None)
    );
}

#[test]
fn before_an_end_neither_a_result_nor_tokens() {
    let at = T0 as i64 - 60;
    assert_eq!(
        anchor_last_of(&int(at), &[("fixed", T0 - 900.0)], &int(24138), &int(5)),
        last(int(at), None, None, None),
        "the tokens stamped are the earlier request's"
    );
}

#[test]
fn a_token_count_codex_did_not_report_is_none() {
    let at = T0 as i64 - 60;
    for (input, output, said) in [
        (Value::Null, int(7), (None, Some(7))),
        (int(0), int(7), (None, Some(7))),
        (int(-3), Value::Float(2.0), (None, None)),
        (int(12), Value::from("9"), (Some(12), None)),
    ] {
        assert_eq!(
            anchor_last_of(&int(at), &[("failed", T0)], &input, &output),
            last(int(at), Some("failed"), said.0, said.1)
        );
    }
}

#[test]
fn the_status_carries_it_only_while_on_and_only_after_a_start_beside_the_tag_s_view() {
    let base = home("status");
    let shared = runtime(&base);
    stamp(&shared, OptionKey::AnchorStartedAt, T0 as i64 - 7200);
    assert_eq!(status(&shared).get(ANCHOR_LAST), None, "off: no key");
    arm(&shared);
    let shown = status(&shared);
    assert_eq!(
        shown.get(ANCHOR_LAST),
        last(int(T0 as i64 - 7200), None, None, None).as_ref(),
        "started, no end journalled yet"
    );
    let view = shown.get(CAP).expect("the view");
    let mut keys: Vec<&str> = match view {
        Value::Object(map) => map.keys().map(|key| key.as_str().unwrap_or("")).collect(),
        other => panic!("{other:?}"),
    };
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["fixed_at", "retry_until", "started_at", "stopped_at"],
        "the view is the tag's"
    );
    stamp(&shared, OptionKey::AnchorInputTokens, 24138);
    stamp(&shared, OptionKey::AnchorOutputTokens, 5);
    journal(&shared, "started", T0 - 7200.0);
    journal(&shared, "fixed", T0 - 7170.0);
    assert_eq!(
        status(&shared).get(ANCHOR_LAST),
        last(int(T0 as i64 - 7200), Some("fixed"), Some(24138), Some(5)).as_ref()
    );
    // A later start, its request still running: the earlier fix is not its end.
    stamp(&shared, OptionKey::AnchorStartedAt, T0 as i64 - 60);
    assert_eq!(
        status(&shared).get(ANCHOR_LAST),
        last(int(T0 as i64 - 60), None, None, None).as_ref()
    );
    journal(&shared, "timed_out", T0 - 1.0);
    assert_eq!(
        status(&shared).get(ANCHOR_LAST),
        last(int(T0 as i64 - 60), Some("timed_out"), Some(24138), Some(5)).as_ref()
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn on_and_never_started_carries_no_key() {
    let base = home("never");
    let shared = runtime(&base);
    arm(&shared);
    let shown = status(&shared);
    assert!(shown.get(CAP).is_some(), "the view is there");
    assert_eq!(shown.get(ANCHOR_LAST), None);
    let _ = std::fs::remove_dir_all(&base);
}

/// The meter's warning says when it was made, so a watcher that started later knows it was shown (plugnotices.rs).
#[test]
fn the_meter_s_warning_says_when_it_was_made() {
    let base = home("warning-at");
    let shared = runtime(&base);
    arm_it(&shared, "usage_meter");
    let (codex, five_hours, reset) = (Value::from("codex"), int(300), int(T0 as i64 + 3600));
    let window = object(&[
        ("bucket", codex.clone()),
        ("window_minutes", five_hours.clone()),
        ("used_percent", int(91)),
        ("reset_at", reset.clone()),
    ]);
    let made = Value::Float(T0 - 60.0);
    let meter = || {
        shared.enter(|runtime| {
            car_adv_control::surfaces::meter_view(runtime)
                .expect("meter")
                .get("meter")
                .cloned()
                .expect("on")
        })
    };
    shared.enter(|runtime| {
        let windows = Value::Array(vec![window]);
        runtime.state.save_meter(&windows, &made).expect("saved");
    });
    assert_eq!(get(&meter(), "notices"), Some(&Value::Array(Vec::new())));
    shared.enter(|runtime| {
        let null = Value::Null;
        let marked = runtime
            .state
            .mark_meter(&codex, &five_hours, &reset, &null, &null, &made);
        assert!(marked.expect("marked"));
    });
    let shown = meter();
    let Some(Value::Array(notices)) = get(&shown, "notices") else {
        panic!("no notices");
    };
    assert_eq!(notices.len(), 1);
    assert_eq!(get(&notices[0], "at"), Some(&made));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_damaged_usage_reading_leaves_the_meter_out_of_status_and_tray() {
    use car_adv_control::surfaces::answer;
    use car_policy::plug::Surface;

    let base = home("damaged-meter");
    let shared = runtime(&base);
    arm_it(&shared, "usage_meter");
    let (shown, damaged) = shared.enter(|runtime| {
        let generation = runtime.state.meta().unwrap()["generation"].clone();
        runtime.state.set_option(
            &"usage_meter".into(),
            &OptionKey::WarnFiveHour.as_str().into(),
            &int(85),
            &generation,
            &"dashboard".into(),
            &Value::Null,
        ).unwrap();
        let window = object(&[
            ("bucket", "codex".into()),
            ("window_minutes", int(300)),
            ("used_percent", int(91)),
            ("reset_at", int(T0 as i64 + 3600)),
        ]);
        assert_eq!(runtime.state.save_meter(&Value::Array(vec![window]), &Value::Float(T0)).unwrap(), 1);

        let surface = |name| answer(runtime, name, &Value::Null).expect("surface answers").expect("surface exists");
        let shown = [Surface::Status, Surface::Tray].map(surface);
        // Simulate a damaged database row without relaxing the production schema.
        runtime.state.writing(|db| {
            db.execute_batch("PRAGMA ignore_check_constraints = ON; UPDATE meter SET used_percent = 'damaged'; PRAGMA ignore_check_constraints = OFF;").unwrap();
            Ok(())
        }).unwrap();
        let damaged = [Surface::Status, Surface::Tray].map(surface);
        (shown, damaged)
    });
    drop(shared);
    std::fs::remove_dir_all(&base).unwrap();
    for view in &shown {
        let Some(Value::Array(windows)) = get(get(view, "meter").expect("valid meter"), "windows")
        else {
            panic!("valid meter has no windows");
        };
        assert_eq!(windows.len(), 1);
        assert_eq!(get(&windows[0], "band"), Some(&"warn".into()));
    }
    for (good, bad) in shown.into_iter().zip(damaged) {
        let mut expected = good.into_object().unwrap();
        expected.shift_remove("meter");
        assert_eq!(bad, Value::Object(expected));
    }
}
