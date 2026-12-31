//! What is left for one conversation.
//!
//! The engine knows one reading at a time. An app can have more than one pool (Antigravity has two), and a rule of its
//! own for when usage counts as being there. So a reading is always taken for the conversation the engine named last
//! ([`car_engine::Backend::usage_about`]), and [`Join::image`] says which conversation, stop and pool it was of: a reading of one
//! is never taken for another, not even when both conversations share the pool.

use crate::join::{Join, UNREAD};
use crate::memory::Stop;
use crate::rows::{moment, or_null, row};
use car_engine::seam::UsageImage;
use car_machine::app::error::{Answer, Coverage, Reason};
use car_machine::app::evidence::{
    Check, LastStop, Live, PaidUse, QuotaKey, Remaining, Reset, Usage, Window,
};
use car_machine::app::ids::{CategoryId, PoolId, Time, WindowId};
use car_machine::app::spec::{FailureKind, PaidRule, QuotaSpec};
use car_machine::json::Value;
use car_machine::pyval::Py;

/// Whether work may go on, and when it is worth looking again.
#[derive(Clone, Copy, Debug)]
pub struct Verdict {
    pub available: Answer<bool>,
    pub reset_at: Option<f64>,
}

/// What of a stop its pool's verdict needs.
#[derive(Clone, Debug)]
pub struct Stopped {
    /// Whether it was a used-up limit. A passing error says nothing of a limit, so nothing but a reading opens it.
    pub limit: bool,
    pub at: Answer<Time>,
    pub reset: Answer<Reset>,
    pub window: Answer<WindowId>,
    /// When the app was seen to be still stopped, before the reading was asked for.
    pub seen_at: Time,
}

impl Stopped {
    /// A stop of another pool says nothing about this one.
    fn of(stop: &Stop, limit: bool, pool: &PoolId, seen_at: Time) -> Self {
        let matches = |blocked: &PoolId| blocked == pool;
        let elsewhere = limit
            && (!stop.pool.holds(matches)
                || stop
                    .saved_pool
                    .as_ref()
                    .is_some_and(|saved| !saved.holds(matches)));
        let other = Answer::Unknown(Reason::new("another_pool"));
        Self {
            limit: limit && !elsewhere,
            at: stop.stopped_at,
            reset: if elsewhere { other } else { stop.reset },
            window: if elsewhere {
                Answer::Unknown(Reason::new("another_pool"))
            } else {
                stop.window.clone()
            },
            seen_at,
        }
    }
}

/// The product's own rule for usage, carried out. Everything it needs and does not know leaves the answer unknown.
pub fn decide(quota: &QuotaSpec, stopped: &Stopped, usage: &Usage, now: Time) -> Verdict {
    let resets: Vec<Reset> = usage
        .last_stop
        .items
        .iter()
        .map(|stop| stop.reset)
        .chain([stopped.reset])
        .filter_map(|reset| match reset {
            Answer::Known(reset) => Some(reset),
            Answer::Unknown(_) => None,
        })
        .collect();
    let ahead = resets
        .iter()
        .filter_map(moment)
        .filter(|at| *at > now.seconds())
        .reduce(f64::max);
    if ahead.is_some() && quota.paid != PaidRule::LiveReading {
        return Verdict {
            available: Answer::Known(false),
            reset_at: ahead,
        };
    }
    let live = match &usage.live {
        Answer::Known(live) => read(quota, stopped, live, now),
        Answer::Unknown(why) => Answer::Unknown(*why),
    };
    let available = match quota.paid {
        PaidRule::LiveReading => live,
        PaidRule::Excluded => {
            Answer::every([live, usage.paid.map(|paid| paid == PaidUse::Excluded)])
        }
        PaidRule::WrittenReset => match live {
            // A written reset says something about a limit only. Elsewhere the reading's own reason stands.
            Answer::Unknown(_) if stopped.limit => written(stopped, usage, now),
            _ => live,
        },
    };
    let reset_at = match &usage.live {
        Answer::Known(live) if available.holds(|yes| !*yes) => used_up(live, now),
        _ => None,
    };
    Verdict {
        available,
        reset_at,
    }
}

