use super::*;
use antigravity_io::{
    data::steps::{Conversation as Steps, Limit, Stops},
    files::Fault,
    meter::{Reading, live},
};
use app_antigravity::{
    errors::Pool,
    quota::{self, ResetEvidence},
};

struct Limits {
    stops: Vec<Limit>,
    desktop_unread: bool,
    cli_unread: bool,
}
impl Limits {
    fn reset(&self) -> ResetEvidence {
        let resets: Vec<_> = self
            .stops
            .iter()
            .map(|l| (l.stopped_at, l.reset_at))
            .collect();
        quota::newest_reset(&resets)
    }
    /// Whether a reading of `at` is from after every stop that says when it was. One that says nothing orders nothing
    /// (`usage._newest_stop`), and it must not hide a known one.
    fn read_after(&self, at: Time) -> bool {
        let mut known = self.stops.iter().filter_map(|l| l.ended_at);
        known.all(|stop| stop <= at.seconds())
    }
}

/// Both pools share the same bounded walk when no live reading will be taken.
pub fn inspect_limits(home: &Home, is_cli: bool, out: &mut Vec<Limit>) -> bool {
    let mut found = Vec::new();
    let mut unread = scan_store(home, is_cli, &mut found);
    for one in found {
        match one.hidden {
            None => out.extend(one.limits),
            Some(_) => unread = true,
        }
    }
    unread
}

/// What each conversation of a store says of used-up limits, and whether one of them could not be read.
fn scan_store(home: &Home, is_cli: bool, out: &mut Vec<Stops>) -> bool {
    if !db_safe(&home.root().join("conversation_summaries.db")) {
        return true;
    }
    let db = match Summaries::open(home) {
        Ok(db) => db,
        // Desktop summaries missing simply means the desktop store has no stops yet (`history.py:218`).
        Err(Fault::NotFound) if !is_cli => return false,
        Err(_) => return true,
    };
    let Ok((rows, all)) = db.all() else {
        return true;
    };
    let mut unread = !all;
    for s in rows {
        match s.row.as_deref() {
            None => {
                unread = true;
                continue;
            }
            Some(row) if is_cli && !listing::is_shown_for_cli(row, true) => continue,
            Some(_) => {}
        }
        let (path, _) = paths(home, &s.id);
        if !db_safe(&path) {
            unread = true;
            continue;
        }
        // A listed conversation with no steps file yet has no stops (`history.py:325`).
        if present(&path) == store::HistoryFile::Missing {
            continue;
        }
        match Steps::open(home, &s.id).and_then(|db| db.stops()) {
            Ok(found) => out.push(found),
            Err(Fault::NotFound) => {}
            Err(_) => unread = true,
        }
    }
    unread
}

impl Cli<'_> {
    fn limits(&self, pool: Pool) -> Limits {
        let (mut desktop, mut cli) = (Vec::new(), Vec::new());
        let mut desktop_unread = scan_store(&self.desktop, false, &mut desktop);
        let mut cli_unread = scan_store(&self.home, true, &mut cli);
        let every = desktop.iter().chain(&cli);
        let stops: Vec<_> = every.filter_map(|one| one.of(pool).0).collect();
        // An error that nobody can read counts only while it may be a newer stop than all of these.
        let doubt = |store: &[Stops]| {
            store.iter().any(|one| {
                let (own, hidden) = one.of(pool);
                hidden.is_some_and(|errors| errors.may_be_newest(own, &stops))
            })
        };
        desktop_unread |= doubt(&desktop);
        cli_unread |= doubt(&cli);
        Limits {
            stops,
            desktop_unread,
            cli_unread,
        }
    }
    pub(crate) fn allows(&self, pool: Pool, reading: &Reading, at: Time) -> bool {
        let limits = self.limits(pool);
        let whole = !limits.cli_unread && !limits.desktop_unread;
        let now = self.clock.wall();
        // The newest stop says when the pool comes back, whichever conversation it is in (`usage._newest_reset`).
        let back = match limits.reset() {
            ResetEvidence::Agreed(reset) => reset <= now,
            ResetEvidence::Conflicting { latest_reset } => latest_reset <= now,
            ResetEvidence::NoStop | ResetEvidence::Unknown => false,
        };
        whole
            && back
            && limits.read_after(at)
            && quota::complete_pool(reading.pools(), pool)
            && gate::quota_allows(
                now,
                Some(now - at.seconds()),
                Some(reading.pools()),
                pool,
                Some(gate::credits_safe(None, self.program.version())),
                None,
            )
    }

    /// Quota check for an explicit sending pool (`CliBackend._quota_now(claim, pool=target_pool)`).
    /// Unlike the blocked pool, the sending pool may have no prior stops, and one still ahead of its reset is the live
    /// reading's to judge.
    pub(crate) fn allows_sending(
        &self,
        pool: Pool,
        minimum: u8,
        reading: &Reading,
        at: Time,
    ) -> bool {
        let limits = self.limits(pool);
        if limits.cli_unread || limits.desktop_unread {
            return false;
        }
        let now = self.clock.wall();
        limits.read_after(at)
            && quota::complete_pool(reading.pools(), pool)
            && reading
                .pools()
                .get(pool)
                .is_some_and(|r| app_antigravity::models::pool_room(r, minimum) == Some(true))
            && gate::quota_allows(
                now,
                Some(now - at.seconds()),
                Some(reading.pools()),
                pool,
                Some(gate::credits_safe(None, self.program.version())),
                None,
            )
    }
}
impl Meter for Cli<'_> {
    fn usage(&self, scope: &Scope, key: &QuotaKey) -> Read<Usage> {
        self.here(scope)?;
        if matches!(key.owner, Answer::Known(_)) {
            return Err(no("account_not_bound"));
        }
        let pool = pool_named(&key.pool).ok_or(no("unknown_pool"))?;
        let at = self.now()?;
        let (reading, at) = match self.quota {
            Some(reader) => reader.read(None).fresh(at, None),
            None => (self.program.ask(at, USAGE_LIMIT), at),
        };
        let live = live(reading.pools().get(pool).ok_or(no("no_pool"))?, at);
        let limits = self.limits(pool);
        let times: Vec<_> = limits.stops.iter().map(|l| l.ended_at).collect();
        let reset = match limits.reset() {
            ResetEvidence::NoStop => None,
            ResetEvidence::Agreed(t) => Some(Answer::of(Time::new(t).map(Reset::At), "no_time")),
            ResetEvidence::Conflicting { latest_reset: t } => {
                Some(Answer::of(Time::new(t).map(Reset::NotBefore), "no_time"))
            }
            ResetEvidence::Unknown => Some(Answer::of(None, "unknown_reset")),
        };
        let items = reset
            .map(|reset| LastStop {
                stopped_at: Answer::of(quota::newest_stop(&times).and_then(Time::new), "no_time"),
                reset,
            })
            .into_iter()
            .collect();
        Ok(Usage {
            quota: key.clone(),
            live,
            last_stop: if limits.cli_unread {
                Found::partial(items, "unknown_cli_stops")
            } else if limits.desktop_unread {
                Found::partial(items, "unknown_desktop_stops")
            } else {
                Found::whole(items)
            },
            // A run's own settings keep AI credits off (`CliBackend._settings`), which counts from the version that was seen to
            // obey them, and only with our own stops read (`CliBackend.usage`). The person's setting is not read.
            paid: Answer::of(
                (gate::credits_safe(None, self.program.version()) && !limits.cli_unread)
                    .then_some(PaidUse::Excluded),
                "setting_unknown",
            ),
        })
    }
}
