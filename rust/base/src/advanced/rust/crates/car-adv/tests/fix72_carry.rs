//! Seat fix72 (issue #72), the second site of the same class: usage_pause's reset message carried by the forced stop's
//! own turn (v0.6.26, engine/usagestop.rs `Launch`) writes its launch - the record in flight, the rule launching - with
//! `carry_message` on the advanced state's OWN connection, inside core's errand guard, just before the one request.
//! After any claim in the same process the guard's `BEGIN IMMEDIATE` holds advanced.sqlite reserved through the
//! ledger's attach, so the write waited out its 10 s on a lock its own thread held and failed: the message was never
//! launched (its gate answered no), after every claim, until the watcher restarted.
//!
//! The steps, in a scratch home: a message rule due (ready, its record waiting), core's claim of a record of the plug's
//! own through its real ledger (which attaches advanced.sqlite to core's connection), then `carry_message` inside
//! car-store's real errand guard, as `Launch::enter` makes it.
//!
//! Run: `cargo test --locked -p car-adv --test fix72_carry` (in src/advanced/rust).

#[path = "../examples/advportfix/gil.rs"]
#[allow(dead_code)]
mod gil;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use car_adv_policy::registry;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::seam::Tokens;
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

const NOW: f64 = gil::NOW;
const RECORD: &str = "c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72c72a";
const OTHER: &str = "d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72d72a";
const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn scratch(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!(
        "car-v0627-fix72-carry-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a scratch home");
    home
}

/// (core's claim's answer, carry_message's answer inside core's errand guard, how long that took).
fn scenario(name: &str, claim: bool) -> (Value, Result<bool, String>, Duration) {
    let home = scratch(name);
    let text = home.to_string_lossy().into_owned();
    let paths = car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(gil::Links)),
    )
    .expect("the home's paths");
    let state = AdvancedState::new(
        paths.clone(),
        Arc::new(registry::shipped(false).expect("the shipped registry")),
        Box::new(|| NOW),
        Arc::new(gil::Counter(Mutex::new(0))) as Arc<dyn Tokens>,
    );
    let rule = state
        .add_reset_rule(
            &Value::from("reset_message"),
            &Value::from("codex"),
            &Value::from(300),
            &Value::from(1),
            &Value::Bool(false),
            &Value::Bool(false),
            &Value::from(THREAD),
            &Value::from("Keep going."),
            &Value::from(RECORD),
            &Value::Null,
        )
        .expect("a message rule");
    assert!(
        state
            .change_rule(
                &Value::from(rule),
                &Value::Null,
                &vec![("state".to_owned(), Value::from("ready"))],
            )
            .expect("the rule due"),
        "the rule is due"
    );
    let store = car_store::Store::open(
        std::path::Path::new(&paths.state_dir),
        Arc::new(car_control::host::Probe),
    )
    .expect("core's store");
    store.set_enabled(true, NOW).expect("recovery on");
    let claimed = if claim {
        let ledger = Guarded::new(Box::new(gil::plug(&home)));
        let mut record = Map::new();
        record.insert("record_id".into(), Value::from(OTHER));
        record.insert("thread_id".into(), Value::from(THREAD));
        match store.reserve_record(&record, NOW, &ledger, None) {
            Ok((claimed, gate, reason)) => Value::Array(vec![
                Value::Bool(claimed),
                gate.map_or(Value::Null, Value::from),
                reason.map_or(Value::Null, Value::from),
            ]),
            Err(error) => Value::from(format!("{error:?}")),
        }
    } else {
        Value::Null
    };
    let started = Instant::now();
    let carried = store
        .errand_guard(None, |permitted| {
            assert!(permitted, "recovery is on");
            state
                .carry_message(&Value::from(rule), &Value::Null)
                .map_err(|error| format!("{error:?}"))
        })
        .expect("core's errand guard");
    let took = started.elapsed();
    state.close();
    drop(store);
    let _ = std::fs::remove_dir_all(&home);
    (claimed, carried, took)
}

#[test]
fn the_message_is_launched_inside_cores_guard_before_any_claim() {
    let (_, carried, _) = scenario("before", false);
    assert_eq!(carried, Ok(true));
}

#[test]
fn after_a_claim_the_message_is_still_launched_inside_cores_guard() {
    let (claimed, carried, took) = scenario("after", true);
    assert_eq!(
        claimed,
        Value::Array(vec![false.into(), "submission_safe".into(), "held".into()]),
        "core's claim asked the plug's ledger, which attached advanced.sqlite"
    );
    assert_eq!(
        carried,
        Ok(true),
        "#72's class: the launch's write waited {took:?} on advanced.sqlite, which core's guard held reserved"
    );
    assert!(took < Duration::from_secs(8), "the launch waited {took:?}");
}
