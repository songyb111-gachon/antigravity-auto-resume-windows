use super::*;
use antigravity_io::{
    data::steps::{Conversation as Steps, Limit},
    meter::Reading,
};
use app_antigravity::{
    errors::Pool,
    quota::{self, Bucket, ResetEvidence},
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
// The windows' translation is antigravity-io's (src/meter.rs).
fn live(reading: &quota::Reading, read_at: Time) -> Answer<Live> {
    // Also where it was impossible: the part then keeps no bucket of it.
    if reading.buckets.iter().all(|bucket| bucket.disabled) {
        return Answer::Unknown(app_contract::error::Reason::new(reading.reason.as_str()));
    }
    let window = |bucket: &Bucket| Window {
        used_percent: Answer::of(None, "remaining_only"),
        length: Answer::of(bucket.window.map(quota::Window::length), "unnamed_window"),
        id: Answer::of(
            bucket
                .window
                .and_then(|window| WindowId::read(window.as_str())),
            "no_word_for_it",
        ),
        remaining: match (bucket.remaining, bucket.fraction) {
            (Some(left), true) => Answer::of(Remaining::share(left), "fraction_out_of_range"),
            (Some(left), false) => Answer::of(Remaining::amount(left), "not_an_amount"),
            (None, _) => Answer::of(None, "not_said"),
        },
        reset: Answer::of(
            bucket.reset_at.and_then(Time::new).map(Reset::At),
            "not_said",
        ),
    };
    Answer::Known(Live {
        windows: reading
            .buckets
            .iter()
            .filter(|bucket| !bucket.disabled)
            .map(window)
            .collect(),
        // `agy` has no word for it but `disabled`, which takes the bucket away.
        blocked: Answer::Known(None),
        read_at,
    })
}
