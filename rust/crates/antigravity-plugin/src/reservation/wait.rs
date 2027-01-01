use super::*;
use files::Fault;

// All probes on one side of BEGIN IMMEDIATE share one clock.
pub(super) struct Budget {
    start: Instant,
    limit: Duration,
}

impl Budget {
    pub(super) fn new(start: Instant, limit: Duration) -> Self {
        Self { start, limit }
    }

    pub(super) fn left(&self) -> Option<Duration> {
        self.limit
            .checked_sub(self.start.elapsed())
            .filter(|d| !d.is_zero())
    }

    fn retry<T>(&self, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
        loop {
            self.left()?;
            if let Some(answer) = probe() {
                self.left()?;
                return Some(answer);
            }
            thread::sleep(self.left()?.min(Duration::from_millis(20)));
        }
    }

    pub(super) fn open<T>(&self, mut probe: impl FnMut() -> Result<T, Fault>) -> Option<T> {
        self.retry(|| match probe() {
            Err(fault) if fault.may_pass() => None,
            answer => Some(answer),
        })?
        .ok()
    }

    pub(super) fn present(&self, path: &Path) -> Option<bool> {
        self.retry(|| files::is_there(path))
    }

    pub(super) fn journal(&self, mut present: impl FnMut() -> Option<bool>) -> Option<()> {
        self.retry(|| (present() == Some(false)).then_some(()))
    }
}

// Like car-store/reservations.rs, a standard launch must exclude an
// outstanding plug claim even if an older writer left the index stale.
pub(super) fn no_plug_owner(state: &Path, thread: &str, start: Instant) -> Option<bool> {
    let hold = Budget::new(start, HOLD);
    let folder = state.join(product_names::ADVANCED_DIR);
    if !hold.present(&folder)? {
        return Some(true);
    }
    hold.open(|| files::plain_folder(&folder, false))?;
    let file = folder.join(product_names::ADVANCED_DB);
    if !hold.present(&file)? {
        return Some(true);
    }
    let _pin = hold.open(|| files::pin_database(&file))?;
    let db = Connection::open_with_flags(
        car_machine::pyfile::extended(&file),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    db.busy_timeout(hold.left()?.min(Duration::from_secs(1)))
        .ok()?;
    db.execute_batch("PRAGMA trusted_schema=OFF").ok()?;
    db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM records WHERE thread_id=? AND
        (state IS NULL OR state NOT IN ('waiting','cancelled','finished')))",
        [thread],
        |r| r.get(0),
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_must_be_definitely_gone() {
        let mut answers = [Some(true), None, Some(false)].into_iter();
        let wait = Budget::new(Instant::now(), WAIT);
        assert_eq!(wait.journal(|| answers.next().unwrap()), Some(()));
        let short = Budget::new(Instant::now(), Duration::from_millis(40));
        assert_eq!(short.journal(|| None), None);
    }

    #[test]
    fn retry_only_transient_faults() {
        let wait = Budget::new(Instant::now(), WAIT);
        let mut answers = [Err(Fault::Busy), Err(Fault::Refused), Ok(1)].into_iter();
        assert_eq!(wait.open(|| answers.next().unwrap()), Some(1));
        let mut bad = [Err(Fault::NotPlain), Ok(1)].into_iter();
        assert_eq!(wait.open(|| bad.next().unwrap()), None);
    }
}
