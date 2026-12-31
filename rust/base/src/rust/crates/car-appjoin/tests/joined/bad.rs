//! The bad roads. Whatever happens on the way, one stop is answered by at most one message.

use crate::rig::{Folder, Rig, copy_state, folder, text};
use crate::world::*;
use car_machine::app::evidence::{Ownership, TurnOutcome};
use car_machine::app::ids::Marker;
use std::cell::RefCell;
use std::rc::Rc;

const HOUR: f64 = 3_600.0;
const LATER: f64 = RESET + 12.0 * HOUR;

/// A stop that was noticed, a moment before its reset.
fn waiting() -> (Rc<World>, String, Rig) {
    let world = World::new(&ONE);
    let thread = world.stopped(1, "plan");
    let mut rig = Rig::new(&world);
    rig.tick();
    assert_eq!(rig.state(0), "waiting_reset");
    world.clock.set(RESET - 1.0);
    (world, thread, rig)
}

/// Tick until our turn runs, then let it complete.
fn completes(world: &World, thread: &str, rig: &mut Rig) {
    rig.run(world.clock.get() + 300.0, 15.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    world.end(
        thread,
        TurnOutcome::Completed,
        world.clock.get(),
        None,
        true,
    );
    rig.run(world.clock.get() + HOUR, 60.0);
    assert_eq!(rig.state(0), "recovered", "{:?}", rig.log.borrow());
}

fn marker_of(world: &World) -> Option<Marker> {
    let acts = world.acts.borrow();
    Marker::read(P, acts[0].1.rsplit('\n').next()?)
        .or_else(|| Marker::read(P, acts[0].1.rsplit(' ').next()?))
}

#[test]
fn a_reply_that_is_lost_is_never_answered_by_a_second_message() {
    for answers in [
        Answers::Silent(true),
        Answers::Unclear(true),
        Answers::Strange,
        Answers::Began,
    ] {
        for again in [false, true] {
            let (world, thread, mut rig) = waiting();
            world.answers.set(answers);
            rig.run(RESET + 300.0, 15.0);
            assert_eq!(world.sent(), 1, "{answers:?} {:?}", rig.log.borrow());
            if again {
                rig = rig.restarted();
            }
            completes(&world, &thread, &mut rig);
            rig.run(LATER, 600.0);
            assert_eq!(world.sent(), 1, "{answers:?}");
        }
    }
}

#[test]
fn a_message_that_may_be_lost_is_not_sent_again_and_is_known_when_it_comes_after_all() {
    for answers in [Answers::Silent(false), Answers::Unclear(false)] {
        for comes in [false, true] {
            let (world, thread, mut rig) = waiting();
            world.answers.set(answers);
            rig.run(RESET + HOUR, 30.0);
            assert_eq!(
                (world.sent(), rig.state(0)),
                (1, "submission_unknown".into())
            );
            rig = rig.restarted();
            if comes {
                let marker = marker_of(&world);
                assert!(marker.is_some());
                world.begin(&thread, marker, world.clock.get());
                completes(&world, &thread, &mut rig);
            }
            rig.run(LATER, 600.0);
            assert_eq!(world.sent(), 1, "{answers:?}");
            assert_eq!(rig.state(0) == "recovered", comes, "{:?}", rig.state(0));
        }
    }
}

#[test]
fn a_refusal_that_is_clear_is_tried_again_later() {
    for answers in [Answers::Untouched, Answers::Refused] {
        let (world, thread, mut rig) = waiting();
        world.answers.set(answers);
        rig.run(RESET + 90.0, 15.0);
        let tried = world.sent();
        world.answers.set(Answers::Taken);
        rig.run(LATER, 600.0);
        assert_eq!(
            world.sent(),
            tried + 1,
            "{answers:?} {:?}",
            rig.log.borrow()
        );
        let arrived = world.with(&thread, |talk| talk.turns.len());
        assert_eq!(arrived, 2, "one message arrived");
    }
}

#[test]
fn what_happens_between_the_look_and_the_act_stops_the_act() {
    type Change = fn(&World);
    let first = uuid(1, 1);
    let changes: [(&str, Change, Change); 4] = [
        (
            "the app ended",
            |world| world.with(&uuid(1, 1), |talk| talk.owner = Ownership::Closed),
            |world| world.with(&uuid(1, 1), |talk| talk.owner = Ownership::Exact),
        ),
        (
            "nobody can tell who holds it",
            |world| {
                world.blank.borrow_mut().insert("owner");
            },
            |world| world.blank.borrow_mut().clear(),
        ),
        (
            "the pool is used up again",
            |world| world.pools.borrow_mut().get_mut("plan").unwrap().reset = RESET + HOUR,
            |world| world.pools.borrow_mut().get_mut("plan").unwrap().reset = RESET,
        ),
        (
            "the evidence is gone",
            |world| world.evidence.set(false),
            |world| world.evidence.set(true),
        ),
    ];
    for (what, breaks, mends) in changes {
        let (world, thread, mut rig) = waiting();
        assert_eq!(thread, first);
        // The engine's own looks are over when a send is prepared. The evidence is asked for just before it.
        let call = if what.contains("evidence") {
            Call::Probe
        } else {
            Call::Prepare
        };
        world.when(call, 1, breaks);
        while world.hooks.borrow().len() == 1 {
            world.pass(5.0);
            rig.tick();
            assert!(world.clock.get() < RESET + 600.0, "{what}: never asked");
        }
        rig.run(world.clock.get() + 120.0, 15.0);
        assert_eq!(world.sent(), 0, "{what}");
        mends(&world);
        rig.run(LATER, 600.0);
        assert_eq!(world.sent(), 1, "{what} {:?}", rig.log.borrow());
    }
}

#[test]
fn a_person_who_goes_on_is_never_written_over() {
    type Goes = fn(&World);
    let writes: Goes = |world| world.begin(&uuid(1, 1), None, world.clock.get());
    let queues: Goes = |world| {
        let item = Item {
            id: uuid(4, 7),
            marker: None,
        };
        world.with(&uuid(1, 1), |talk| talk.waits.push(item));
    };
    for (what, goes) in [("writes", writes), ("queues", queues)] {
        for call in [
            None,
            Some(Call::Prepare),
            Some(Call::Probe),
            Some(Call::Usage),
        ] {
            let (world, thread, mut rig) = waiting();
            match call {
                None => goes(&world),
                Some(call) => world.when(call, 1, goes),
            }
            rig.run(RESET + 600.0, 15.0);
            assert!(world.hooks.borrow().is_empty(), "{what} at {call:?}");
            assert_eq!(world.sent(), 0, "{what} at {call:?}");
            if what == "queues" {
                world.take_up(&thread);
            }
            world.end(
                &thread,
                TurnOutcome::Completed,
                world.clock.get(),
                None,
                true,
            );
            rig.run(LATER, 900.0);
            assert_eq!(world.sent(), 0, "{what} at {call:?} {:?}", rig.log.borrow());
        }
    }
}

/// The folder as it was when `call` was asked, copied, as a machine that lost its power would hold it.
fn cut_at(world: &Rc<World>, rig: &Rig, call: Call) -> Rc<RefCell<Option<Rc<Folder>>>> {
    let kept = Rc::new(RefCell::new(None));
    let (from, into) = (rig.folder.clone(), kept.clone());
    world.when(call, 1, move |_| {
        let to = folder();
        copy_state(&from, &to);
        *into.borrow_mut() = Some(to);
    });
    kept
}

#[test]
fn a_crash_after_the_claim_never_sends_it_again() {
    // Before the act: the claim is written and nothing left. The new watcher cannot know that, so it does not send.
    let (world, _, mut rig) = waiting();
    let kept = cut_at(&world, &rig, Call::Prepare);
    world.answers.set(Answers::Untouched);
    while kept.borrow().is_none() {
        world.pass(5.0);
        rig.tick();
    }
    drop(rig);
    world.answers.set(Answers::Taken);
    let folder = kept.borrow().clone().unwrap();
    let mut rig = Rig::open(&world, folder);
    rig.run(LATER, 600.0);
    assert_eq!(world.sent(), 0, "{:?}", rig.log.borrow());
    assert_eq!(rig.state(0), "submission_unknown");

    // After the act, before its reply was read: the message is found in the history.
    let (world, thread, mut rig) = waiting();
    let kept = cut_at(&world, &rig, Call::Receipt);
    while kept.borrow().is_none() {
        world.pass(5.0);
        rig.tick();
    }
    assert_eq!(world.sent(), 1);
    drop(rig);
    let folder = kept.borrow().clone().unwrap();
    let mut rig = Rig::open(&world, folder);
    completes(&world, &thread, &mut rig);
    rig.run(LATER, 600.0);
    assert_eq!(world.sent(), 1);
}

#[test]
fn an_unknown_at_any_step_holds_and_the_work_still_goes_on_once_afterwards() {
    for call in Call::ALL {
        for kind in [FAULTS[4], FAULTS[5]] {
            let (world, thread, mut rig) = waiting();
            world.faults.borrow_mut().insert(call, kind);
            rig.run(RESET + 600.0, 15.0);
            let held = world.sent();
            assert!(held <= 1, "{call:?} {kind:?}");
            let needed = [
                Call::Probe,
                Call::Check,
                Call::Prepare,
                Call::Usage,
                Call::Pending,
            ];
            if needed.contains(&call) {
                assert_eq!(held, 0, "{call:?} {kind:?}");
            }
            world.faults.borrow_mut().clear();
            rig.run(RESET + 3.0 * HOUR, 120.0);
            assert_eq!(world.sent(), 1, "{call:?} {kind:?} {:?}", rig.log.borrow());
            world.end(
                &thread,
                TurnOutcome::Completed,
                world.clock.get(),
                None,
                true,
            );
            rig.run(LATER, 600.0);
            let told = (world.sent(), rig.state(0));
            assert_eq!(
                told,
                (1, "recovered".into()),
                "{call:?} {kind:?} {:?}",
                rig.log.borrow()
            );
        }
    }
}

#[test]
fn a_single_fault_at_every_question_of_the_sending_tick_is_no_second_message() {
    // How many questions the tick asks that sends.
    let asked = {
        let (world, _, mut rig) = waiting();
        loop {
            world.pass(5.0);
            let before = world.calls.get();
            rig.tick();
            if world.sent() == 1 {
                break world.calls.get() - before;
            }
            assert!(world.clock.get() < RESET + 600.0);
        }
    };
    assert!((8..80).contains(&asked), "{asked}");
    for nth in 1..=asked {
        let (world, thread, mut rig) = waiting();
        // The same tick again, with this one question faulted.
        loop {
            world.pass(5.0);
            let from = world.calls.get();
            world
                .fault_at
                .set(Some((from + nth, FAULTS[(nth % 6) as usize])));
            rig.tick();
            if world.calls.get() >= from + nth {
                break;
            }
        }
        world.fault_at.set(None);
        assert!(world.sent() <= 1);
        rig.run(world.clock.get() + 1.0 * HOUR, 60.0);
        assert_eq!(world.sent(), 1, "question {nth} {:?}", rig.log.borrow());
        world.end(
            &thread,
            TurnOutcome::Completed,
            world.clock.get(),
            None,
            true,
        );
        rig.run(world.clock.get() + 1.0 * HOUR, 300.0);
        assert_eq!(
            (world.sent(), rig.state(0)),
            (1, "recovered".into()),
            "question {nth}"
        );
    }
}

/// A stop whose continuation was sent this moment and waits in the app.
fn queued() -> (Rc<World>, String, Rig) {
    let (world, thread, mut rig) = waiting();
    world.takes_at_once.set(false);
    while world.sent() == 0 {
        world.pass(5.0);
        rig.tick();
        assert!(world.clock.get() < RESET + 600.0);
    }
    assert_eq!(world.undone.get(), 0);
    (world, thread, rig)
}

#[test]
fn a_message_that_waits_is_taken_back_when_a_person_switches_off() {
    let (world, thread, mut rig) = queued();
    rig.store.set_enabled(false, world.clock.get()).unwrap();
    rig.run(world.clock.get() + 30.0, 15.0);
    assert_eq!(world.undone.get(), 1, "{:?}", rig.log.borrow());
    assert!(world.with(&thread, |talk| talk.waits.is_empty()));
    rig.run(LATER, 600.0);
    assert_eq!(world.sent(), 1);
}

#[test]
fn a_message_the_app_does_not_take_is_taken_back_and_two_never_wait_together() {
    let (world, thread, mut rig) = queued();
    while world.clock.get() < RESET + 4.0 * HOUR {
        world.pass(30.0);
        rig.tick();
        assert!(world.with(&thread, |talk| talk.waits.len()) <= 1);
        // One more act only after the one before was taken back.
        assert!(world.sent() as u32 <= world.undone.get() + 1);
    }
    assert!(world.undone.get() >= 1, "{:?}", rig.log.borrow());
}

#[test]
fn a_relay_that_won_before_pause_can_arrive_after_settlement() {
    let (world, thread, mut rig) = queued();
    let taken = thread.clone();
    world.when(Call::Withdraw, 1, move |world| {
        world.with(&taken, |talk| talk.waits.remove(0));
    });
    rig.store.set_enabled(false, world.clock.get()).unwrap();
    rig.run(RESET + 900.0, 15.0);
    assert!(world.hooks.borrow().is_empty());
    rig.store.set_enabled(true, world.clock.get()).unwrap();
    rig.run(RESET + 2.0 * HOUR, 60.0);
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    world.begin(&thread, marker_of(&world), world.clock.get());
    completes(&world, &thread, &mut rig);
}

#[test]
fn a_confirmed_take_back_allows_one_replacement_after_resume() {
    let (world, thread, mut rig) = queued();
    rig.store.set_enabled(false, world.clock.get()).unwrap();
    rig.run(RESET + 900.0, 15.0);
    assert_eq!(world.undone.get(), 1);
    world.takes_at_once.set(true);
    rig.store.set_enabled(true, world.clock.get()).unwrap();
    rig.run(RESET + 2.0 * HOUR, 60.0);
    assert_eq!(world.sent(), 2, "{:?}", rig.log.borrow());
    assert_eq!(world.with(&thread, |talk| talk.turns.len()), 2);
}

#[test]
fn a_message_the_app_took_while_we_took_it_back_is_not_sent_again() {
    let (world, thread, mut rig) = queued();
    let taken = thread.clone();
    world.when(Call::Withdraw, 1, move |world| world.take_up(&taken));
    rig.run(RESET + 900.0, 15.0);
    assert!(world.hooks.borrow().is_empty());
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    let now = world.clock.get();
    world.end(&thread, TurnOutcome::Completed, now, None, true);
    rig.run(LATER, 600.0);
    assert_eq!((world.sent(), rig.state(0)), (1, "recovered".into()));
}

#[test]
fn a_continuation_that_stops_again_is_known_as_ours_and_is_one_new_wait() {
    for apart in [false, true] {
        let world = World::new(&ONE);
        world.apart.set(apart);
        let thread = world.stopped(1, "plan");
        let mut rig = Rig::new(&world);
        rig.run(RESET + 300.0, 15.0);
        assert_eq!(world.sent(), 1);
        let again = RESET + 5.0 * HOUR;
        world.pools.borrow_mut().get_mut("plan").unwrap().reset = again;
        world.end(
            &thread,
            TurnOutcome::Failed,
            world.clock.get(),
            Some(again),
            true,
        );
        rig.run(again - 60.0, 300.0);
        assert_eq!(world.sent(), 1, "apart {apart}: {:?}", rig.log.borrow());
        assert_eq!(
            rig.records().len(),
            2,
            "apart {apart}: {:?}",
            rig.log.borrow()
        );
        rig.run(again + 600.0, 15.0);
        assert_eq!(world.sent(), 2, "apart {apart}: {:?}", rig.log.borrow());
        let words: Vec<String> = world
            .acts
            .borrow()
            .iter()
            .map(|act| act.1.clone())
            .collect();
        let token = |text: &String| text.rsplit(['\n', ' ']).next().unwrap().to_owned();
        assert_ne!(
            token(&words[0]),
            token(&words[1]),
            "each stop has its own proof"
        );
        let records = rig.records();
        let origins: Vec<String> = records
            .iter()
            .map(|row| text(row, "chain_origin_id"))
            .collect();
        assert_eq!(origins[0], origins[1], "apart {apart}: one chain");
    }
}

#[test]
fn a_person_can_continue_during_the_last_meter_call() {
    let (world, thread, mut rig) = waiting();
    world.when(Call::Prepare, 1, move |world| {
        world.when(Call::Usage, 1, move |world| {
            world.begin(&thread, None, world.clock.get());
        });
    });
    rig.run(RESET + 600.0, 15.0);
    assert!(world.hooks.borrow().is_empty());
    assert_eq!(world.sent(), 0);
}

#[test]
fn an_unchanged_stop_passes_the_last_meter_call() {
    let (world, thread, mut rig) = waiting();
    world.when(Call::Prepare, 1, |world| {
        world.when(Call::Usage, 1, |world| world.pass(1.0));
    });
    completes(&world, &thread, &mut rig);
    assert!(world.hooks.borrow().is_empty());
}

#[test]
fn an_existing_wait_needs_current_kind_permission() {
    for kind in [Some("subagent"), None] {
        let (world, thread, mut rig) = waiting();
        if let Some(kind) = kind {
            world.with(&thread, |talk| talk.kind = kind);
        } else {
            world.blank.borrow_mut().insert("kind");
        }
        rig.run(RESET + 300.0, 30.0);
        assert_eq!(world.sent(), 0, "{kind:?}");
        world.with(&thread, |talk| talk.kind = "persons");
        world.blank.borrow_mut().clear();
        rig.run(RESET + HOUR, 120.0);
        assert_eq!(world.sent(), 1);
    }
}

#[test]
fn an_existing_persons_wait_continues_after_restart() {
    let (world, thread, rig) = waiting();
    completes(&world, &thread, &mut rig.restarted());
}

fn two_failures(second: f64) {
    let world = World::new(&ONE);
    let thread = world.stopped(1, "plan");
    let mut rig = Rig::new(&world);
    rig.tick();
    world.clock.set(second);
    world.begin(&thread, None, second - 1.0);
    world.end(&thread, TurnOutcome::Failed, second, Some(RESET), true);
    world.pass(1.0);
    rig.tick();
    world.clock.set(RESET);
    rig.run(RESET + 600.0, 60.0);
    assert_eq!(rig.records().len(), 2, "{:?}", rig.log.borrow());
    assert_eq!(world.sent(), 1, "{:?}", rig.log.borrow());
    let newer = rig
        .records()
        .into_iter()
        .find(|row| row.get("ordinal") == Some(&car_machine::json::Value::from(20)))
        .unwrap();
    assert_eq!(text(&newer, "marker"), marker_of(&world).unwrap().as_str());
}

#[test]
fn a_new_failure_survives_clock_rollback() {
    two_failures(STOP - 10.0);
}

#[test]
fn a_new_failure_supersedes_the_old_one() {
    two_failures(STOP + 10.0);
}

#[test]
fn the_meter_cannot_hide_eight_seconds_behind_a_rollback() {
    let (world, _, mut rig) = waiting();
    let readings = Rc::new(std::cell::Cell::new(0));
    let seen = readings.clone();
    world.when(Call::Prepare, 1, move |world| {
        world.when(Call::Usage, 1, move |world| {
            seen.set(world.count(Call::Usage));
            world.pass(2.0);
            world.elapsed_extra.set(6.0);
        });
    });
    while world.sent() == 0 && world.clock.get() < RESET + 300.0 {
        world.pass(5.0);
        rig.tick();
    }
    assert_eq!(world.sent(), 1);
    assert!(readings.get() > 0);
    assert!(world.count(Call::Usage) > readings.get(), "old look used");
}

#[test]
fn a_hex_receipt_survives_restart_for_pause_and_cancel() {
    for cancel in [false, true] {
        let world = World::new(&HEX);
        let thread = world.stopped(1, "plan");
        world.takes_at_once.set(false);
        let mut rig = Rig::new(&world);
        rig.tick();
        world.clock.set(RESET);
        while world.sent() == 0 && world.clock.get() < RESET + 300.0 {
            world.pass(5.0);
            rig.tick();
        }
        assert_eq!(world.with(&thread, |talk| talk.waits[0].id.len()), 32);
        let mut rig = rig.restarted();
        if cancel {
            rig.store
                .cancel_thread(&thread, world.clock.get(), "gui")
                .unwrap();
        } else {
            rig.store.set_enabled(false, world.clock.get()).unwrap();
        }
        rig.run(world.clock.get() + 60.0, 15.0);
        assert_eq!(world.undone.get(), 1, "{:?}", rig.log.borrow());
        assert!(world.with(&thread, |talk| talk.waits.is_empty()));
        assert_eq!(world.sent(), 1);
    }
}

#[test]
fn a_hex_receipt_also_allows_ordinary_delivery() {
    let world = World::new(&HEX);
    let thread = world.stopped(1, "plan");
    let mut rig = Rig::new(&world);
    rig.tick();
    world.clock.set(RESET);
    completes(&world, &thread, &mut rig);
    assert!(
        !rig.log
            .borrow()
            .iter()
            .any(|event| event == "post_send_bookkeeping_failed")
    );
}

#[test]
fn a_copy_cannot_bind_a_queued_submission() {
    for plugin in [true, false] {
        let (world, thread, mut rig) = queued();
        world.copied_by_plugin.set(plugin);
        world.begin(&thread, marker_of(&world), world.clock.get());
        world.end(
            &thread,
            TurnOutcome::Completed,
            world.clock.get(),
            None,
            true,
        );
        rig.run(world.clock.get() + 30.0, 5.0);
        let row = &rig.records()[0];
        assert_eq!(
            row.get("recovery_turn_id"),
            Some(&car_machine::json::Value::Null),
            "{plugin}: {:?}",
            rig.log.borrow()
        );
        assert_ne!(rig.state(0), "recovered");
        assert_eq!(world.sent(), 1);
    }
}

#[test]
fn an_original_from_the_expected_origin_can_be_bound() {
    let (world, thread, mut rig) = queued();
    world.take_up(&thread);
    completes(&world, &thread, &mut rig);
}
