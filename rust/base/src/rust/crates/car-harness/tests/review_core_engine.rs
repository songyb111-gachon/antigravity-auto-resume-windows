//! Reproducers for REVIEW-CORE.md, using the repeat check's scratch databases and backend.

#[path = "repeat/meter.rs"]
mod meter;
#[path = "repeat/world.rs"]
mod world;

use std::sync::Arc;

use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use world::World;

fn scratch(case: &str, run: impl FnOnce(&mut World) + std::panic::UnwindSafe) {
    let root =
        std::env::temp_dir().join(format!("car-v0630-hunt-core-{case}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let result = std::panic::catch_unwind(|| {
        let mut world = World::at(&root, world::BASE, &|_, _, _| Arc::new(Guarded::null()));
        run(&mut world);
    });
    std::fs::remove_dir_all(root).unwrap();
    if let Err(error) = result {
        std::panic::resume_unwind(error);
    }
}

#[test]
fn catching_up_one_conversation_at_a_time_bounds_lag_history() {
    scratch("history", |w| {
        for _ in 0..520 {
            let id = w.new_conversation();
            // An unavailable projection followed by a complete one, never two lags at once.
            assert_eq!(w.engine.projection_now(&id), Some(false));
            w.codex(|home| home.add_thread(&id));
            assert_eq!(w.engine.projection_now(&id), Some(true));
            w.clock.turn(86400.0);
        }
        let sizes: std::collections::HashMap<_, _> = w.engine.probe_sizes().into_iter().collect();
        assert_eq!(sizes["stale_since"], 0);
        assert!(
            sizes["stale_seen"] <= 513,
            "retained {} IDs",
            sizes["stale_seen"]
        );
    });
}

#[test]
fn losing_the_observation_history_cannot_prove_continuous_freshness() {
    scratch("withdrawal", |w| {
        let target = w.conversation();
        let start = w.clock.now();
        w.sim
            .outcome
            .store(world::QUEUED, std::sync::atomic::Ordering::SeqCst);
        w.codex(|home| home.fail_usage(&target, start, start + 600.0));
        w.tick(1.0);
        w.tick(700.0);
        assert_eq!(w.state(&target).0, "queued");
        w.store.set_enabled(false, w.clock.now()).unwrap();
        w.watch(1.0);
        assert_eq!(w.state(&target).0, "withdrawn_unconfirmed");
        let withdrawn = w.clock.now();
        assert_eq!(w.engine.projection_now(&target), Some(true));
        w.clock.turn(1.0);
        let history = w.codex(|home| home.root.join("thread_history_1.sqlite"));
        let db = rusqlite::Connection::open(history).unwrap();
        let change = |delta: i64| {
            let rows = db
                .execute(
                    "UPDATE thread_history_projection_state
                 SET next_rollout_byte_offset = next_rollout_byte_offset + ?1 WHERE thread_id = ?2",
                    rusqlite::params![delta, target],
                )
                .unwrap();
            assert_eq!(rows, 1);
        };
        change(-1);
        assert_eq!(w.engine.projection_now(&target), Some(false));
        // Other pending records have no projection available. Crossing the limit clears both maps.
        for _ in 0..513 {
            let id = w.new_conversation();
            assert_eq!(w.engine.projection_now(&id), Some(false));
        }
        w.clock.turn(w.engine.options.delivery_timeout_seconds);
        change(1);
        assert_eq!(w.engine.projection_now(&target), Some(true));
        let fresh = w.engine.fresh_throughout(&target, withdrawn);
        w.watch(1.0);
        assert_eq!(
            (fresh, w.state(&target).0.as_str()),
            (false, "submission_unknown")
        );
    });
}

#[test]
fn expired_delivery_windows_do_not_accumulate() {
    scratch("opened", |w| {
        let loaded = Value::from("loaded");
        let window = w.engine.options.delivery_timeout_seconds;
        let mut sizes = Vec::new();
        for i in 1..=1024 {
            let mut row = Map::new();
            row.insert("interruption_id".into(), Value::from(format!("{i:064x}")));
            let first = w.clock.now();
            assert_eq!(w.engine.open_reason(&row, &loaded, first).unwrap(), None);
            w.clock.turn(window);
            assert_eq!(
                w.engine
                    .open_reason(&row, &loaded, w.clock.now())
                    .unwrap()
                    .as_deref(),
                Some("not_delivered_on_open")
            );
            w.clock.turn(3600.0);
            if i % 512 == 0 {
                // The queue has drained. Nothing in the store requires a timer.
                w.tick(1.0);
                let counts: std::collections::HashMap<_, _> =
                    w.engine.probe_sizes().into_iter().collect();
                sizes.push(counts["loaded_since"]);
            }
        }
        assert_eq!(
            sizes[1], sizes[0],
            "expired entries at each checkpoint: {sizes:?}"
        );
    });
}

