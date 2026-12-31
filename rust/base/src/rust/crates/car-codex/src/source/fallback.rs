//! Only after a sustained break in this kind, for this reader's own home.
use super::*;
use crate::documented::{self, After, Scope};

/// Borrow the inputs. A healthy read never builds a scope or lists sessions.
pub(super) enum About<'a> {
    DatabaseOnly,
    Detection,
    Thread(&'a str),
    Chain(&'a [String]),
    After(&'a [String], Option<&'a str>, &'a Value),
}

impl About<'_> {
    fn scope(self) -> Option<Scope> {
        let mut scope = Scope::default();
        let id = match self {
            Self::DatabaseOnly | Self::Detection => return None,
            Self::Thread(id) => id,
            Self::Chain([id]) => id.as_str(),
            Self::After([id], Some(turn), ordinal) if is_uuid(turn) => {
                let n = whole(ordinal)?;
                if !(0..SPAN).contains(&n) {
                    return None;
                }
                scope.after = Some(After {
                    turn_id: turn.to_owned(),
                    ordinal: i64::try_from(n).ok()?,
                });
                id.as_str()
            }
            // Split chains and ordinals without a known turn are unmeasured.
            _ => return None,
        };
        if !is_uuid(id) {
            return None;
        }
        scope.threads.push(id.to_owned());
        Some(scope)
    }
}

#[derive(Default, Clone, Copy)]
struct Break {
    since: f64,
    missing: bool,
    looks: u8,
    last_look: u64,
    active: bool,
    next_tick: f64,
    next_watch: f64,
    deferred: bool,
}

#[derive(Default)]
pub(super) struct Memory {
    pub(super) look: Mutex<look::Look>,
    budget: Mutex<Budget>,
    pub(super) records: Mutex<survey::Records>,
    cycle: std::sync::atomic::AtomicU64,
    breaks: Evidence,
}

type Evidence = Arc<Mutex<[Break; DB_KINDS.len()]>>;

/// Kept by the watcher factory, never by a global. No reader, answer,
/// activation or backend crosses the engine boundary.
#[derive(Default)]
pub struct BreakHistory(indexmap::IndexMap<String, Evidence>);

impl LocalSource {
    pub fn with_break_history(mut self, history: &mut BreakHistory) -> Self {
        let Some(memory) = self.fallback.as_mut().and_then(Arc::get_mut) else {
            return self;
        };
        if let Some(prior) = history.0.shift_remove(&self.home) {
            let old = prior.lock().unwrap_or_else(|p| p.into_inner());
            let mut held = memory.breaks();
            for (dest, b) in held.iter_mut().zip(old.iter()) {
                *dest = Break {
                    since: b.since,
                    looks: b.looks,
                    missing: b.missing,
                    ..Break::default()
                };
            }
        }
        if history.0.len() >= 64 {
            history.0.shift_remove_index(0);
        }
        history.0.insert(self.home.clone(), memory.breaks.clone());
        self
    }
}

/// One allowance after another: a full look has one for each of its parts, and the last look before a send has its own.
#[derive(Default)]
struct Budget {
    start: Option<(f64, std::time::Instant)>,
    watch: bool,
    /// Whose list began this allowance. Only that conversation has had the whole of it.
    first: Option<String>,
    last: Option<String>,
    /// The conversation asked about before `last`.
    prior: Option<String>,
    /// `last` was cut short though it never had a whole allowance: the next look begins with it.
    cut: bool,
    part: usize,
    resume: [Option<String>; PARTS],
}

/// What was sent, what is due, and what the edition adds.
const PARTS: usize = 3;

impl Budget {
    fn spent(&mut self, source: &LocalSource) -> bool {
        let Some((began, until)) = self.start else {
            return false;
        };
        if std::time::Instant::now() < until
            && (0.0..documented::BUDGET.as_secs_f64()).contains(&(source.read_clock() - began))
        {
            return false;
        }
        if !self.watch {
            self.resume[self.part] = if self.cut { &self.prior } else { &self.last }.clone();
        }
        true
    }

    fn renew(&mut self) {
        self.start = None;
        self.first = None;
        self.cut = false;
    }

    fn asks(&mut self, thread: &str) {
        self.first.get_or_insert_with(|| thread.to_owned());
        if self.last.as_deref() != Some(thread) {
            self.prior = self.last.replace(thread.to_owned());
        }
    }
}

impl Memory {
    fn breaks(&self) -> std::sync::MutexGuard<'_, [Break; DB_KINDS.len()]> {
        self.breaks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl LocalSource {
    #[cfg(feature = "soak-probe")]
    pub fn with_read_clock(
        mut self,
        clock: Arc<dyn Fn() -> f64 + Send + Sync>,
        lag_ms: u64,
    ) -> Self {
        self.clock = Some(clock);
        self.lag_ms = Some(lag_ms);
        self
    }

    pub(super) fn read_clock(&self) -> f64 {
        #[cfg(any(test, feature = "soak-probe"))]
        if let Some(clock) = &self.clock {
            return clock();
        }
        rollout::monotonic()
    }

    pub(super) fn reset_break(&self, slot: usize) {
        // Reading a rollout witness under the look lock consults state.
        // State never switches, so it needs neither lock here.
        if DB_KINDS[slot].name == "state" {
            return;
        }
        if let Some(memory) = &self.fallback {
            let mut held = memory.breaks();
            if held[slot].active {
                memory
                    .look
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .repaired(slot);
                // A repaired home resumes the store's ordinary ordering.
                // Keep any deadline already started for this tick.
                if !held.iter().enumerate().any(|(i, b)| i != slot && b.active) {
                    let mut budget = memory.budget.lock().unwrap_or_else(|p| p.into_inner());
                    budget.resume = Default::default();
                    budget.last = None;
                    budget.prior = None;
                }
            }
            held[slot] = Break::default();
        }
    }

    pub fn history_fallback(&self) -> bool {
        self.using_documented("history")
    }

    pub(super) fn using_documented(&self, kind: &str) -> bool {
        self.fallback.as_ref().is_some_and(|memory| {
            documented::on()
                && DB_KINDS
                    .iter()
                    .zip(memory.breaks().iter())
                    .any(|(spec, b)| spec.name == kind && b.active)
        })
    }

    pub(super) fn alternative(
        &self,
        slot: usize,
        about: About<'_>,
        missing: bool,
    ) -> Option<Result<look::Snapshot>> {
        let by = self.documented.as_ref()?;
        let memory = self.fallback.as_ref()?;
        if !documented::on()
            || DB_KINDS[slot].name == "state"
            || matches!(about, About::DatabaseOnly)
        {
            return None;
        }
        let spec = crate::paths::kind(DB_KINDS[slot].name)?;
        if missing {
            let occupied = match spec.name {
                "history" => true, // open_checked already checked for HistoryNotYet
                _ => self.no_conversation() == Ok(false),
            };
            if !occupied {
                self.reset_break(slot);
                return None;
            }
        }
        let now = self.read_clock();
        {
            let mut held = memory.breaks();
            let broken = &mut held[slot];
            if broken.looks == 0 || now < broken.since || broken.missing != missing {
                *broken = Break {
                    since: now,
                    missing,
                    ..Break::default()
                };
            }
            let cycle = memory.cycle.load(std::sync::atomic::Ordering::Relaxed);
            if cycle == 0 || broken.last_look != cycle {
                broken.looks = broken.looks.saturating_add(1);
                broken.last_look = cycle;
            }
            if broken.looks < 3 || now - broken.since < 60.0 {
                return None;
            }
            if !broken.active {
                broken.active = true;
                broken.next_tick = now + 60.;
                broken.next_watch = now + 5.;
            }
            if broken.deferred {
                return None;
            }
        }
        let tables = |scope: &Scope| {
            let now = std::time::Instant::now();
            let mut until = now + documented::BUDGET;
            let timed = memory.cycle.load(std::sync::atomic::Ordering::Relaxed) > 0;
            if timed {
                let mut budget = memory.budget.lock().map_err(|_| Error::unavailable())?;
                if budget.spent(self) {
                    return Err(Error::Adapter("deferred"));
                }
                until = budget
                    .start
                    .get_or_insert_with(|| (self.read_clock(), until))
                    .1;
                budget.asks(&scope.threads[0]);
            }
            let result = by.tables_until(spec, scope, until);
            if timed {
                let mut budget = memory.budget.lock().map_err(|_| Error::unavailable())?;
                if budget.spent(self) {
                    if budget.first.as_deref() == Some(scope.threads[0].as_str()) {
                        return Err(Error::unavailable());
                    }
                    // It had only what the others left: no reason to put it off, and it comes first next time.
                    budget.cut = true;
                    budget.spent(self);
                    return Err(Error::Adapter("deferred"));
                }
            }
            let db = result.map_err(|error| match error {
                Error::Adapter("page_budget") => error,
                _ => Error::unavailable(),
            })?;
            // Even a count over the remaining columns can succeed on a partial table.
            if !Self::schema_ok(&db, spec).unwrap_or(false) {
                return Err(Error::unavailable());
            }
            Ok(db)
        };
        let mut scope = about.scope()?;
        let id = &scope.threads[0];
        // This snapshot also serves marker_presence and marker_rows. A resend
        // can check a finished record absent from this look's anchors. Correlation
        // must see duplicates and messages in older turns, including a marker
        // that did not start its turn. No outstanding failure bounds those queries.
        let after = scope.after.clone();
        if spec.name == "history" {
            let mut records = memory.records.lock().ok()?;
            if !records.allowed(id) {
                return Some(Err(Error::unavailable()));
            }
            if records.contains(id) {
                scope.after = None;
            }
        }
        let load = || {
            let walk = if spec.name == "history" {
                projections::begin(self, id)
            } else {
                None
            };
            let db = tables(&scope)?;
            if spec.name == "history" {
                memory
                    .records
                    .lock()
                    .map_err(|_| Error::unavailable())?
                    .place(&db, id)
                    .map_err(|_| Error::unavailable())?;
            }
            Ok(look::Observed { db, walk })
        };
        Some((|| {
            let snapshot = if scope.after.is_none()
                && memory.cycle.load(std::sync::atomic::Ordering::Relaxed) > 0
            {
                memory
                    .look
                    .lock()
                    .map_err(|_| Error::unavailable())?
                    .read(slot, id, now, load)?
            } else {
                Arc::new(Mutex::new(load()?))
            };
            if let Some(after) = &after {
                let observed = snapshot.lock().map_err(|_| Error::unavailable())?;
                let db = &observed.db;
                documented::require(db, documented::Need::After(after))?;
                let anchor = sql::query(
                    db,
                    "SELECT rollout_ordinal FROM thread_turns WHERE thread_id=? AND turn_id=?",
                    &[Param::Text(&scope.threads[0]), Param::Text(&after.turn_id)],
                )
                .map_err(|_| Error::unavailable())?;
                if !matches!(anchor.as_slice(),[row] if row.at(0)==&Cell::Int(after.ordinal)) {
                    return Err(Error::unavailable());
                }
            }
            Ok(snapshot)
        })())
    }
}

impl LocalSource {
    /// Start an engine tick or a between-tick queue watch. Only the second
    /// path is paced. Each SQL call still tries the file first, even mid-minute.
    pub fn begin_documented_look(&self, watch: bool) -> bool {
        let Some(memory) = self.fallback.as_ref().filter(|_| documented::on()) else {
            return true;
        };
        {
            let mut b = memory.budget.lock().unwrap_or_else(|p| p.into_inner());
            b.renew();
            b.last = None;
            b.prior = None;
            b.watch = watch;
            b.part = 0;
        }
        memory
            .look
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin();
        memory
            .records
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin(watch);
        memory
            .cycle
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut held = memory.breaks();
        if !held.iter().any(|b| b.active) {
            return true;
        }
        let now = self.read_clock();
        if watch && held.iter().any(|b| b.active && b.next_watch > now) {
            return false;
        }
        // A look that needs both kinds must never catch alternating deadlines.
        let defer_tick = held.iter().any(|b| b.active && now < b.next_tick);
        for b in held.iter_mut().filter(|b| b.active) {
            b.deferred = !watch && defer_tick;
            if !b.deferred {
                if !watch {
                    b.next_tick = now + 60.;
                }
                b.next_watch = now + 5.;
            }
        }
        true
    }

    /// The last look before a send has an allowance of its own: the look that found the send due has spent the tick's.
    pub fn begin_last_look(&self) {
        if let Some(memory) = &self.fallback {
            let mut budget = memory.budget.lock().unwrap_or_else(|p| p.into_inner());
            budget.renew();
        }
    }

    /// The next part of a full look begins, with an allowance and an order of its own: the conversations of one part
    /// never use up what another part needs.
    pub fn begin_next_part(&self) {
        if let Some(memory) = &self.fallback {
            let mut budget = memory.budget.lock().unwrap_or_else(|p| p.into_inner());
            budget.renew();
            budget.last = None;
            budget.prior = None;
            budget.part = (budget.part + 1).min(PARTS - 1);
        }
    }

    /// Cursor and stop signal for this home. A watch has a separate rotation.
    pub fn documented_service(&self) -> (Option<String>, bool) {
        let Some(memory) = self.fallback.as_ref().filter(|_| documented::on()) else {
            return (None, false);
        };
        let mut budget = memory.budget.lock().unwrap_or_else(|p| p.into_inner());
        let spent = budget.spent(self);
        (
            if budget.watch {
                None
            } else {
                budget.resume[budget.part].clone()
            },
            spent,
        )
    }

    /// Only the watch may turn a deferred full look into a five-second
    /// check. A healthy history still gets its ordinary detection pass.
    pub fn deferred_watch(&self) -> Option<bool> {
        let memory = self.fallback.as_ref().filter(|_| documented::on())?;
        if !memory.breaks().iter().any(|b| b.active && b.deferred) {
            return None;
        }
        let history = self.history_fallback();
        let due = self.begin_documented_look(true);
        history.then_some(due)
    }

    /// Seconds to a full look (if any) and to a watch pass (only when needed).
    /// No extra wake while the files read. The watcher takes the earliest home.
    pub fn documented_wait(&self) -> Option<(Option<f64>, f64)> {
        let memory = self.fallback.as_ref().filter(|_| documented::on())?;
        let held = memory.breaks();
        let active = DB_KINDS.iter().zip(held.iter()).filter(|(_, b)| b.active);
        let watch = active.clone().map(|(_, b)| b.next_watch).reduce(f64::max)?;
        let now = self.read_clock();
        let tick = if active.clone().any(|(kind, _)| kind.name == "history") {
            active
                .map(|(_, b)| (b.next_tick - now).max(0.))
                .reduce(f64::max)
        } else {
            None
        };
        Some((tick, (watch - now).max(0.)))
    }
}
