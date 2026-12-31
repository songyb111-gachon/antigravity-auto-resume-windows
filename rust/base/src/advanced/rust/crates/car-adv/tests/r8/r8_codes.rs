use super::*;
use crate::runtime::outside_the_gil;
use car_policy::plug::Guarded;
use std::sync::mpsc::channel;

#[test]
fn recursion_and_a_cell_taken_by_a_surface_raise_the_same_class() {
    let home = Home::new("recursion");
    home.plain().runtime().enter(|runtime| {
        let def = runtime.registry.get(ID).unwrap();
        let ask = || runtime.call(def, |_| Ok(()));
        runtime
            .call(def, |_| {
                assert_eq!(ask().unwrap_err().class, "RecursionError");
                Ok(())
            })
            .unwrap();
        let cell = runtime.code(ID).unwrap();
        let held = cell.try_borrow_mut().unwrap();
        assert_eq!(ask().unwrap_err().class, "RecursionError");
        drop(held);
        ask().unwrap();
    });
}

#[test]
fn another_caller_waits_outside_the_turn_and_a_third_code_runs() {
    let home = Home::new("wait");
    let plug = home.plain();
    let shared = plug.runtime();
    let (busy, first) = channel();
    let (trying, second) = channel();
    let (release, resume) = channel();
    let (finished, done) = channel();
    let limit = Duration::from_secs(5);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            shared.enter(|r| {
                r.call(r.registry.get(ID).unwrap(), |_| {
                    outside_the_gil(|| {
                        busy.send(()).unwrap();
                        resume.recv_timeout(limit).unwrap();
                    });
                    Ok(())
                })
                .unwrap()
            })
        });
        first.recv_timeout(limit).unwrap();
        scope.spawn(move || {
            shared.enter(|r| {
                trying.send(()).unwrap();
                let answer = r.call(r.registry.get(ID).unwrap(), |_| Ok(42));
                finished.send(answer).unwrap();
            })
        });
        second.recv_timeout(limit).unwrap();
        // This entry is possible only once the second caller has yielded its turn.
        shared
            .enter(|r| r.call(r.registry.get("compact_continue").unwrap(), |_| Ok(())))
            .unwrap();
        assert!(done.try_recv().is_err());
        release.send(()).unwrap();
        assert_eq!(done.recv_timeout(limit).unwrap().unwrap(), 42);
    });
}

struct Once(bool);
impl Code for Once {
    fn tend(&mut self, _: &dyn View) -> Option<Spoke> {
        assert!(std::mem::replace(&mut self.0, true), "first call");
        Some(Ok(Said::Defer))
    }
    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

#[test]
fn a_panicking_hook_is_counted_once_and_the_same_slot_is_usable_again() {
    let home = Home::new("panic");
    let plug = home.plug(Arc::new(|d, _| {
        if d.id == ID {
            Some(Box::new(Once(false)))
        } else {
            Some(Box::new(Empty))
        }
    }));
    let shared = plug.runtime().clone();
    let guarded = Guarded::new(Box::new(plug));
    let _ = guarded.tick(&NoView);
    assert_eq!(guarded.failures(), 1);
    shared.enter(|r| {
        assert!(r.calling.borrow().is_empty());
        r.call(r.registry.get(ID).unwrap(), |code| {
            assert!(code.as_any().unwrap().downcast_mut::<Once>().unwrap().0);
            code.tend(&NoView).unwrap().map(|_| ())
        })
        .unwrap()
    });
    let _ = guarded.tick(&NoView);
    assert_eq!(guarded.failures(), 1);
}

#[test]
fn kept_allows_nested_reads_and_recovers_after_a_writer_panics() {
    let value = crate::kept::Kept::new(7);
    let first = value.borrow();
    assert_eq!(*first, value.get());
    drop(first);
    std::thread::scope(|scope| {
        let writer = scope.spawn(|| {
            let mut held = value.borrow_mut();
            *held = 11;
            panic!("leave while writing");
        });
        assert!(writer.join().is_err());
    });
    assert_eq!(value.get(), 11);
    value.set(13);
    assert_eq!(value.get(), 13);
}

#[test]
#[should_panic(expected = "already borrowed")]
fn a_conflicting_writer_cannot_wait_for_a_suspended_reader() {
    let value = crate::kept::Kept::new(7);
    let _held = value.borrow();
    value.set(11);
}

#[test]
#[should_panic(expected = "already mutably borrowed")]
fn a_conflicting_reader_cannot_wait_for_a_suspended_writer() {
    let value = crate::kept::Kept::new(7);
    let _held = value.borrow_mut();
    value.get();
}

#[test]
fn a_panicking_owner_wakes_every_waiter() {
    let home = Home::new("wake-after-panic");
    let plug = home.plain();
    let shared = plug.runtime();
    let (busy, first) = channel();
    let (trying, attempts) = channel();
    let (release, resume) = channel();
    let (finished, done) = channel();
    let limit = Duration::from_secs(5);
    std::thread::scope(|scope| {
        let owner = scope.spawn(move || {
            shared.enter(|r| {
                r.call::<()>(r.registry.get(ID).unwrap(), |_| {
                    outside_the_gil(|| {
                        busy.send(()).unwrap();
                        resume.recv_timeout(limit).unwrap();
                    });
                    panic!("unwind past the waiting callers");
                })
            })
        });
        first.recv_timeout(limit).unwrap();
        for _ in 0..2 {
            let trying = trying.clone();
            let finished = finished.clone();
            scope.spawn(move || {
                shared.enter(|r| {
                    trying.send(()).unwrap();
                    let answer = r.call(r.registry.get(ID).unwrap(), |_| Ok(42));
                    finished.send(answer).unwrap();
                })
            });
            attempts.recv_timeout(limit).unwrap();
        }
        // Both have given up the turn. The owner resumes only after this entry.
        shared.enter(|_| release.send(()).unwrap());
        assert!(owner.join().is_err());
        for _ in 0..2 {
            assert_eq!(done.recv_timeout(limit).unwrap().unwrap(), 42);
        }
        shared.enter(|r| assert!(r.calling.borrow().is_empty()));
    });
}
