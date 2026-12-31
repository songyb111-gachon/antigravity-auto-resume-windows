//! The Dashboard and the watcher share only the scratch store.
#[path = "../examples/advtime/common.rs"]
#[allow(dead_code)]
mod common;

use car_adv_store::state::arming::Move;
use car_machine::json::{Map, Value};
use common::Case;

const THREAD: &str = "11111111-1111-4111-8111-111111111111";
const CLIENT: &str = "22222222-2222-4222-8222-222222222222";

fn scratch(name: &str, check: impl FnOnce(&Case)) {
    let dir = std::env::temp_dir().join(format!(
        "car-hunt-{name}-{}",
        car_platform::ipc_pipe::uuid4()
    ));
    std::fs::create_dir(&dir).unwrap();
    let mut setup = Map::new();
    setup.insert("home".into(), Value::from(dir.to_str().unwrap()));
    setup.insert("capability".into(), Value::from("fleet_view"));
    let case = Case::new(&setup);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(&case)));
    case.close();
    std::fs::remove_dir_all(dir).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

fn rearm(all: bool) {
    scratch("off", |case| {
        let state = &case.held.state;
        let dashboard = Move {
            actor: Value::from("dashboard"),
            ..Default::default()
        };
        let change = |to: &str| {
            state
                .move_capability(&Value::from("steer_send"), &Value::from(to), &dashboard)
                .unwrap()
        };
        change("armed");
        let id = state
            .add_steer(
                &Value::from(THREAD),
                &Value::from("Please check."),
                &Value::from(CLIENT),
                &Value::Null,
                &Value::Null,
            )
            .unwrap();
        if all {
            state
                .all_off(
                    &dashboard.actor,
                    &Value::from(car_adv_machine::vocabulary::OffReason::ALL[0].as_str()),
                    &Value::Null,
                )
                .unwrap();
        } else {
            change("off");
        }
        change("armed");
        assert!(!state.claim_steer(&Value::from(id)).unwrap());
        assert_eq!(
            state.steers(&Value::from(0)).unwrap()[0].get("reason"),
            Some(&Value::from("turned_off"))
        );
    });
}

#[test]
fn off_ends_requested_steers_without_a_tick() {
    rearm(false);
}
#[test]
fn all_off_ends_requested_steers_without_a_tick() {
    rearm(true);
}

#[test]
fn two_writers_cannot_add_to_the_same_conversation() {
    scratch("double", |case| {
        let state = &case.held.state;
        let add = |key: &str| {
            state.add_chat(
                &Value::from(THREAD),
                &Value::from("Draft"),
                &Value::from(key.repeat(64)),
                &Value::Null,
            )
        };
        add("a").unwrap();
        assert!(add("b").is_err());
        assert_eq!(
            state
                .chats(&Value::Null, &Value::Bool(true), &Value::from(50))
                .unwrap()
                .len(),
            1
        );
    });
}

