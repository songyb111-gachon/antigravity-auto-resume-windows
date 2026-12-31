//! Seat nt-b (v0.6.27 beta.2; NARROW-TRY-DESIGN 2.2, DECISIONS.md "The seven narrowed capabilities" Q-E: "the person's
//! Workers choice at once", not the ramp): parallel_dispatch's P12 on a Codex MQ did not pass on. Where MQ neither passed
//! nor failed there (a FAIL made on another Codex no longer narrows, Q-B) the Workers option stands as chosen; a FAIL on
//! the Codex in force, a table that cannot be read and a world with no narrowing keep v0.6.26's two at most.
//!
//! Run: `cargo test --locked -p car-adv --test narrowtry_parallel` (in src/advanced/rust).

use std::sync::{Arc, Mutex, PoisonError};

use car_adv::capabilities::{Binding, Said};
use car_adv::engine::localproof::{LocalProof, MemoryFile};
use car_adv::engine::narrowed::Narrowing;
use car_adv::engine::parallel;
use car_adv_machine::vocabulary::{Measurement, Verdict};
use car_adv_policy::measured::Table;
use car_adv_policy::registry;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::calls;
use car_adv_store::state::calls::Call;
use car_adv_store::state::scoped::Scoped;
use car_adv_store::state::seam::Tokens;
use car_config::Paths;
use car_machine::json::{Map, Value};

const NOW: f64 = 1_764_000_000.0;
const ENGINE: &str = "0.170.0";
/// A home P12 never reads or writes (the code keeps it only).
const SCRATCH: &str = r"C:\scratch-nt-b-parallel";

#[derive(Debug)]
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, _path: &std::path::Path) -> bool {
        false
    }
}

struct Counter(Mutex<u64>);

impl Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

fn state(name: &str) -> Arc<AdvancedState> {
    let folder = std::env::temp_dir().join(format!(
        "car-v0627-nt-b-parallel-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch home");
    let text = folder.to_string_lossy().into_owned();
    let paths = Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths");
    Arc::new(AdvancedState::new(
        paths,
        Arc::new(registry::shipped(false).expect("the shipped registry")),
        Box::new(|| NOW),
        Arc::new(Counter(Mutex::new(0))) as Arc<dyn Tokens>,
    ))
}

fn call(state: &AdvancedState, method: &str, args: Vec<Value>, kwargs: Map) -> Value {
    calls::call(
        state,
        method,
        Call {
            args: &args,
            kwargs: &kwargs,
        },
    )
    .expect(method)
}

/// The Workers option chosen, as the Dashboard sets it.
fn choose(state: &AdvancedState, workers: i64) {
    let meta = call(state, "meta", Vec::new(), Map::new());
    let generation = match &meta {
        Value::Object(map) => map.get("generation").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let mut kwargs = Map::new();
    kwargs.insert("generation".into(), generation);
    kwargs.insert("actor".into(), Value::from("dashboard"));
    call(
        state,
        "set_option",
        vec![
            Value::from(parallel::CAPABILITY),
            Value::from("workers"),
            Value::from(workers),
        ],
        kwargs,
    );
}

/// P12's answer for two due records, the binding's MQ verdict `verdict` and the narrowing `narrowed`.
fn partition(
    state: &Arc<AdvancedState>,
    verdict: Option<&str>,
    narrowed: Option<Narrowing>,
) -> Value {
    let held = Arc::clone(state);
    let word = verdict.map(str::to_owned);
    let binding = Binding::scope(
        parallel::CAPABILITY,
        Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
            let on = || true;
            let word = word.clone();
            let verdict = move |measurement: &Value| match &word {
                Some(found) if car_machine::pytext::py_str(measurement) == "mq" => {
                    Value::from(found.as_str())
                }
                _ => Value::Null,
            };
            let armed = |_: &Value| false;
            act(&Scoped {
                state: &held,
                capability: Value::from(parallel::CAPABILITY),
                on: Some(&on),
                verdict: Some(&verdict),
                armed: Some(&armed),
            });
            true
        }),
    );
    let paths = Paths::new(
        Some(SCRATCH),
        SCRATCH,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("paths");
    let mut code = match narrowed {
        Some(narrowed) => parallel::make_with(&paths, narrowed),
        None => parallel::make(&paths),
    }
    .expect("the code");
    let _ = code.bind(binding);
    let records = Value::Array(vec![Value::Object(Map::new()), Value::Object(Map::new())]);
    match code.partition(&records) {
        Ok(Said::Value(value)) => value,
        _ => panic!("P12 answered no number"),
    }
}

fn narrowing(engine: Option<&str>, table: Option<Table>) -> Narrowing {
    let engine = engine.map(str::to_owned);
    Narrowing {
        engine: Arc::new(move || engine.clone()),
        table: Arc::new(move |_| table.clone()),
        proof: Arc::new(LocalProof::new(Box::new(MemoryFile::default()))),
    }
}

fn table(entries: &[(Measurement, Verdict, &str)]) -> Table {
    entries
        .iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

#[test]
fn pd_the_workers_chosen_at_once_where_mq_is_unsettled() {
    let state = state("unsettled");
    for workers in [2, 3, 6, 8] {
        choose(&state, workers);
        let narrowed = narrowing(Some(ENGINE), Some(Table::new()));
        assert_eq!(
            partition(&state, None, Some(narrowed)),
            Value::from(workers)
        );
    }
    // A PASS on another Codex is unsettled too.
    let elsewhere = narrowing(
        Some(ENGINE),
        Some(table(&[(Measurement::Mq, Verdict::Pass, "0.160.0")])),
    );
    assert_eq!(partition(&state, None, Some(elsewhere)), Value::from(8));
}

#[test]
fn qb_a_fail_made_on_another_codex_no_longer_narrows() {
    let state = state("elsewhere");
    choose(&state, 5);
    let narrowed = narrowing(
        Some(ENGINE),
        Some(table(&[(Measurement::Mq, Verdict::Fail, "0.160.0")])),
    );
    assert_eq!(
        partition(&state, Some("fail"), Some(narrowed)),
        Value::from(5)
    );
}

#[test]
fn a_fail_here_an_unreadable_table_and_v0626_keep_two() {
    let state = state("narrow");
    choose(&state, 6);
    let here = narrowing(
        Some(ENGINE),
        Some(table(&[(Measurement::Mq, Verdict::Fail, ENGINE)])),
    );
    assert_eq!(partition(&state, Some("fail"), Some(here)), Value::from(2));
    assert_eq!(
        partition(&state, None, Some(narrowing(Some(ENGINE), None))),
        Value::from(2)
    );
    assert_eq!(partition(&state, None, None), Value::from(2));
}

#[test]
fn mq_passed_is_v0626s_workers() {
    let state = state("passed");
    choose(&state, 7);
    assert_eq!(partition(&state, Some("pass"), None), Value::from(7));
}
