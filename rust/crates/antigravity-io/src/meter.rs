//! What is left, from two observations that stay two: what `agy` answered, as bytes the caller brings, and the newest stop
//! of each pool, from the conversations' own error steps. Nothing here starts `agy`.
use crate::data::{kept::Kept, steps::Limit};
use crate::files::Fault;
use crate::reader::Desktop;
use crate::reader::words::{pool_named, told, word};
use app_antigravity::quota::{
    self, Bucket, Pools, QuotaReason, ResetEvidence, newest_reset, newest_stop, parse_usage,
};
use app_contract::error::{Answer, FaultKind, Found, Read, ReadFault, Reason};
use app_contract::evidence::{LastStop, Live, QuotaKey, Remaining, Reset, Scope, Usage, Window};
use app_contract::ids::{Time, WindowId};
use app_contract::traits::Meter;

/// One answer of `agy`, and when it was asked for.
#[derive(Clone, Debug)]
pub struct Reading {
    pools: Pools,
    read_at: Time,
}
impl Reading {
    /// The output of `agy` for its usage. `read_at` is from before it was started: the answer may be younger than it is said
    /// to be, and never older. An output that makes no sense is a reading that says nothing.
    pub fn from_output(output: &[u8], read_at: Time) -> Self {
        Self {
            pools: parse_usage(output),
            read_at,
        }
    }
    /// `agy` gave none, for this reason.
    pub fn missing(why: QuotaReason, read_at: Time) -> Self {
        Self {
            pools: quota::unread(why),
            read_at,
        }
    }
    pub fn pools(&self) -> &Pools {
        &self.pools
    }
    /// Only what says that nothing is left; a pool with something left gives `why` instead. `None`: no pool is empty.
    pub fn used_up(&self, why: QuotaReason) -> Option<Self> {
        let mut left = self.clone();
        let mut any = false;
        let other = quota::unread(why);
        for (pool, unread) in [
            (&mut left.pools.gemini, other.gemini),
            (&mut left.pools.claude_gpt, other.claude_gpt),
        ] {
            if pool.available == Some(false) {
                any = true;
            } else {
                *pool = unread;
            }
        }
        any.then_some(left)
    }
}

/// The meter of one installation, with the last answer of `agy` the caller has.
pub struct Gauge<'a> {
    desktop: &'a Desktop<'a>,
    reading: Option<Reading>,
    kept: Option<&'a Kept>,
}
impl<'a> Gauge<'a> {
    pub fn new(desktop: &'a Desktop<'a>, reading: Option<Reading>) -> Self {
        Self {
            desktop,
            reading,
            kept: None,
        }
    }
    /// With what the caller holds from one look to the next.
    pub fn with_kept(mut self, kept: &'a Kept) -> Self {
        self.kept = Some(kept);
        self
    }

    /// The newest stops of `pool` over all conversations, a subagent's too: they spend the same. One that cannot be read
    /// may hold a later stop, so the answer is then not whole. So may an error that cannot be read, unless another
    /// conversation has a stop from after it.
    fn last_stop(&self, pool: app_antigravity::errors::Pool) -> Read<Found<LastStop>> {
        let (all, whole) = self.desktop.listed()?;
        let home = self.desktop.home();
        let mut unread = (!whole).then_some("more_conversations");
        if !home.conversations().is_dir() {
            return Err(told(Fault::NotFound));
        }
        let mut stops: Vec<Limit> = Vec::new();
        let mut hidden = Vec::new();
        let none = Kept::default();
        let kept = self.kept.unwrap_or(&none);
        kept.only(all.iter().map(|one| &one.id));
        for one in &all {
            match kept.stops(home, &one.id) {
                Ok(found) => {
                    let (stop, behind) = found.of(pool);
                    hidden.extend(behind.map(|errors| (errors, stop)));
                    stops.extend(stop);
                }
                // Listed and never opened here: it has no steps.
                Err(Fault::NotFound) => {}
                Err(fault) => {
                    unread.get_or_insert(word(fault));
                }
            }
        }
        for (errors, own) in hidden {
            if errors.may_be_newest(own, &stops) {
                unread.get_or_insert(word(errors.why));
            }
        }
        let resets: Vec<_> = stops
            .iter()
            .map(|one| (one.stopped_at, one.reset_at))
            .collect();
        let times: Vec<_> = stops.iter().map(|one| one.ended_at).collect();
        let at = |seconds| Answer::of(Time::new(seconds), "no_time");
        let reset = match newest_reset(&resets) {
            ResetEvidence::NoStop => None,
            ResetEvidence::Agreed(reset) => Some(at(reset).map(Reset::At)),
            ResetEvidence::Conflicting { latest_reset } => {
                Some(at(latest_reset).map(Reset::NotBefore))
            }
            ResetEvidence::Unknown => Some(Answer::of(None, "reset_not_known")),
        };
        let found = reset
            .map(|reset| LastStop {
                stopped_at: Answer::of(newest_stop(&times).and_then(Time::new), "not_said"),
                reset,
            })
            .into_iter()
            .collect();
        Ok(match unread {
            None => Found::whole(found),
            Some(why) => Found::partial(found, why),
        })
    }
}

/// The boundary's word for a reading that is being taken now: the engine looks again in a moment.
pub const ON_ITS_WAY: &str = "refresh_pending";

fn unread(why: QuotaReason) -> Reason {
    Reason::new(match why {
        QuotaReason::AgyReadingPending => ON_ITS_WAY,
        why => why.as_str(),
    })
}

pub fn live(reading: &quota::Reading, read_at: Time) -> Answer<Live> {
    // Also where it was impossible: the part then keeps no bucket of it.
    if reading.buckets.iter().all(|bucket| bucket.disabled) {
        return Answer::Unknown(unread(reading.reason));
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

impl Meter for Gauge<'_> {
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage> {
        self.desktop.here(scope)?;
        // Neither the command output nor a desktop folder identifies the
        // signed-in account. Never label that reading with a caller's account.
        if matches!(quota.owner, Answer::Known(_)) {
            return Err(ReadFault::new(FaultKind::Undetermined, "account_not_bound"));
        }
        let pool = pool_named(&quota.pool)
            .ok_or(ReadFault::new(FaultKind::Undetermined, "pool_not_known"))?;
        let live = match &self.reading {
            // The caller has no `agy` to ask, so none is on its way.
            None => Answer::of(None, QuotaReason::AgyMissing.as_str()),
            Some(reading) => match reading.pools.get(pool) {
                Some(one) => live(one, reading.read_at),
                None => Answer::of(None, "pool_not_known"),
            },
        };
        Ok(Usage {
            quota: quota.clone(),
            live,
            // Where the list itself cannot be read the live reading still stands (`probe_usage`), and no reset opens anything.
            last_stop: self
                .last_stop(pool)
                .unwrap_or_else(|fault| Found::partial(Vec::new(), fault.reason.as_str())),
            paid: Answer::of(None, "setting_not_readable"),
        })
    }
}