/// What a reading says. One that shows nothing left refuses, however old it is. One that shows something left has to be from
/// after the stop, and of every window that can bind.
fn read(quota: &QuotaSpec, stopped: &Stopped, live: &Live, now: Time) -> Answer<bool> {
    let left = live.some_left();
    if !left.holds(|left| *left) {
        return left;
    }
    if live.read_at > now {
        return Answer::Unknown(Reason::FROM_LATER);
    }
    let after = live.read_at >= stopped.seen_at || live.taken_after(stopped.at).holds(|yes| *yes);
    if !after {
        return Answer::Unknown(Reason::STALE);
    }
    // Codex's table names every window it ever had, and one reading holds those of the account's plan: there the rule is
    // the windows of the reading.
    let table = quota.windows.iter().map(|window| &window.id);
    let all = quota.paid == PaidRule::LiveReading || live.complete(table);
    let blocked = match &stopped.window {
        Answer::Known(window) => live.complete([window]),
        Answer::Unknown(_) => true,
    };
    if all && blocked {
        left
    } else {
        Answer::Unknown(Reason::new("window_not_read"))
    }
}

/// No reading, and the app wrote when the limit ends: it has passed, for a limit, where no conversation was left out that
/// could hold a newer one.
fn written(stopped: &Stopped, usage: &Usage, now: Time) -> Answer<bool> {
    let ambiguous = Answer::Unknown(Reason::new("reset_not_unique"));
    if let Coverage::Partial(why) = usage.last_stop.coverage {
        return Answer::Unknown(why);
    }
    let mut newest = None;
    for LastStop { stopped_at, reset } in &usage.last_stop.items {
        let (Answer::Known(at), Answer::Known(Reset::At(reset))) = (*stopped_at, *reset) else {
            return ambiguous;
        };
        newest = match newest {
            Some((last, _)) if last > at => newest,
            Some((last, value)) if last == at && value != Some(reset) => Some((at, None)),
            _ => Some((at, Some(reset))),
        };
    }
    let Some((last, Some(reset))) = newest else {
        return ambiguous;
    };
    if stopped.at.holds(|at| *at > last)
        || (!stopped.at.holds(|at| *at < last)
            && stopped.reset.holds(|own| *own != Reset::At(reset)))
    {
        return ambiguous;
    }
    Answer::Known(reset <= now)
}

fn used_up(live: &Live, now: Time) -> Option<f64> {
    let empty = |window: &&Window| window.remaining.holds(|left| !left.some());
    let resets = live.windows.iter().filter(empty);
    resets
        .filter_map(|window| match &window.reset {
            Answer::Known(reset) => moment(reset),
            Answer::Unknown(_) => None,
        })
        .filter(|at| *at > now.seconds())
        .reduce(f64::max)
}

/// Display only. An unknown duration or reset does not erase the percentage.
fn windows(live: &Live, pool: &PoolId, labels: &[crate::WindowLabel]) -> Vec<Value> {
    let used = |window: &Window| match (window.used_percent, window.remaining) {
        (Answer::Known(used), _) => Some(used),
        // Never rounded up to a window that is used up.
        (_, Answer::Known(left)) if !left.some() => Some(100.0),
        (_, Answer::Known(Remaining::Share(left))) => Some(((1.0 - left) * 100.0).min(99.0)),
        _ => None,
    };
    let known = |window: &Window| {
        let Answer::Known(id) = &window.id else {
            return None;
        };
        let mut names = labels
            .iter()
            .filter(|name| name.pool == pool.as_str() && name.id == id.as_str());
        let name = names.next()?;
        if names.next().is_some() {
            return None;
        }
        let minutes = match window.length {
            Answer::Known(span)
                if span.subsec_nanos() == 0 && span.as_secs().is_multiple_of(60) =>
            {
                i64::try_from(span.as_secs() / 60).ok()
            }
            _ => None,
        };
        let reset = match window.reset {
            Answer::Known(Reset::At(at)) => Some(at.seconds().ceil() as i64),
            _ => None,
        };
        Some(Value::Object(row(vec![
            ("bucket", Value::from(name.bucket)),
            ("window", Value::from(name.slot)),
            ("window_minutes", or_null(minutes)),
            ("used_percent", Value::Float(used(window)?)),
            ("reset_at", or_null(reset)),
        ])))
    };
    live.windows.iter().filter_map(known).collect()
}

impl Join {
    fn is_limit(&self, stop: &Stop) -> bool {
        CategoryId::read(&stop.category)
            .is_some_and(|category| self.spec.kind(&category) == FailureKind::Limit)
    }

