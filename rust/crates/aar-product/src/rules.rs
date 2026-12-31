//! What the shared engine asks of a product beyond its tables, answered as 0.1.4 does it.
use antigravity_io::{
    meter::ON_ITS_WAY,
    reader::{Attempt, Noted},
};
use app_antigravity::quota::QuotaReason;
use app_contract::{
    error::Answer,
    evidence::{LastStop, Reset, Usage},
    ids::{ConversationId, EventId, Time},
};
use car_appjoin::{Rules, WindowLabel};
use std::{cell::RefCell, collections::BTreeMap, time::Duration};

const fn window(pool: &'static str, id: &'static str, slot: &'static str) -> WindowLabel {
    WindowLabel {
        pool,
        id,
        bucket: pool,
        slot,
    }
}

pub(crate) const RULES: Rules = Rules {
    // An edited message is sent again under the same step numbers.
    reusable_steps: true,
    // `pools.READING_SECONDS`.
    sample_age: Some(Duration::from_secs(300)),
    // `livequota._failed_since_stop`: work went on after the limit, so its reset says nothing of an error from after it.
    lifted_limit: true,
    // Neither `agy` nor the app's files say whose quota it is, so nobody can say it is one account's.
    allow_anonymous: true,
    // The app's own list of waiting messages is not in its files. The relay writes only into an idle conversation, and a
    // request nobody took is taken back.
    no_queue: true,
    // A marker says nothing to a relay in Python; our hands prove a withdrawal themselves (`relay::Pending::end`).
    exclusive_claim: false,
    // `livequota.READING_WAIT`.
    refresh_delay: Some(Duration::from_secs(15)),
    // `antigravity/usage.py` `_WINDOWS`.
    windows: &[
        window("gemini", "5h", "primary"),
        window("gemini", "weekly", "secondary"),
        window("claude_gpt", "5h", "primary"),
        window("claude_gpt", "weekly", "secondary"),
    ],
};

/// When each conversation's failure was first asked about.
///
/// A failure that is no used-up limit goes on by a reading from after it was found (`livequota._oldest_reading`). The core
/// refuses an older one but cannot say so to the meter, and a reading of the last five minutes would be refused until it
/// is old enough to be taken again. The first question comes after the failure was found, so a reading from then on will do.
#[derive(Default)]
pub(crate) struct FirstAsked(RefCell<BTreeMap<ConversationId, (Failure, Time)>>);

/// Its step and the time of its message: an edited message takes the step again, and one message can fail twice.
type Failure = (EventId, Time);

/// Longer than any wait looks back.
const FORGOTTEN: f64 = 86_400.0;

impl FirstAsked {
    /// `None`: any reading will do.
    pub fn since(&self, last: Option<Noted>, now: Time) -> Option<Time> {
        let last = last?;
        let stop = last.stop.filter(|stop| !stop.limit)?;
        Some(self.asked(last.conversation, (stop.event, stop.began), now))
    }

    fn asked(&self, talk: ConversationId, failure: Failure, now: Time) -> Time {
        let mut all = self.0.borrow_mut();
        all.retain(|_, (_, asked)| (0.0..FORGOTTEN).contains(&(now.seconds() - asked.seconds())));
        let held = all.entry(talk).or_insert_with(|| (failure.clone(), now));
        if held.0 != failure {
            *held = (failure, now);
        }
        held.1
    }
}

/// What an earlier limit says where `agy` gave nothing. Two of its words the core would take otherwise than 0.1.4 does:
/// - a failure from after it goes by a reading alone (`_failed_since_stop`): no reset still ahead holds it;
/// - a limit whose reset has passed goes on without one (`usage._combined`), also while one is being taken.
pub(crate) fn unread(usage: &mut Usage, stop: Option<&Attempt>, now: Time) {
    let Some(why) = usage.live.why_unknown() else {
        return;
    };
    let limits = &usage.last_stop.items;
    let since = |one: &LastStop, failed| one.stopped_at.holds(|at| *at < failed);
    let over = |one: &LastStop| (one.reset).holds(|at| matches!(at, Reset::At(at) if *at <= now));
    match stop.filter(|stop| !stop.limit) {
        Some(Attempt {
            failed: Some(failed),
            ..
        }) if limits.iter().all(|one| since(one, *failed)) => usage.last_stop.items.clear(),
        None if why.as_str() == ON_ITS_WAY && !limits.is_empty() && limits.iter().all(over) => {
            usage.live = Answer::of(None, QuotaReason::AgyReadingPending.as_str());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_contract::ids::ProductId;

    fn time(at: f64) -> Time {
        Time::new(at).unwrap()
    }

    #[test]
    fn a_failure_waits_for_a_reading_from_after_its_first_question() {
        let asked = FirstAsked::default();
        let of = |talk: u32, step: u32, began, now| {
            let id = format!("{talk:08x}-0000-4000-8000-000000000000");
            let id = ConversationId::read(ProductId::Antigravity, &id).unwrap();
            let step = format!("{step:08x}-0000-5000-8000-000000000000");
            let step = EventId::read(ProductId::Antigravity, &step).unwrap();
            asked.asked(id, (step, time(began)), time(now)).seconds()
        };
        let since = |talk, began, now| of(talk, 3, began, now);
        assert_eq!(asked.since(None, time(1000.0)), None);
        assert_eq!(since(1, 900.0, 1000.0), 1000.0);
        assert_eq!(since(1, 900.0, 1600.0), 1000.0);
        assert_eq!(since(2, 900.0, 1700.0), 1700.0);
        assert_eq!(since(1, 1650.0, 1800.0), 1800.0, "tried again");
        assert_eq!(since(2, 900.0, 1900.0), 1700.0);
        assert_eq!(
            of(2, 5, 900.0, 1950.0),
            1950.0,
            "a later error of one message"
        );
        assert_eq!(since(2, 900.0, 1960.0), 1960.0);
        // The PC's clock was put back: a time ahead of now would never be reached by a reading.
        assert_eq!(since(2, 900.0, 1000.0), 1000.0);
        assert_eq!(asked.0.borrow().len(), 1);
        since(3, 900.0, 90_000.0);
        assert_eq!(asked.0.borrow().len(), 1, "one of a day ago is forgotten");
    }

    #[test]
    fn every_window_of_the_two_pools_has_its_slot() {
        for pool in RULES.windows {
            assert_eq!(pool.pool, pool.bucket);
            let weekly = car_machine::domain::profiles::THIS.weekly.unwrap().0;
            assert_eq!(pool.id == "weekly", pool.slot == weekly);
        }
        assert_eq!(RULES.windows.len(), 4);
    }
}