#[test]
fn sleep_hold_covers_an_extra_home_before_it_can_send() {
    scratch("sleep", |w| {
        let start = w.clock.now();
        let side = world::Side::at(&w.store.state_dir.join("extra"), start);
        let mut extra = side.engine(
            &w.store,
            Arc::new(Guarded::null()),
            Box::new(|_, _, _| {}),
            Box::new(|_, _| Ok(())),
        );
        extra.home_key = "b".repeat(64);
        for engine in [&mut w.engine, &mut extra] {
            engine
                .policy_values
                .insert("ask_after_sleep_minutes".into(), "m30".into());
        }
        let thread = side.sim.home().new_id();
        side.sim.home().fail_usage(&thread, start, start + 600.0);
        side.clock.turn(1.0);
        extra.tick().unwrap();
        assert_eq!(w.state(&thread).0, "waiting_reset");
        let sends = || side.sim.sends.load(std::sync::atomic::Ordering::SeqCst);
        assert_eq!(sends(), 0);

        // watchloop.rs:743-761 and homes.rs:348-353 deliver the wake to the default
        // engine, then tick that engine and the extra one over the same state.
        let since = side.clock.now();
        side.clock.turn(3600.0);
        w.clock.turn(3601.0);
        w.engine.after_sleep(since, 3600.0, since + 3600.0).unwrap();
        w.engine.tick().unwrap();
        extra.tick().unwrap();
        assert_eq!(sends(), 0, "a reset during sleep must wait for consent");
    });
}

/// What is forgotten still counts: a conversation that caught up and was then forgotten cannot be said fresh from before
/// the last lag forgotten, and can from after it.
#[test]
fn a_forgotten_lag_still_denies_freshness_from_before_it() {
    scratch("forgotten", |w| {
        let behind = |w: &mut World| {
            let id = w.new_conversation();
            assert_eq!(w.engine.projection_now(&id), Some(false));
            w.codex(|home| home.add_thread(&id));
            assert_eq!(w.engine.projection_now(&id), Some(true));
            id
        };
        let before = w.clock.now();
        w.clock.turn(1.0);
        let first = behind(w);
        w.clock.turn(1.0);
        let after = w.clock.now();
        assert!(!w.engine.fresh_throughout(&first, before));
        assert!(w.engine.fresh_throughout(&first, after));
        w.clock.turn(1.0);
        for _ in 0..512 {
            behind(w);
        }
        assert!(!w.engine.fresh_throughout(&first, before));
        assert!(w.engine.fresh_throughout(&first, after));
    });
}

/// A conversation behind for long stays so however many others fall behind: it is not taken for a short lag again.
#[test]
fn a_long_lag_is_not_forgotten_into_a_short_one() {
    scratch("long", |w| {
        let id = w.new_conversation();
        assert_eq!(w.engine.projection_fresh(&id), Some(true));
        w.clock
            .turn(w.engine.options.projection_grace_seconds + 1.0);
        assert_eq!(w.engine.projection_fresh(&id), Some(false));
        for _ in 0..520 {
            let other = w.new_conversation();
            assert_eq!(w.engine.projection_now(&other), Some(false));
        }
        assert_eq!(w.engine.projection_fresh(&id), Some(false));
        // Nobody looks at the others any more: they go as new ones come, and this one stays.
        for _ in 0..5 {
            w.clock.turn(3600.0);
            assert_eq!(w.engine.projection_fresh(&id), Some(false));
            let other = w.new_conversation();
            assert_eq!(w.engine.projection_now(&other), Some(false));
        }
        let sizes: std::collections::HashMap<_, _> = w.engine.probe_sizes().into_iter().collect();
        assert_eq!((sizes["stale_since"], sizes["stale_seen"]), (512, 512));
    });
}

