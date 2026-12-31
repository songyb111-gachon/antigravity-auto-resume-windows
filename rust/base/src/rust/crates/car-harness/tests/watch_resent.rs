//! The engine's minute scan through the real watcher store, measured in a test process of its own.
#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use car_machine::domain::states::RecordState;
use car_machine::json::{Map, Str, Value};
use car_policy::plug::{Guarded, Plug};
use car_store::Store;
use car_store::records::Register;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

#[global_allocator]
static RECORDING: meter::Recording = meter::Recording;
static PEAK: AtomicI64 = AtomicI64::new(0);

struct Active;
impl Plug for Active {}

fn finished(store: &Store, count: i64) {
    for number in 0..count {
        let mut row = Map::new();
        for (name, value) in [
            (
                "thread_id",
                Value::from(format!("0a1b2c3d-0001-7000-8000-{number:012}")),
            ),
            (
                "turn_id",
                Value::from(format!("0a1b2c3d-0002-7000-8000-{number:012}")),
            ),
            ("completed_at", Value::Float(110.0)),
            ("started_at", Value::Float(105.0)),
            ("ordinal", Value::from(number)),
            ("interruption_id", Value::from(format!("{number:064x}"))),
            ("reset_at", Value::Null),
            ("limit_type", Value::lit("x")),
            ("uncertain", Value::Bool(false)),
            ("category", Value::lit("server_5xx")),
        ] {
            row.insert(Str::lit(name), value);
        }
        let how = Register::new(RecordState::WaitingReset);
        assert!(store.register(&row, 120.0 + number as f64, &how).unwrap());
    }
}

#[test]
fn the_minute_scan_holds_only_candidates() {
    let base = std::env::temp_dir().join(format!("car-watch-resent-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let side = world::Side::at(&base, world::BASE);
    let store = Rc::new(Store::open(&base, Arc::new(car_control::host::Probe)).unwrap());
    store.set_enabled(true, 100.0).unwrap();
    finished(&store, 320);
    let db = rusqlite::Connection::open(base.join("state.sqlite")).unwrap();
    db.execute(
        "UPDATE interruptions SET state='recovered', recovery_turn_id=turn_id, submitted_at=120,
        last_claim_at=?, gate_eval='{}'",
        [world::BASE],
    )
    .unwrap();
    let set_gate = |ordinal: i64, gate: &str| {
        let gates = format!(r#"{{"submission_safe":["PASS","{gate}"]}}"#);
        db.execute(
            "UPDATE interruptions SET gate_eval=? WHERE ordinal=?",
            (gates, ordinal),
        )
        .unwrap();
    };
    set_gate(0, "resend");
    set_gate(2, "resending");
    // Make each marker lookup observable. Only true resend gates must reach it.
    rusqlite::Connection::open(side.codex().join("thread_history_1.sqlite"))
        .unwrap()
        .execute_batch("DROP TABLE thread_items")
        .unwrap();
    let seen = Rc::new(Cell::new(0));
    let log = seen.clone();
    let mut engine = side.engine(
        &store,
        Arc::new(Guarded::new(Box::new(Active))),
        Box::new(move |_, event, _| {
            if event == "reconciliation_unavailable" {
                log.set(log.get() + 1)
            }
        }),
        Box::new(|_, _| Ok(())),
    );
    meter::WATCHED
        .set((
            |_, _| {
                PEAK.fetch_max(meter::held_bytes(), Ordering::SeqCst);
            },
            |_| {},
        ))
        .unwrap();
    let mut scan = || {
        let before = meter::held_bytes();
        PEAK.store(before, Ordering::SeqCst);
        engine.watch_resent().unwrap();
        PEAK.load(Ordering::SeqCst) - before
    };
    let one = scan();
    let first = seen.replace(0);
    // The next minute must also find a resend written with a JSON escape.
    set_gate(1, r"res\u0065nd");
    side.clock.turn(61.0);
    let two = scan();
    drop(db);
    drop(engine);
    drop(store);
    std::fs::remove_dir_all(base).unwrap();
    assert_eq!((first, seen.get()), (1, 2));
    // A full 320-row read holds over 2 MiB. Leave room for the keys and the source's scratch data.
    for grew in [one, two] {
        eprintln!("watch_resent held {grew} extra Rust bytes");
        assert!(
            grew < 256 * 1024,
            "watch_resent held {grew} extra Rust bytes"
        );
    }
}
