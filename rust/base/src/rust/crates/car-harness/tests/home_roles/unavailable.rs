use super::*;
use std::{
    cell::{Cell, RefCell},
    fs,
    os::windows::fs::OpenOptionsExt,
    rc::Rc,
};

#[derive(Debug, PartialEq, Clone, Copy)]
enum Block {
    Directory,
    Temporary,
    ReadOnly,
    Last,
    LastSpent,
    Compare,
    Locked,
}

#[test]
fn no_draft_and_a_persistent_directory() {
    walk(Block::Directory, false);
}
#[test]
fn two_minutes_then_the_words_travel_once() {
    walk(Block::Temporary, false);
}
#[test]
fn a_readable_draft_cannot_be_removed() {
    walk(Block::ReadOnly, false);
}
#[test]
fn unavailable_only_at_the_last_gate() {
    walk(Block::Last, false);
}
#[test]
fn unreadable_from_the_claim_until_launch() {
    walk(Block::Compare, false);
}
#[test]
fn unavailable_after_spending() {
    walk(Block::LastSpent, false);
}
#[test]
fn the_second_home_also_goes_plain() {
    walk(Block::Locked, true);
}
#[test]
fn the_unread_draft_is_pruned_after_plain_submission() {
    walk(Block::Locked, false);
}

fn walk(block: Block, extra: bool) {
    let w = scratch(&format!("words-{block:?}-{extra}"));
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let folder = "a".repeat(64);
    let thread = fail(&side);
    let mut engine = if extra {
        reader(&w, &side, &"b".repeat(64), &folder)
    } else {
        reader(&w, &side, &folder, "")
    };
    let clock = side.clock.clone();
    engine.monotonic = Box::new(move || clock.now());
    engine.tick().unwrap();
    let id = w.record(thread);
    assert!(!id.is_empty());
    let path = w.store.state_dir.join("once-words.json");
    let handle = Rc::new(RefCell::new(None));
    let kept = Rc::new(Cell::new(0));
    let lock = handle.clone();
    let file = path.clone();
    let notices = kept.clone();
    engine.log_sink = Box::new(move |_, event, _| {
        if event == "once_words_kept" {
            notices.set(notices.get() + 1);
        }
        if matches!(block, Block::Last | Block::LastSpent) && event == "queue_submission_started" {
            if !file.exists() {
                fs::write(&file, "{}").unwrap();
            }
            lock.replace(Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&file)
                    .unwrap(),
            ));
        }
    });
    match block {
        Block::Directory => fs::create_dir(&path).unwrap(),
        Block::Compare => {
            draft(&w, &id, "Private addition");
            let file = path.clone();
            let lock = handle.clone();
            engine.presend_problem_replaced = Some(Box::new(move |_, _| {
                lock.replace(Some(
                    fs::OpenOptions::new()
                        .read(true)
                        .share_mode(0)
                        .open(&file)
                        .unwrap(),
                ));
                Ok(None)
            }));
        }
        Block::LastSpent => draft(&w, &id, "Private addition"),
        Block::Last => fs::write(&path, "{}").unwrap(),
        _ => {
            draft(&w, &id, "Private addition");
            handle.replace(Some(
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(u32::from(block == Block::ReadOnly))
                    .open(&path)
                    .unwrap(),
            ));
        }
    }
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    for i in 0..=5 {
        side.clock.turn(if i == 0 { 130. } else { 60. });
        if i == 2 && block == Block::Temporary {
            handle.take();
        }
        engine.tick().unwrap();
        if matches!(block, Block::Last | Block::LastSpent | Block::Compare) {
            handle.take();
        }
        let due = if block == Block::Temporary { 2 } else { 5 };
        assert_eq!(sent(&side), u64::from(i >= due), "look {i}");
        if i == due {
            assert_eq!(
                message(&side).contains("Private addition"),
                block == Block::Temporary
            );
        }
        if i < due {
            assert_eq!(
                w.store.get(&id).unwrap().unwrap()["attempt_count"],
                0.into()
            );
        }
    }
    assert_eq!(kept.get(), i32::from(block != Block::Temporary));

    handle.take();
    if matches!(
        block,
        Block::Locked | Block::ReadOnly | Block::Compare | Block::LastSpent
    ) {
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("Private addition")
        );
        if !extra {
            side.clock.turn(60.);
            engine.tick().unwrap();
            assert!(
                !fs::read_to_string(&path)
                    .unwrap_or_default()
                    .contains("Private addition")
            );
            assert_eq!(sent(&side), 1);
        }
    }
}

