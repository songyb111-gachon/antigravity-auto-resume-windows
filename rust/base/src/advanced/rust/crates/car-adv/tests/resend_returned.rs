//! A second send that core claimed and proved never left is not spent: the plug's real ledger lets the record be claimed
//! once more, once. In a scratch home; no Codex, account or network of this PC is reached.
use std::sync::{Arc, Mutex};

use car_adv::plug::AdvancedPlug;
use car_adv_policy::arming::ArmRequest;
use car_machine::json::{Map, Value};
use car_policy::classify::gates::{Limits, PASS, RESEND, RESEND_RETURNED, Vector, gate};
use car_policy::plug::{Alternative, Answer, Guarded, Point};
use car_store::claims::Claim;

const NOW: f64 = 1_788_628_000.0;
const ID: &str = "once_more_when_unsure";
const KEY: &str = "c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70c70a";
const THREAD: &str = "11111111-1111-7111-8111-111111111111";

fn arm(plug: &AdvancedPlug) {
    let answer = plug.runtime().enter(|runtime| {
        let definition = runtime.registry.get(ID).unwrap().clone();
        let warnings = runtime.arming().warnings(&definition, None);
        let meta = runtime.state.meta().unwrap();
        let answer = runtime
            .arming()
            .arm(&ArmRequest {
                capability: ID.into(),
                state: "armed".into(),
                revision: definition.revision.into(),
                generation: meta["generation"].clone(),
                acknowledged_version: Value::Null,
                warnings: Value::Array(warnings.iter().map(|w| w.as_str().into()).collect()),
                also: Value::Null,
                keep_on: Value::Bool(false),
                actor: "dashboard".into(),
            })
            .expect("armed");
        runtime.states(true, &[]);
        answer
    });
    assert!(
        matches!(&answer, Value::Object(m) if m.get("done") == Some(&Value::Bool(true))),
        "{answer:?}"
    );
}

#[test]
fn a_second_send_that_never_left_is_not_spent() {
    let home = std::env::temp_dir().join(format!("car-resend-returned-{}", std::process::id()));
    let root = car_adv::product::project_root();
    let paths = car_adv::product::hook::paths_of(home.to_str().unwrap(), &root).unwrap();
    let clock = Arc::new(Mutex::new(NOW));
    let plug = AdvancedPlug::new(
        paths.clone(),
        {
            let (paths, clock) = (paths.clone(), clock.clone());
            Box::new(move || {
                let mut options = car_adv::product::options(&paths, &root);
                let clock = clock.clone();
                options.clock = Arc::new(move || *clock.lock().unwrap());
                options
            })
        },
        Box::new(|| car_config::Os::here(false, Arc::new(car_control::host::Probe))),
    );
    arm(&plug);
    let plug = Guarded::new(Box::new(plug));
    let store = car_store::Store::open(
        std::path::Path::new(&paths.state_dir),
        Arc::new(car_control::host::Probe),
    )
    .unwrap();
    store.set_enabled(true, NOW).unwrap();
    let record: Map = [
        ("interruption_id", Value::from(KEY)),
        ("thread_id", THREAD.into()),
        ("turn_id", "22222222-2222-4222-8222-222222222222".into()),
        ("category", "server_5xx".into()),
        ("started_at", Value::Float(NOW - 5.)),
        ("completed_at", Value::Float(NOW - 1.)),
        ("ordinal", 1.into()),
        ("reset_at", Value::Null),
        ("limit_type", "x".into()),
        ("uncertain", Value::Bool(false)),
    ]
    .into_iter()
    .map(|(name, value)| (name.into(), value))
    .collect();
    store.register(&record, NOW, &Default::default()).unwrap();
    assert!(store.reserve(KEY, NOW + 10., &Claim::default()).unwrap());
    let unknown = Map::from([
        ("state".into(), Value::from("submission_unknown")),
        ("last_error".into(), "no_receipt_do_not_resend".into()),
    ]);
    store.update(KEY, &unknown, &Default::default()).unwrap();
    let before = store.get(KEY).unwrap().unwrap();

    let mut gates = Vector::default();
    for name in car_policy::classify::vocab_gen::domain_gates::GATES {
        gates.set(name, gate(PASS, "ok"));
    }
    gates.set("submission_safe", gate(PASS, RESEND));
    let claim = Claim {
        plugged: true,
        carried: [Point::Schedule].into(),
        limits: Some(Limits {
            max_no_progress: 3.,
            max_chain_continuations: 6.,
            max_recovery_attempts: 4.,
            max_chain_seconds: None,
            managed_max_recovery_attempts: None,
        }),
        gates: Some(gates),
        resend: Some((900., 21_600.)),
        caps: Some((100., 0.)),
        ..Claim::default()
    };
    let asks = |at: f64| {
        *clock.lock().unwrap() = at;
        let row = Value::Object(store.get(KEY).unwrap().unwrap());
        plug.schedule(&row, &Value::Null) == Answer::Is(Alternative::Resend)
    };
    let claims = |at: f64| {
        store
            .reserve_ledgered(KEY, at, &claim, Some(&plug))
            .unwrap()
    };
    let refund = |at: f64| {
        let claimed = store.get(KEY).unwrap().unwrap();
        assert!(
            store
                .refund_launch(
                    &before,
                    &Value::Float(at),
                    "submission_unknown",
                    "released_before_send",
                    at + 1.,
                    at + 60.
                )
                .unwrap()
        );
        claimed
    };
    let at = NOW + 1000.;
    assert!(asks(at));
    assert_eq!(claims(at), (true, None, None));
    let claimed = refund(at);
    // Without core's word for it the entry stands, and nothing goes out again.
    assert!(!asks(at + 60.));
    // The word for another claim takes nothing back.
    let mut other = claimed.clone();
    other.insert("submitted_at".into(), Value::Float(at - 1.));
    plug.moved(&Value::Object(other), RESEND_RETURNED);
    assert!(!asks(at + 61.));
    plug.moved(&Value::Object(claimed), RESEND_RETURNED);
    assert!(asks(at + 62.), "the capability stays on and may ask again");
    assert_eq!(claims(at + 62.), (true, None, None));
    // This one may have left: its one time is spent.
    store.update(KEY, &unknown, &Default::default()).unwrap();
    assert!(!asks(at + 2000.));
    drop((store, plug));
    std::fs::remove_dir_all(home).unwrap();
}