/// The window of a continuation still in Codex's queue is not started again by a tick, its end included; once it is
/// taken back and waits again, the next one has a window of its own.
#[test]
fn a_queued_continuation_keeps_its_delivery_window() {
    scratch("window", |w| {
        let target = w.conversation();
        let start = w.clock.now();
        w.sim
            .outcome
            .store(world::QUEUED, std::sync::atomic::Ordering::SeqCst);
        w.codex(|home| home.fail_usage(&target, start, start + 600.0));
        w.tick(1.0);
        w.tick(700.0);
        assert_eq!(w.state(&target).0, "queued");
        let row = w.store.get(&w.record(&target)).unwrap().unwrap();
        let loaded = Value::from("loaded");
        let ended = |w: &mut World| {
            let now = w.clock.now();
            w.engine.open_reason(&row, &loaded, now).unwrap().is_some()
        };
        assert!(!ended(w));
        let window = w.engine.options.delivery_timeout_seconds;
        w.clock.turn(window);
        w.engine.observe_projections().unwrap();
        assert!(ended(w));
        w.engine.observe_projections().unwrap();
        assert!(ended(w));
        w.store.set_enabled(false, w.clock.now()).unwrap();
        for _ in 0..4 {
            w.watch(window);
        }
        assert_eq!(w.state(&target).0, "waiting_poll");
        w.engine.observe_projections().unwrap();
        assert!(!ended(w));
    });
}

/// The watcher ends and another starts over the same state and the same Codex.
fn restarted(w: &mut World) {
    let aside = world::Side::at(&w.store.state_dir.join("aside"), w.clock.now());
    let mut next = aside.engine(
        &w.store,
        Arc::new(Guarded::null()),
        Box::new(|_, _, _| {}),
        Box::new(|_, _| Ok(())),
    );
    std::mem::swap(&mut next.source, &mut w.engine.source);
    std::mem::swap(&mut next.backend, &mut w.engine.backend);
    std::mem::swap(&mut next.clock, &mut w.engine.clock);
    w.engine = next;
}

/// A continuation Codex says it deleted for a Pause, `lag` seconds behind its rollout as the watch looks, the watcher
/// started again before the delivery window ends if `again`. What it becomes.
fn taken_back(lag: bool, again: bool) -> String {
    let mut became = String::new();
    let shown = std::panic::AssertUnwindSafe(&mut became);
    scratch(&format!("restart-{lag}-{again}"), move |w| {
        let shown = shown;
        let target = w.conversation();
        let start = w.clock.now();
        w.sim
            .outcome
            .store(world::QUEUED, std::sync::atomic::Ordering::SeqCst);
        w.codex(|home| home.fail_usage(&target, start, start + 600.0));
        w.tick(1.0);
        w.tick(700.0);
        w.store.set_enabled(false, w.clock.now()).unwrap();
        w.watch(1.0);
        assert_eq!(w.state(&target).0, "withdrawn_unconfirmed");
        let history = w.codex(|home| home.root.join("thread_history_1.sqlite"));
        let moved = |by: i64| {
            let changed = rusqlite::Connection::open(&history).unwrap().execute(
                "UPDATE thread_history_projection_state
                 SET next_rollout_byte_offset = next_rollout_byte_offset + ?1 WHERE thread_id = ?2",
                rusqlite::params![by, target],
            );
            assert_eq!(changed.unwrap(), 1);
        };
        if lag {
            moved(-1);
        }
        w.watch(2.0);
        assert_eq!(w.state(&target).0, "withdrawn_unconfirmed");
        if lag {
            moved(1);
        }
        if again {
            restarted(w);
        }
        w.watch(w.engine.options.delivery_timeout_seconds);
        *shown.0 = w.state(&target).0;
    });
    became
}

/// What the watch saw of a withdrawal outlives the watcher: behind once is behind for the watcher started after it,
/// and a restart alone costs no recovery.
#[test]
fn a_lag_seen_before_a_restart_still_denies_the_release() {
    assert_eq!(taken_back(true, false), "submission_unknown");
    assert_eq!(taken_back(true, true), "submission_unknown");
    assert_eq!(taken_back(false, true), "waiting_poll");
}