#[test]
fn a_resend_cannot_collect_words_left_by_a_plain_send() {
    use car_engine::Backend;
    use car_policy::classify::gates::{PASS, RESEND, decode_gates, gate};
    let w = scratch("words-resend");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&side);
    let mut engine = reader(&w, &side, &"a".repeat(64), "");
    let clock = side.clock.clone();
    engine.monotonic = Box::new(move || clock.now());
    engine.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Never on resend");
    let path = w.store.state_dir.join("once-words.json");
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    side.sim.outcome.store(world::UNKNOWN, Ordering::SeqCst);
    for step in [130., 300.] {
        side.clock.turn(step);
        engine.tick().unwrap();
    }
    assert_eq!(sent(&side), 1);
    drop(locked);
    assert!(
        fs::read_to_string(&path)
            .unwrap()
            .contains("Never on resend")
    );
    // Exercise the resend path before the next tick can prune the file.
    side.clock.turn(1000.);
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let row = w.store.get(&id).unwrap().unwrap();
    struct Schedule;
    impl car_policy::plug::Plug for Schedule {}
    engine.plug = Arc::new(Guarded::new(Box::new(Schedule)));
    let mut gates = decode_gates(&row["gate_eval"]);
    gates.set("submission_safe", gate(PASS, RESEND));
    engine
        .dispatch(
            &row,
            &side.sim.app_identity().unwrap(),
            &mut gates,
            &engine.limits(),
            None,
            None,
            true,
            false,
        )
        .unwrap();
    assert_eq!(sent(&side), 2, "{:?}", row["last_error"]);
    assert!(!message(&side).contains("Never on resend"));
    side.clock.turn(60.);
    engine.tick().unwrap();
    assert!(
        !fs::read_to_string(&path)
            .unwrap_or_default()
            .contains("Never on resend")
    );
}

#[test]
fn two_homes_have_independent_deadlines_and_the_next_readable_record_uses_its_words() {
    let w = scratch("words-shared");
    let [a, b] = ["a", "b"].map(|name| Side::at(&w.store.state_dir.join(name), BASE));
    let folder = "a".repeat(64);
    let mut first = reader(&w, &a, &folder, "");
    let mut other = reader(&w, &b, &folder, &"b".repeat(64));
    other.word_wait = first.word_wait.clone();
    let kept = Rc::new(Cell::new(0));
    for (engine, side) in [(&mut first, &a), (&mut other, &b)] {
        let clock = side.clock.clone();
        engine.monotonic = Box::new(move || clock.now());
        let count = kept.clone();
        engine.log_sink = Box::new(move |_, event, _| {
            if event == "once_words_kept" {
                count.set(count.get() + 1);
            }
        });
        side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    }
    fail(&a);
    b.sim.home().fail_usage(&b.own[1], BASE, BASE + 60.);
    b.clock.turn(1.);
    first.tick().unwrap();
    other.tick().unwrap();
    let path = w.store.state_dir.join("once-words.json");
    fs::write(&path, "{}").unwrap();
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    a.clock.turn(130.);
    first.tick().unwrap();
    b.clock.turn(370.);
    other.tick().unwrap();
    assert_eq!(sent(&a) + sent(&b), 0);
    b.clock.turn(60.);
    other.tick().unwrap();
    assert_eq!(sent(&b), 0);
    a.clock.turn(300.);
    first.tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert_eq!(kept.get(), 1);
    b.clock.turn(240.);
    other.tick().unwrap();
    assert_eq!(sent(&b), 1);
    assert_eq!(kept.get(), 2);
    drop(locked);
    let now = a.clock.now();
    let next = &a.own[2];
    a.sim.home().fail_usage(next, now, now + 60.);
    a.clock.turn(1.);
    first.tick().unwrap();
    draft(&w, &w.record(next), "Back in service");
    a.clock.turn(130.);
    first.tick().unwrap();
    assert_eq!(sent(&a), 2);
    let payload: String = rusqlite::Connection::open(a.codex().join("queue_1.sqlite"))
        .unwrap()
        .query_row(
            "SELECT payload_json FROM queued_items WHERE thread_id=?1",
            [next],
            |row| row.get(0),
        )
        .unwrap();
    assert!(payload.contains("Back in service"));
}

