//! The reentrant turn and the waits that temporarily give it up.

use std::cell::RefCell;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::ThreadId;

/// The runtime's GIL: one thread at a time, and that thread again as often as it calls back in.
///
/// As CPython's, it is let go while its thread waits for something outside the runtime that another thread of the
/// runtime may be what it waits for: SQLite's busy wait on the advanced state and the state's own lock
/// ([`outside_the_gil`]; `sqlite3` lets the GIL go around every statement, and a `threading.RLock` acquire waits
/// without it). REVIEW-adv F1: held there, a claim of core's waited SQLite's whole busy time behind another thread's
/// state write, which then failed. Seat advgil (AUDIT-LEFT W2): also while car-adv's own I/O helpers wait on Codex, a
/// pipe, a child or the network (the app-server session's reads and writes, a courier request, `communicate`, the
/// local API's close), as CPython's socket and pipe reads and `subprocess` waits let it go - a second capability's
/// hook no longer waits out the first one's request.
#[derive(Clone, Default)]
pub struct Gil(Arc<Owner>);

#[derive(Default)]
struct Owner {
    owner: Mutex<(Option<ThreadId>, usize)>,
    free: Condvar,
}

thread_local! {
    /// Every Gil this thread holds, in the order it took them (one entry per Gil, however often it re-entered).
    static HELD: RefCell<Vec<Arc<Owner>>> = const { RefCell::new(Vec::new()) };
}

struct Leave<'a>(&'a Arc<Owner>);

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        let mut owner = self.0.owner.lock().unwrap_or_else(PoisonError::into_inner);
        owner.1 -= 1;
        if owner.1 == 0 {
            owner.0 = None;
            HELD.with(|held| held.borrow_mut().retain(|each| !Arc::ptr_eq(each, self.0)));
            self.0.free.notify_all();
        }
    }
}

impl Gil {
    pub fn enter<R>(&self, body: impl FnOnce() -> R) -> R {
        let me = std::thread::current().id();
        {
            let mut owner = self.0.owner.lock().unwrap_or_else(PoisonError::into_inner);
            if owner.0 != Some(me) {
                while owner.0.is_some() {
                    owner = self
                        .0
                        .free
                        .wait(owner)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                owner.0 = Some(me);
                HELD.with(|held| held.borrow_mut().push(self.0.clone()));
            }
            owner.1 += 1;
        }
        let _leave = Leave(&self.0);
        body()
    }
}

impl Owner {
    /// Let go of the lock however often this thread entered it: the count it held.
    fn suspend(&self) -> usize {
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        let count = owner.1;
        owner.0 = None;
        owner.1 = 0;
        self.free.notify_all();
        count
    }

    /// Take the lock again with the count `suspend` gave.
    fn resume(&self, count: usize) {
        let me = std::thread::current().id();
        let mut owner = self.owner.lock().unwrap_or_else(PoisonError::into_inner);
        while owner.0.is_some() {
            owner = self
                .free
                .wait(owner)
                .unwrap_or_else(PoisonError::into_inner);
        }
        owner.0 = Some(me);
        owner.1 = count;
    }
}

/// Takes every Gil this thread let go of again, in the order it first took them - also when `wait` panics - and
/// gives HELD its list back.
struct Again(Vec<(Arc<Owner>, usize)>);

impl Drop for Again {
    fn drop(&mut self) {
        let mut taken = Vec::with_capacity(self.0.len());
        for (gil, count) in self.0.drain(..) {
            gil.resume(count);
            taken.push(gil);
        }
        HELD.with(|held| *held.borrow_mut() = taken);
    }
}

/// `wait()` with every Gil this thread holds let go of, and taken again after - as CPython runs `sqlite3_step`, a
/// lock's acquire and a blocking read or child wait with the GIL released. A thread that holds none just waits, and so
/// does a wait inside another one (HELD is empty while a wait runs: a helper that waits may call another that does).
/// `wait` must not enter a runtime.
pub fn outside_the_gil<R>(wait: impl FnOnce() -> R) -> R {
    let held: Vec<Arc<Owner>> = HELD.with(|held| std::mem::take(&mut *held.borrow_mut()));
    let mut again = Again(Vec::with_capacity(held.len()));
    for gil in held {
        let count = gil.suspend();
        again.0.push((gil, count));
    }
    let answer = wait();
    drop(again);
    answer
}
