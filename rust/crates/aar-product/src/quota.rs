//! The program that says what is left, looked for again while there is none (`quota.QuotaReader._take`).
use antigravity_cli::{Glance, Program, QuotaReader};
use antigravity_io::{clock::SystemClock, meter::Reading};
use app_antigravity::{quota::QuotaReason, readiness::READING_SECONDS};
use app_contract::ids::Time;
use std::{
    cell::{Cell, OnceCell, RefCell},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Finds the approved `agy`, or that there is none now.
pub type Finder = Arc<dyn Fn() -> Option<Arc<Program>> + Send + Sync>;

/// A person can install `agy`, or an update can bring it back, while the watcher runs.
pub(crate) struct Quota {
    find: Finder,
    /// A folder of `PATH` can be on a drive that takes its time, so no look waits for it.
    looking: RefCell<Option<JoinHandle<Option<Arc<Program>>>>>,
    looked: Cell<Option<Instant>>,
    again: Duration,
    reader: OnceCell<QuotaReader<'static>>,
}

impl Quota {
    pub fn new(find: Finder) -> Self {
        Self {
            find,
            looking: RefCell::default(),
            looked: Cell::default(),
            again: Duration::from_secs_f64(READING_SECONDS),
            reader: OnceCell::new(),
        }
    }

    pub fn newest(&self) -> Option<Glance> {
        self.reader.get().map(QuotaReader::newest)
    }

    pub fn read(&self, now: Time, since: Option<Time>) -> Reading {
        match self.reader() {
            Ok(reader) => reader.read_since(since).fresh(now, since).0,
            Err(why) => Reading::missing(why, now),
        }
    }

    fn reader(&self) -> Result<&QuotaReader<'static>, QuotaReason> {
        if let Some(reader) = self.reader.get() {
            return Ok(reader);
        }
        let mut looking = self.looking.borrow_mut();
        if let Some(done) = looking.take_if(|look| look.is_finished()) {
            self.looked.set(Some(Instant::now()));
            if let Ok(Some(program)) = done.join() {
                return Ok(self
                    .reader
                    .get_or_init(|| QuotaReader::new(program, &SystemClock)));
            }
        }
        let due = || {
            self.looked
                .get()
                .is_none_or(|at| at.elapsed() >= self.again)
        };
        if looking.is_none() && due() {
            let find = self.find.clone();
            let name = thread::Builder::new().name("agy-path".into());
            *looking = name.spawn(move || find()).ok();
        }
        Err(match *looking {
            Some(_) => QuotaReason::AgyReadingPending,
            None => QuotaReason::AgyMissing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn an_agy_installed_later_is_found_without_a_restart() {
        let scratch = crate::fixture::Scratch::new("agy-later");
        let root = scratch.0.clone();
        let file = root.join("agy.exe");
        std::fs::write(&file, b"fixture").unwrap();
        let there = Arc::new(AtomicBool::new(false));
        let looks = Arc::new(AtomicUsize::new(0));
        let (seen, asked) = (there.clone(), looks.clone());
        let mut quota = Quota::new(Arc::new(move || {
            asked.fetch_add(1, Ordering::SeqCst);
            // Trusted when it is found and never again: no command is started.
            let once = AtomicBool::new(true);
            let trust = move |_: &_, _: &_| once.swap(false, Ordering::SeqCst);
            seen.load(Ordering::SeqCst)
                .then(|| Program::named(&file, &root, &root, trust).map(Arc::new))?
        }));
        let settled = |quota: &Quota| {
            let begun = Instant::now();
            loop {
                match quota.reader().err() {
                    Some(QuotaReason::AgyReadingPending) => {
                        assert!(begun.elapsed() < Duration::from_secs(20));
                        thread::sleep(Duration::from_millis(2));
                    }
                    other => return other,
                }
            }
        };
        assert!(quota.newest().is_none());
        assert_eq!(settled(&quota), Some(QuotaReason::AgyMissing));
        there.store(true, Ordering::SeqCst);
        // Not at every look.
        assert_eq!(settled(&quota), Some(QuotaReason::AgyMissing));
        assert_eq!(looks.load(Ordering::SeqCst), 1);
        quota.again = Duration::ZERO;
        assert_eq!(settled(&quota), None);
        assert!(quota.newest().is_some());
        assert_eq!(looks.load(Ordering::SeqCst), 2);
        assert_eq!(settled(&quota), None);
        assert_eq!(looks.load(Ordering::SeqCst), 2, "found once and for all");
    }
}