#[test]
fn a_cancelled_spend_cannot_make_the_next_draft_go_plain() {
    let w = scratch("words-next");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let mut engine = reader(&w, &a, &"a".repeat(64), "");
    let clock = a.clock.clone();
    engine.monotonic = Box::new(move || clock.now());
    let first = fail(&a);
    let second = &a.own[1];
    a.sim.home().fail_usage(second, BASE, BASE + 330.);
    engine.tick().unwrap();
    let id = w.record(first);
    draft(&w, &id, "Cancelled");
    draft(&w, &w.record(second), "Other draft");
    let path = w.store.state_dir.join("once-words.json");
    let mut handle = None;
    engine.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            handle.get_or_insert_with(|| {
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .unwrap()
            });
        }
    });
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    a.clock.turn(130.);
    engine.tick().unwrap();
    assert_eq!(sent(&a), 0);
    w.store
        .cancel_interruption(&id, a.clock.now(), "gui")
        .unwrap();
    engine.log_sink = Box::new(|_, _, _| {});
    a.clock.turn(300.);
    engine.tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(message(&a).contains("Other draft"));
    assert!(!message(&a).contains("Cancelled"));
}

#[test]
fn a_busy_file_after_a_long_gap_gets_its_own_grace() {
    let w = scratch("words-gap");
    let side = Side::at(&w.store.state_dir.join("a"), BASE);
    let mut engine = reader(&w, &side, &"a".repeat(64), "");
    let clock = side.clock.clone();
    engine.monotonic = Box::new(move || clock.now());
    let first = fail(&side);
    let second = &side.own[1];
    side.sim.home().fail_usage(second, BASE, BASE + 330.);
    engine.tick().unwrap();
    let id = w.record(first);
    draft(&w, &w.record(second), "At night");
    let lock = || {
        fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(w.store.state_dir.join("once-words.json"))
            .unwrap()
    };
    side.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    let held = lock();
    side.clock.turn(130.);
    engine.tick().unwrap();
    drop(held);
    w.store
        .cancel_interruption(&id, side.clock.now(), "gui")
        .unwrap();
    side.clock.turn(3600.);
    let held = lock();
    engine.tick().unwrap();
    drop(held);
    assert_eq!(sent(&side), 0);
    side.clock.turn(60.);
    engine.tick().unwrap();
    assert_eq!(sent(&side), 1);
    assert!(message(&side).contains("At night"));
}

#[test]
fn empty_expansion_is_spent_by_the_plain_send() {
    let w = scratch("empty-expansion");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&a);
    let mut e = reader(&w, &a, &"a".repeat(64), "");
    e.tick().unwrap();
    draft(&w, &w.record(thread), "{attempt}");
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    a.clock.turn(130.);
    e.tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(!message(&a).contains("{attempt}"));
    assert!(
        !fs::read_to_string(w.store.state_dir.join("once-words.json"))
            .unwrap_or_default()
            .contains("{attempt}")
    );
}
#[test]
fn long_poll_keeps_the_original_grace() {
    let w = scratch("long-poll");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    fail(&a);
    let mut e = reader(&w, &a, &"a".repeat(64), "");
    let clock = a.clock.clone();
    e.monotonic = Box::new(move || clock.now());
    e.tick().unwrap();
    fs::create_dir(w.store.state_dir.join("once-words.json")).unwrap();
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    a.clock.turn(130.);
    e.tick().unwrap();
    assert_eq!(sent(&a), 0);
    a.clock.turn(601.);
    e.tick().unwrap();
    assert_eq!(sent(&a), 1);
}
#[test]
fn replacement_after_a_spent_refusal_gets_its_own_attempt() {
    let w = scratch("new-draft");
    let a = Side::at(&w.store.state_dir.join("a"), BASE);
    let thread = fail(&a);
    let mut e = reader(&w, &a, &"a".repeat(64), "");
    let clock = a.clock.clone();
    e.monotonic = Box::new(move || clock.now());
    e.tick().unwrap();
    let id = w.record(thread);
    draft(&w, &id, "Original");
    let path = w.store.state_dir.join("once-words.json");
    let mut handle = None;
    e.log_sink = Box::new(move |_, event, _| {
        if event == "queue_submission_started" {
            if !path.exists() {
                fs::write(&path, "{}").unwrap();
            }
            handle.get_or_insert_with(|| {
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path)
                    .unwrap()
            });
        }
    });
    a.sim.outcome.store(world::QUEUED, Ordering::SeqCst);
    a.clock.turn(130.);
    e.tick().unwrap();
    assert_eq!(sent(&a), 0);
    e.log_sink = Box::new(|_, _, _| {});
    draft(&w, &id, "Replacement");
    a.clock.turn(300.);
    e.tick().unwrap();
    assert_eq!(sent(&a), 1);
    assert!(message(&a).contains("Replacement"));
    assert!(!message(&a).contains("Original"));
}