/// The wall clock put back, then so many others behind that the lag is forgotten: it was behind when it was, not when
/// the clock says now.
#[test]
fn a_lag_forgotten_after_the_clock_went_back_keeps_its_time() {
    scratch("back", |w| {
        let target = w.new_conversation();
        let withdrawn = w.clock.now();
        w.clock.turn(1.0);
        assert_eq!(w.engine.projection_now(&target), Some(false));
        w.clock.turn(-61.0);
        for _ in 0..520 {
            let other = w.new_conversation();
            assert_eq!(w.engine.projection_now(&other), Some(false));
        }
        w.codex(|home| home.add_thread(&target));
        w.clock.turn(300.0);
        assert!(!w.engine.fresh_throughout(&target, withdrawn));
        assert!(w.engine.fresh_throughout(&target, w.clock.now()));
    });
}

/// Many behind at once are all remembered while they are; as they catch up the memory is bounded again.
#[test]
fn many_lags_at_once_are_bounded_as_they_end() {
    scratch("many", |w| {
        let before = w.clock.now();
        w.clock.turn(1.0);
        let all: Vec<String> = (0..530).map(|_| w.new_conversation()).collect();
        for id in &all {
            assert_eq!(w.engine.projection_now(id), Some(false));
        }
        for id in &all {
            w.codex(|home| home.add_thread(id));
            assert_eq!(w.engine.projection_now(id), Some(true));
        }
        let sizes: std::collections::HashMap<_, _> = w.engine.probe_sizes().into_iter().collect();
        assert_eq!((sizes["stale_since"], sizes["stale_seen"]), (0, 512));
        assert!(all.iter().all(|id| !w.engine.fresh_throughout(id, before)));
    });
}

/// A continuation gone from Codex's queue without a trace is never queued for opening again: its times go, though the
/// recovery stays uncertain for good.
#[test]
fn an_item_gone_from_the_queue_leaves_no_window() {
    scratch("gone", |w| {
        let target = w.conversation();
        let start = w.clock.now();
        w.sim
            .outcome
            .store(world::QUEUED, std::sync::atomic::Ordering::SeqCst);
        w.codex(|home| home.fail_usage(&target, start, start + 600.0));
        w.tick(1.0);
        w.tick(700.0);
        let row = w.store.get(&w.record(&target)).unwrap().unwrap();
        let now = w.clock.now();
        let loaded = Value::from("loaded");
        let kept = |w: &World| {
            let sizes: std::collections::HashMap<_, _> =
                w.engine.probe_sizes().into_iter().collect();
            sizes["loaded_since"]
        };
        assert_eq!(w.engine.open_reason(&row, &loaded, now).unwrap(), None);
        let uncertain = |queue: &str| {
            rusqlite::Connection::open(&w.store.path)
                .unwrap()
                .execute_batch(&format!(
                    "UPDATE interruptions SET state='submission_unknown'{queue}"
                ))
                .unwrap()
        };
        uncertain("");
        w.engine.observe_projections().unwrap();
        assert_eq!(kept(w), 1, "it still owns its row in the queue");
        uncertain(", queue_id=NULL");
        w.engine.observe_projections().unwrap();
        assert_eq!(kept(w), 0);
    });
}

#[test]
fn a_person_keeps_their_edit_even_with_our_marker_and_queue_id() {
    scratch("edited", |w| {
        let thread = w.conversation();
        let start = w.clock.now();
        w.sim
            .outcome
            .store(world::QUEUED, std::sync::atomic::Ordering::SeqCst);
        w.codex(|home| home.fail_usage(&thread, start, start + 600.0));
        w.tick(1.0);
        w.tick(700.0);
        assert_eq!(w.state(&thread).0, "queued");
        let queue = w.codex(|home| home.root.join("queue_1.sqlite"));
        let db = rusqlite::Connection::open(queue).unwrap();
        let changed = db.execute(
            "UPDATE queued_items SET payload_json=json_set(payload_json, '$.UserInput.content[0].text',
            'My edit ' || json_extract(payload_json, '$.UserInput.content[0].text')) WHERE thread_id=?1",
            [&thread]
        ).unwrap();
        assert_eq!(changed, 1);
        restarted(w);
        w.store.set_enabled(false, w.clock.now()).unwrap();
        w.watch(1.0);
        let left: i64 = db
            .query_row(
                "SELECT count(*) FROM queued_items WHERE thread_id=?1",
                [&thread],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 1, "the edited item must remain in Codex");
        assert_eq!(w.state(&thread).0, "handed_over");
    });
}