    /// `usage()` for one conversation, by a look from just before: which pool it uses can change at any time.
    pub(crate) fn usage(&self, thread: &str, stop: &Stop, seen: &Check) -> Py<Value> {
        self.reading.replace(None);
        let Answer::Known(pool) = seen.pool.clone() else {
            return Err(UNREAD);
        };
        let mut quotas = self.spec.quotas.iter();
        let quota = quotas.find(|quota| quota.pool == pool).ok_or(UNREAD)?;
        let key = QuotaKey {
            owner: seen.account.clone(),
            pool: pool.clone(),
        };
        let mut usage: Usage = self.ask(|app| {
            let meter = app.meter.ok_or(UNREAD)?;
            let usage = meter.usage(&self.scope, &key).map_err(|_| UNREAD)?;
            let same = match (&usage.quota.owner, &key.owner) {
                (Answer::Known(got), Answer::Known(asked)) => got == asked,
                (Answer::Unknown(_), Answer::Unknown(_)) => {
                    self.rules.allow_anonymous || meter.single_account(&self.scope)
                }
                _ => false,
            };
            same.then_some(usage).ok_or(UNREAD)
        })?;
        if usage.quota.pool != pool {
            return Err(UNREAD);
        }
        let stopped = Stopped::of(stop, self.is_limit(stop), &pool, seen.observed_at);
        let now = self.now()?;
        if let Some(max) = self.rules.sample_age
            && let Answer::Known(live) = &usage.live
        {
            let detected = stop.detected_at.unwrap_or(seen.observed_at);
            if live.some_left().holds(|yes| *yes)
                && (live.read_at < detected
                    || now.seconds() - live.read_at.seconds() > max.as_secs_f64())
            {
                usage.live = Answer::Unknown(Reason::STALE);
            } else if self.rules.lifted_limit
                && quota.paid == PaidRule::WrittenReset
                && !self.is_limit(stop)
                && matches!(usage.last_stop.coverage, Coverage::Whole)
                && read(quota, &stopped, live, now).holds(|yes| *yes)
                && stop.stopped_at.holds(|at| {
                    usage
                        .last_stop
                        .items
                        .iter()
                        .all(|last| last.stopped_at.holds(|earlier| earlier < at))
                })
            {
                usage.last_stop.items.clear();
            }
        }
        let verdict = decide(quota, &stopped, &usage, now);
        let pending = self.rules.refresh_delay.is_some()
            && matches!(usage.live, Answer::Unknown(why) if why.as_str() == "refresh_pending");
        if !pending {
            self.reading
                .replace(Some((thread.to_owned(), pool.as_str().to_owned())));
        }
        let (available, reason) = match verdict.available {
            Answer::Known(yes) => (Value::Bool(yes), Value::Null),
            Answer::Unknown(_) if pending => (Value::Null, Value::from("refresh_pending")),
            Answer::Unknown(why) => (Value::Null, Value::from(why.as_str())),
        };
        let windows = match &usage.live {
            Answer::Known(live) => windows(live, &pool, self.rules.windows),
            Answer::Unknown(_) => Vec::new(),
        };
        Ok(Value::Object(row(vec![
            ("available", available),
            ("reset_at", or_null(verdict.reset_at)),
            ("limit_type", Value::from(pool.as_str())),
            ("reason", reason),
            ("windows", Value::Array(windows)),
        ])))
    }

    /// What the last reading was of. None while another conversation is asked about, or a newer stop is known: the
    /// engine then takes a reading of its own.
    pub(crate) fn image(&self) -> Option<UsageImage> {
        let subject = self.subject.borrow().clone()?;
        let reading = self.reading.borrow();
        let (thread, pool) = reading.as_ref()?;
        let memory = self.memory.borrow();
        let stop = memory.newest(&subject)?;
        (*thread == subject).then(|| {
            let of = [
                self.spec.product.id.slug(),
                pool,
                thread,
                stop.anchor.event.as_str(),
            ];
            let place = u64::try_from(stop.anchor.index.get()).unwrap_or(u64::MAX);
            let attempt = if stop.step {
                stop.identity_at.to_bits()
            } else {
                0
            };
            UsageImage::File((of.join("/"), place, attempt))
        })
    }
}
