//! v0.6.27 beta (seat GF2; DECISIONS.md "GF2's F2 question", pick (a)): core's release of a continuation the Goal try's
//! P23 took back (`last_error` `channel_not_taken`, stored `not_delivered_on_open`) clears `recovery_client_id`, so the
//! ordinary continuation that follows is never correlated against the try's own client id. Every other release - every
//! row v0.6.26, the standard edition or an advanced edition with goal continuation off writes - keeps it, as v0.6.26's
//! `store/claims.py` `release_withdrawn` does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_machine::json::{Map, Str, Value};
use car_store::claims::{Claim, Withdrawn, release_clears_client_id};
use car_store::records::{Register, Update};
use car_store::session::Links;
use car_store::{Options, Store};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const CLIENT: &str = "0a1b2c3d-0003-4000-8000-000000000001";
const NOW: f64 = 1_700_000_100.0;

struct StdLinks;

impl Links for StdLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

fn scratch() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "car-store-gf2-release-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn row(pairs: &[(&str, Value)]) -> Map {
    let mut map = Map::new();
    for (name, value) in pairs {
        map.insert(Str::new(name), value.clone());
    }
    map
}

fn key(index: u8) -> String {
    format!("{:02x}", index + 1).repeat(32)
}

/// A usage limit's continuation, queued and then withdrawn with `reason` (stored) and `shown` (its last error), our
/// delete confirmed, the window passed: then released. What is left of `recovery_client_id`.
fn released(index: u8, reason: &str, shown: &str) -> Value {
    let home = scratch();
    let store = Store::open_with(
        &home,
        Options {
            migrate: false,
            check: true,
            clock: Box::new(|| NOW),
            links: Arc::new(StdLinks),
        },
    )
    .expect("opens");
    let id = key(index);
    let record = row(&[
        ("thread_id", Value::from(THREAD)),
        (
            "turn_id",
            Value::from(format!("0a1b2c3d-0002-7000-8000-{index:012}")),
        ),
        ("completed_at", Value::Float(110.0)),
        ("started_at", Value::Float(105.0)),
        ("ordinal", Value::from(i64::from(index))),
        ("interruption_id", Value::from(id.as_str())),
        ("reset_at", Value::Null),
        ("limit_type", Value::from("x")),
        ("uncertain", Value::Bool(false)),
        ("category", Value::from("server_5xx")),
    ]);
    store.set_enabled(true, NOW).unwrap();
    assert!(store.register(&record, NOW, &Register::default()).unwrap());
    assert!(
        store
            .reserve_detailed(&id, NOW + 10.0, &Claim::default())
            .unwrap()
            .0
    );
    store
        .update(
            &id,
            &row(&[
                ("state", Value::from("queued")),
                ("submitted_at", Value::Float(NOW + 20.0)),
                (
                    "queue_id",
                    Value::from("0a1b2c3d-0004-4000-8000-000000000001"),
                ),
                ("recovery_client_id", Value::from(CLIENT)),
            ]),
            &Update::default(),
        )
        .expect("queued");
    store
        .update(
            &id,
            &row(&[
                ("state", Value::from("withdrawn_unconfirmed")),
                ("withdraw_reason", Value::from(reason)),
                ("withdrawn_at", Value::Float(NOW + 30.0)),
                ("withdraw_deleted", Value::Bool(true)),
                ("last_error", Value::from(shown)),
            ]),
            &Update::default(),
        )
        .expect("withdrawn");
    let before = store.get(&id).unwrap().expect("the row");
    assert_eq!(
        release_clears_client_id(&before),
        shown == "channel_not_taken" && reason == "not_delivered_on_open"
    );
    let proofs = Withdrawn {
        window: 300.0,
        later_turn: false,
        marker_rows: 0,
        row_present: false,
        fresh: true,
        target: "waiting_reset".into(),
        next_retry_at: None,
    };
    assert!(
        store.release_withdrawn(&id, NOW + 330.0, &proofs).unwrap(),
        "{reason} / {shown}"
    );
    let after = store.get(&id).unwrap().expect("the row");
    assert_eq!(
        after.get("state"),
        Some(&Value::from("waiting_reset")),
        "{reason}"
    );
    let left = after
        .get("recovery_client_id")
        .cloned()
        .unwrap_or(Value::Null);
    drop(store);
    let _ = std::fs::remove_dir_all(home);
    left
}

#[test]
fn a_goal_try_taken_back_gives_up_its_client_id_when_released() {
    assert_eq!(
        released(0, "not_delivered_on_open", "channel_not_taken"),
        Value::Null
    );
}

#[test]
fn every_other_release_keeps_the_client_id_as_v0626() {
    // Every releasable word as v0.6.26 writes it (stored = shown), queue_for_open's and other_sessions' take-backs
    // (stored not_delivered_on_open, shown as such), and the beta's stored word with another shown reason.
    for (index, (reason, shown)) in [
        ("paused", "paused"),
        ("observe_only", "observe_only"),
        ("window_ended", "window_ended"),
        ("not_delivered_on_open", "not_delivered_on_open"),
        ("paused", "channel_not_taken"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            released(index as u8 + 1, reason, shown),
            Value::from(CLIENT),
            "{reason} / {shown}"
        );
    }
}
