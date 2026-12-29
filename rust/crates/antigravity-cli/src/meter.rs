use super::*;
use antigravity_io::{
    data::steps::{Conversation as Steps, Limit},
    meter::{Reading, live},
};
use app_antigravity::{
    errors::Pool,
    quota::{self, ResetEvidence},
};
use std::time::Duration;

impl Cli<'_> {
    fn limits(&self, pool: Pool) -> (Vec<Limit>, bool) {
        let mut result = Vec::new();
        let mut whole = true;
        for home in [&self.desktop, &self.home] {
            let Ok((rows, all)) = summaries(home).and_then(|s| s.all().map_err(told)) else {
                whole = false;
                continue;
            };
            whole &= all;
            for s in rows {
                let (path, _) = paths(home, &s.id);
                if !db_safe(&path) {
                    whole = false;
                    continue;
                }
                if present(&path) == store::HistoryFile::Missing
                    && home.root().join("conversations").is_dir()
                {
                    if home.root() == self.home.root() {
                        whole = false
                    }
                    continue;
                }
                match Steps::open(home, &s.id).and_then(|db| db.limits()) {
                    Ok(found) => result.extend(found.into_iter().filter(|l| l.pool == pool)),
                    Err(_) => whole = false,
                }
            }
        }
        (result, whole)
    }
    pub(crate) fn allows(&self, pool: Pool, reading: &Reading, at: Time) -> bool {
        let (limits, whole) = self.limits(pool);
        let now = self.clock.wall();
        let fresh = limits
            .iter()
            .all(|l| l.ended_at.is_some_and(|t| t <= at.seconds()) && l.reset_at <= now);
        whole
            && fresh
            && !limits.is_empty()
            && quota::complete_pool(reading.pools(), pool)
            && gate::quota_allows(
                now,
                Some(now - at.seconds()),
                Some(reading.pools()),
                pool,
                Some(gate::credits_safe(None, self.version)),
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
        let reading = self.program.ask(at, Duration::from_secs(30));
        let live = live(reading.pools().get(pool).ok_or(no("no_pool"))?, at);
        let (limits, whole) = self.limits(pool);
        let times: Vec<_> = limits.iter().map(|l| l.ended_at).collect();
        let resets: Vec<_> = limits.iter().map(|l| (l.stopped_at, l.reset_at)).collect();
        let reset = match quota::newest_reset(&resets) {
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
            last_stop: if whole {
                Found::whole(items)
            } else {
                Found::partial(items, "unknown_stops")
            },
            paid: Answer::of(None, "setting_unknown"),
        })
    }
}