#[test]
fn pruning_bounds_old_and_excess_finished_chats_but_keeps_pending() {
    use car_adv_store::state::journal::{EVENT_LIMIT, prune};
    scratch("prune", |case| {
        let state = &case.held.state;
        let pending = state
            .add_chat(
                &Value::from(THREAD),
                &Value::from("Draft"),
                &Value::from("f".repeat(64)),
                &Value::from(1),
            )
            .unwrap();
        state
            .writing(|db| {
                db.execute_batch(&format!(
                    "WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n < {})
                INSERT INTO chat_messages(thread_id,state,record_id,created_at,finished_at)
                SELECT '{THREAD}','done',printf('%064x',n),10000000,10000000 FROM seq",
                    EVENT_LIMIT + 2
                ))
                .unwrap();
                prune(db, 10000001.)?;
                let count = || {
                    db.query_row("SELECT count(*) FROM chat_messages", [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap()
                };
                assert_eq!(count(), EVENT_LIMIT + 1);
                prune(db, 20000000.)?;
                assert_eq!(count(), 1);
                Ok(())
            })
            .unwrap();
        assert_eq!(
            state
                .chats(&Value::Null, &Value::Bool(true), &Value::from(50))
                .unwrap()[0]
                .get("chat_id"),
            Some(&Value::from(pending))
        );
    });
}

#[test]
fn a_new_pc_cannot_claim_another_pcs_alias() {
    use car_adv::engine::fleet;
    scratch("alias", |case| {
        let target = std::path::Path::new(&case.paths.home).join("Desk.json");
        std::fs::write(
            &target,
            r#"{"format":"codex-auto-resume/fleet/1","alias":"Desk","written_at":123}"#,
        )
        .unwrap();
        let ours = fleet::ours(&target, "Desk", &Value::Null).unwrap();
        let removed = fleet::remove_old_name(&case.paths.home, "Desk");
        assert_eq!((ours, removed, target.exists()), (false, false, true));
        assert!(!fleet::ours(&target, "Desk", &Value::from(124)).unwrap());
    });
}

/// Its own file is known by the second every version keeps of it, and by the pass that was given up before it said what
/// it wrote - another PC's file of the same name, written at another second, is not.
#[test]
fn a_pc_knows_its_own_file_after_an_update_and_a_late_pass() {
    use car_adv::engine::fleet::{self, Wrote};
    scratch("own-file", |case| {
        let folder = case.paths.home.as_str();
        let file = |at: i64| {
            let text = format!(
                r#"{{"format":"codex-auto-resume/fleet/1","alias":"Desk","written_at":{at}.5}}"#
            );
            std::fs::write(std::path::Path::new(folder).join("Desk.json"), text).unwrap();
        };
        let target = std::path::Path::new(folder).join("Desk.json");
        let ours = |kept: Value| fleet::ours(&target, "Desk", &kept).unwrap();
        file(123);
        assert!(ours(Value::from(123)), "as v0.6.26 kept it");
        assert!(!ours(Value::from(122)));
        assert!(ours(Value::Array(vec![Value::Null, Value::from(123)])));
        assert!(!ours(Value::Array(vec![Value::Null, Value::Null])));
        // A pass that wrote after the last one that said so: known by the second it began.
        assert!(ours(Value::Array(vec![Value::from(99), Value::from(123)])));
        assert!(!ours(Value::from(true)));
        assert!(fleet::remove_if_owned(folder, "Desk", &Value::from(123)));
        assert!(!target.exists());
        assert!(matches!(
            fleet::write(folder, "Desk", &Value::Null, &Value::Null),
            Wrote::Refused(_)
        ));
    });
}

/// A pass that wrote and was given up, or whose watcher ended before the next tick, and then one that failed before it
/// wrote anything: the file is still this PC's.
#[test]
fn a_pc_knows_its_own_file_after_a_late_pass_and_a_failed_one() {
    use car_adv::engine::fleet::{FleetView, Worker};
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::{Arc, OnceLock};
    for cut_off in [false, true] {
        scratch("late-then-failed", |case| {
            let share = std::path::Path::new(&case.paths.home).join("share");
            std::fs::create_dir(&share).unwrap();
            let target = share.join("Desk.json");
            let folder = Value::from(share.to_str().unwrap());
            let fails = Arc::new(AtomicBool::new(false));
            let made = || {
                let whole: Arc<OnceLock<FleetView>> = Arc::default();
                let (held, late) = (whole.clone(), AtomicBool::new(target.exists()));
                let (fails, wrote) = (fails.clone(), target.clone());
                let view = FleetView::new(
                    case.paths.clone(),
                    Box::new(move |now| {
                        if fails.load(SeqCst) {
                            return Err(car_adv::capabilities::Raised::new("OSError"));
                        }
                        let mut status = Map::new();
                        for (name, value) in [
                            ("written_at", Value::Float(now)),
                            ("version", "0.6.29".into()),
                            ("watcher", "running".into()),
                            ("recovery", "on".into()),
                            ("engine", "verified".into()),
                            ("pending", 0.into()),
                            ("states", Value::Object(Map::new())),
                            ("next_check_at", Value::Null),
                            ("usage", Value::Null),
                        ] {
                            status.insert(name.into(), value);
                        }
                        Ok(Value::Object(status))
                    }),
                    Box::new(|run| {
                        run();
                        Ok(Worker(Box::new(|| false)))
                    }),
                    // The first access after the first write takes too long, and the tick gives the pass up.
                    Box::new(move || {
                        if wrote.exists() && !late.swap(true, SeqCst) {
                            held.get().unwrap().give_up_late_now().unwrap();
                        }
                        if late.load(SeqCst) { 100. } else { 0. }
                    }),
                    Box::new(|_| Vec::new()),
                );
                view.bind_to(case.bound());
                assert!(whole.set(view.clone()).is_ok());
                view
            };
            let pass = |view: &FleetView, at: f64| {
                *common::lock(&case.clock) = at;
                view.ticked().unwrap();
                view.begin(at, "Desk".into(), folder.clone()).unwrap();
                // What the pass came to is taken up by the next tick; a watcher that ended has none.
                if !(cut_off && at == 1_800_000_000.) {
                    view.ticked().unwrap();
                }
            };
            let mut view = made();
            pass(&view, 1_800_000_000.);
            assert!(target.exists());
            if cut_off {
                view = made();
            }
            fails.store(true, SeqCst);
            pass(&view, 1_800_000_300.);
            fails.store(false, SeqCst);
            pass(&view, 1_800_000_600.);
            let text = std::fs::read_to_string(&target).unwrap();
            assert!(text.contains("1800000600"), "cut off {cut_off}: {text}");
        });
    }
}

#[test]
fn a_partial_delete_is_not_success() {
    scratch("accounts", |case| {
        let store = car_adv_control::control::autoswitch::saved(&case.paths);
        std::fs::create_dir_all(&store.directory).unwrap();
        let kept = store.directory.join("1111111111111111.dat");
        std::fs::create_dir(&kept).unwrap();
        std::fs::write(store.directory.join("2222222222222222.dat"), b"test").unwrap();
        assert!(store.delete_all(None).is_err());
        assert_eq!(store.ids(), ["1111111111111111"]);
    });
}

#[test]
fn folder_failure_rolls_back_alias_and_generation() {
    scratch("fleet", |case| {
        let state = &case.held.state;
        let cap = Value::from("fleet_view");
        state
            .save_fleet(&"A".into(), &"old".into(), &0.into())
            .unwrap();
        let before = state.wordings(&cap).unwrap();
        let generation = state.meta().unwrap()["generation"].clone();
        state.writing(|db|{
            db.execute_batch("CREATE TRIGGER fail_folder BEFORE INSERT ON wordings WHEN NEW.words='new' BEGIN SELECT RAISE(ABORT,'busy'); END").unwrap();
            Ok(())
        }).unwrap();
        assert!(
            state
                .save_fleet(&"B".into(), &"new".into(), &generation)
                .is_err()
        );
        assert_eq!(state.wordings(&cap).unwrap(), before);
        assert_eq!(state.meta().unwrap()["generation"], generation);
    });
}

#[test]
fn readding_a_credit_window_never_reuses_a_spent_occasion() {
    use car_adv::engine::resetwatch::{Resets, Watch, blank};
    scratch("credit", |case| {
        let state = &case.held.state;
        let (bucket, minutes) = (Value::from("codex"), Value::from(300));
        state
            .add_credit_spend(
                &1.into(),
                &bucket,
                &minutes,
                &1.into(),
                &CLIENT.into(),
                &Value::Null,
            )
            .unwrap()
            .unwrap();
        let mut old = blank(&bucket, &minutes);
        old.insert("hits".into(), 1.into());
        let weekly = blank(&bucket, &10080.into());
        state
            .save_windows(&Value::Array(vec![old.into(), weekly.clone().into()]))
            .unwrap();
        state
            .save_windows(&Value::Array(vec![weekly.into()]))
            .unwrap();
        use car_adv::engine::supervise::Direct;
        let held = case.held.clone();
        let resets = Resets {
            bound: car_adv::engine::usage::Bound::new(std::sync::Arc::new(move |act| {
                held.scoped(act);
                true
            })),
        };
        let watch = Watch {
            resets: &resets,
            reader: None,
            early: false,
            light: false,
            keep_credits: true,
        };
        let rows = watch.rows(&[blank(&bucket, &minutes)]).unwrap();
        assert_eq!(rows[0].1["hits"], Value::from(1));
    });
}

#[test]
fn a_restarted_chat_knows_which_queued_item_to_withdraw() {
    scratch("withdraw", |case| {
        let state = &case.held.state;
        let key = Value::from("a".repeat(64));
        state
            .add_chat(&THREAD.into(), &"draft".into(), &key, &Value::Null)
            .unwrap();
        state
            .chat_queue_moved(
                &key,
                &"sent".into(),
                &Value::Null,
                &Value::Null,
                &CLIENT.into(),
            )
            .unwrap();
        state.close();
        let row = state.chats_in_flight().unwrap().remove(0);
        let record = car_adv::engine::chat::watched(&row.into(), 1800000200., &[])
            .unwrap()
            .unwrap();
        let Value::Object(record) = &record else {
            panic!()
        };
        assert_eq!(record["withdraw"], Value::Bool(true));
        assert_eq!(record["queue_id"], Value::from(CLIENT));
    });
}

/// A message of `THREAD` claimed, and stamped as core stamps it right before it asks Codex.
fn being_sent(case: &Case) -> Value {
    let key = Value::from("a".repeat(64));
    let state = &case.held.state;
    state
        .add_chat(&THREAD.into(), &"draft".into(), &key, &Value::Null)
        .unwrap();
    state
        .writing(|db| {
            db.execute_batch(
                "UPDATE records SET state='in_flight',claims=1,claimed_at=1800000000;
                 UPDATE chat_messages SET sent_at=1800000000;",
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
    key
}

fn chat_row(case: &Case) -> car_adv_store::state::sql::Row {
    let all = case
        .held
        .state
        .chats(&Value::Null, &Value::Null, &50.into());
    all.unwrap().remove(0)
}

/// From the stamp on Codex may have the message: nothing ends it but what core sees of it.
#[test]
fn a_chat_message_being_sent_is_not_cancelled_under_its_send() {
    for how in ["cancel", "off", "all off"] {
        scratch("stamped", |case| {
            let state = &case.held.state;
            let chat = Value::from("codex_chat");
            let dashboard = Move {
                actor: Value::from("dashboard"),
                ..Default::default()
            };
            state
                .move_capability(&chat, &Value::from("armed"), &dashboard)
                .unwrap();
            let key = being_sent(case);
            match how {
                "cancel" => {
                    let said = state.cancel_chat(
                        &"cancelled".into(),
                        &Value::Null,
                        &THREAD.into(),
                        &Value::Null,
                    );
                    assert_eq!(said.unwrap(), 0);
                }
                "off" => {
                    state
                        .move_capability(&chat, &Value::from("off"), &dashboard)
                        .unwrap();
                }
                _ => {
                    let word = car_adv_machine::vocabulary::OffReason::ALL[0].as_str();
                    state
                        .all_off(&dashboard.actor, &Value::from(word), &Value::Null)
                        .unwrap();
                }
            }
            let row = chat_row(case);
            assert_eq!(row["state"], Value::from("in_flight"), "{how}");
            assert_eq!(row["words"], Value::Null, "its words are Codex's now");
            assert_eq!(state.chats_in_flight().unwrap().len(), 1, "{how}: watched");
            if how == "cancel" {
                state
                    .chat_queue_moved(
                        &key,
                        &"sent".into(),
                        &Value::Null,
                        &Value::Null,
                        &CLIENT.into(),
                    )
                    .unwrap();
                let watched = state.chats_in_flight().unwrap().remove(0);
                assert_eq!(watched["queue_id"], Value::from(CLIENT));
            } else {
                // It never reached Codex: what was turned off meanwhile does not wait to be sent another day.
                state
                    .chat_moved(&key, &"not_started".into(), &Value::Null, &Value::Null)
                    .unwrap();
                let row = chat_row(case);
                assert_eq!(row["state"], Value::from("cancelled"), "{how}");
                assert_eq!(row["reason"], Value::from("turned_off"), "{how}");
            }
        });
    }
}

/// A watcher that ended between the stamp and Codex's answer: the message is watched, comes to an end, and the
/// conversation takes the next one.
#[test]
fn a_chat_message_left_at_its_stamp_is_watched_and_ends() {
    scratch("left", |case| {
        let state = &case.held.state;
        let key = being_sent(case);
        state.close();
        let add = |key: &str| {
            state.add_chat(
                &THREAD.into(),
                &"next".into(),
                &key.repeat(64).into(),
                &Value::Null,
            )
        };
        assert!(add("b").is_err(), "one at a time");
        let row = state.chats_in_flight().unwrap().remove(0);
        let record = car_adv::engine::chat::watched(&row.into(), 1800000200., &[]);
        let Some(Value::Object(record)) = &record.unwrap() else {
            panic!()
        };
        assert_eq!(record["state"], Value::from("in_flight"));
        assert_eq!(record["words"], Value::Null);
        assert_eq!(record["withdraw"], Value::Bool(true));
        state
            .chat_moved(&key, &"unproven".into(), &Value::Null, &Value::Null)
            .unwrap();
        assert!(state.chats_in_flight().unwrap().is_empty());
        add("b").unwrap();
    });
}
