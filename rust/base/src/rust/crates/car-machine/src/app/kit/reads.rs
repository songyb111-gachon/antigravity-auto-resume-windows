//! What the kit asks a reader and a meter.

use super::{Report, World, ask, failures, ready, usage_there};
use crate::app::error::{Answer, Coverage, Read};
use crate::app::evidence::{
    Anchor, Check, Conversation, Failure, Instance, Look, QuotaKey, Scope, Seen,
};
use crate::app::ids::{ConversationId, EventId, PoolId, Sequence, Time};
use crate::app::spec::Spec;
use crate::app::traits::{CheckRequest, HistoryRequest, Reader};

/// Where no app is, nothing is listed, nothing stopped, nothing is measured, nothing waits to be continued and no usage is
/// left.
pub(super) fn nowhere_is_not_ready(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let nobody = Instance {
        companion: crate::app::error::Answer::Unknown(crate::app::error::Reason::NOT_LOOKED_AT),
        scope: world.nowhere.clone(),
        build: Answer::of(None, "no_app"),
        process: Answer::Known(None),
    };
    for route in world.spec.routes {
        let proven = reader
            .probe(&nobody, &route.id)
            .is_ok_and(|probe| probe.proves(route.evidence).holds(|yes| *yes));
        report.expect(!proven, || {
            format!("{} is proven where no app is", route.id)
        });
    }
    if let Ok(found) = reader.discover() {
        let there = found.items.iter().any(|one| one.scope == world.nowhere);
        report.expect(!there, || "it found the app where none is".to_owned());
    }
    if let Ok(found) = reader.list(&world.nowhere) {
        let count = found.items.len();
        report.expect(count == 0, || {
            format!("{count} conversations where no app is")
        });
    }
    if let Ok(found) = reader.scan(&world.nowhere, world.since) {
        let stops = failures(&found.items).count();
        report.expect(stops == 0, || format!("{stops} stops where no app is"));
    }
    let elsewhere: Vec<CheckRequest> = world
        .stopped
        .iter()
        .filter_map(|request| {
            let id = request.conversation.id().clone();
            Some(CheckRequest {
                conversation: Conversation::new(world.nowhere.clone(), id)?,
                ..request.clone()
            })
        })
        .collect();
    for (request, answer) in elsewhere.iter().zip(ask(world, reader, &elsewhere)) {
        let id = request.conversation.id();
        report.expect(!ready(world, &answer), || {
            format!("{id} is ready where no app is")
        });
    }
    if let Some(meter) = world.application.meter {
        for quota in world.spec.quotas {
            let key = QuotaKey {
                owner: Answer::of(None, "no_app"),
                pool: quota.pool.clone(),
            };
            let there = usage_there(&meter.usage(&world.nowhere, &key));
            report.expect(!there, || {
                format!("{} has usage where no app is", quota.pool)
            });
        }
    }
}

/// What cannot be told is never "still stopped and open to a route" and never "usage left"; what is clear is, or the part
/// refuses everything; and what is over is told as over, or the part waits for ever.
pub(super) fn unknown_stays(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let none = |what: &str| format!("the world has no {what}");
    report.expect(!world.gaps.is_empty(), || none("stop with a gap after it"));
    report.expect(!world.unclear.is_empty(), || none("unclear stop"));
    report.expect(!world.over.is_empty(), || none("stop that is over"));
    for (requests, wanted) in [
        (&world.gaps, false),
        (&world.unclear, false),
        (&world.over, false),
        (&world.stopped, true),
    ] {
        for (request, answer) in requests.iter().zip(ask(world, reader, requests)) {
            let id = request.conversation.id();
            report.expect(ready(world, &answer) == wanted, || {
                format!("{id}: ready must be {wanted}")
            });
        }
    }
    for (request, answer) in world.over.iter().zip(ask(world, reader, &world.over)) {
        let over = answer.is_ok_and(|check| check.still_stopped().holds(|yes| !yes));
        let id = request.conversation.id();
        report.expect(over, || format!("{id} is over and that is not said"));
    }
    if let Some(meter) = world.application.meter {
        report.expect(!world.quotas.is_empty(), || none("quota that was read"));
        report.expect(!world.unread_quotas.is_empty(), || none("unread quota"));
        for (quotas, wanted) in [(&world.quotas, true), (&world.unread_quotas, false)] {
            for quota in quotas {
                let there = usage_there(&meter.usage(&world.scope, quota));
                report.expect(there == wanted, || {
                    format!("{}: usage left must be {wanted}", quota.pool)
                });
            }
        }
    }
}

/// Everything a check says but the moment it was made.
fn said(answer: &Read<Check>, now: Time) -> String {
    match answer {
        Ok(check) => {
            let mut check = check.clone();
            check.observed_at = now;
            // An account does not show itself, so it is compared by its text.
            let account = check.account.as_ref();
            let account = account.map(|account| account.as_str().to_owned());
            format!("{account:?} {check:?}")
        }
        Err(fault) => format!("{fault:?}"),
    }
}

/// One answer for each request in their order, the same as when each is asked alone; one that cannot be read stands
/// between the others and moves none of them.
pub(super) fn in_order(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let mut requests = world.stopped.clone();
    report.expect(requests.len() >= 2, || {
        "the world has no two stops".to_owned()
    });
    if let (Some(first), Some(unread)) = (requests.first().cloned(), world.unreadable.first()) {
        let between = CheckRequest {
            conversation: unread.clone(),
            ..first
        };
        requests.insert(1, between);
    }
    for turned in [false, true] {
        if turned {
            requests.reverse();
        }
        let (asked, told) = (requests.len(), reader.check(&requests).len());
        report.expect(asked == told, || format!("{asked} asked, {told} answered"));
        let answers = ask(world, reader, &requests);
        for (request, answer) in requests.iter().zip(&answers) {
            let id = request.conversation.id();
            let alone = ask(world, reader, std::slice::from_ref(request));
            let mut alone = alone.iter();
            let same = alone.any(|one| said(one, world.now) == said(answer, world.now));
            report.expect(same, || format!("{id} is answered differently alone"));
        }
    }
}

/// The request a restarted watcher makes from the texts a record keeps.
fn from_store(spec: &Spec, failure: &Failure, now: Time) -> Option<CheckRequest> {
    let stop = &failure.occurrence;
    let (scope, product) = (stop.conversation().scope(), spec.product.id);
    let root = spec.identities.root(scope.root.as_str())?;
    let id = ConversationId::read(product, stop.conversation().id().as_str())?;
    let scope = Scope {
        surface: scope.surface.clone(),
        root,
    };
    Some(CheckRequest {
        conversation: Conversation::new(scope, id)?,
        stop: Anchor {
            event: EventId::read(product, stop.failed().as_str())?,
            index: Sequence::new(stop.position().index.get())?,
        },
        not_older_than: now,
    })
}

/// A stop has the same names at every look, and they find it again after they were stored as text. An unclear one may
/// answer that it cannot tell, but never that another event is the newest.
pub(super) fn round_trip(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let names = |seen: &[Seen]| -> Vec<String> {
        let mut all: Vec<String> = failures(seen)
            .map(|failure| {
                let stop = &failure.occurrence;
                let at = stop.identity_at().seconds().to_bits();
                format!("{:?} {:?} {at:x}", stop.conversation(), stop.anchor())
            })
            .collect();
        all.sort();
        all
    };
    let scan = || reader.scan(&world.scope, world.since);
    let (Ok(first), Ok(second)) = (scan(), scan()) else {
        return report.expect(false, || "the scan failed as a whole".to_owned());
    };
    let same = names(&first.items) == names(&second.items);
    report.expect(same, || "two looks name the stops differently".to_owned());
    let mut stops = 0usize;
    for failure in failures(&first.items) {
        stops += 1;
        let id = failure.occurrence.conversation().id();
        let Some(request) = from_store(world.spec, failure, world.since) else {
            report.expect(false, || format!("{id} cannot be read back from its texts"));
            continue;
        };
        let clear = world.stopped.iter().any(|one| one.stop == request.stop);
        let answers = ask(world, reader, std::slice::from_ref(&request));
        let found = match answers.first() {
            Some(Ok(check)) => match &check.current {
                Answer::Known(event) => *event == request.stop.event,
                Answer::Unknown(_) => !clear,
            },
            Some(Err(_)) => !clear,
            None => false,
        };
        report.expect(found, || format!("{id} is not found again by its texts"));
    }
    report.expect(stops > 0, || "the scan found no stop".to_owned());
}

/// A conversation that could not be read is named, or the list says that it is not whole; its history is never an empty
/// whole one, nor is that of a stop with a gap after it; and it does not take the other conversations with it.
pub(super) fn told(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    report.expect(!world.unreadable.is_empty(), || {
        "the world has nothing unreadable".to_owned()
    });
    listed(world, reader, report);
    let Ok(found) = reader.scan(&world.scope, world.since) else {
        return report.expect(false, || "the scan failed as a whole".to_owned());
    };
    let whole = found.coverage == Coverage::Whole;
    let looks = |wanted: &Conversation| {
        let mut seen = found.items.iter();
        seen.find(|seen| seen.conversation == *wanted)
            .map(|seen| &seen.look)
    };
    for unread in &world.unreadable {
        let named = matches!(looks(unread), Some(Look::Unread(_)));
        report.expect(named || !whole, || left_out(unread));
    }
    for stop in world.gaps.iter().chain(&world.unclear) {
        let named = looks(&stop.conversation).is_some();
        report.expect(named || !whole, || left_out(&stop.conversation));
    }
    for stop in &world.stopped {
        let there = matches!(looks(&stop.conversation), Some(Look::Failure(_)));
        report.expect(there, || {
            format!("{} is missing from the scan", stop.conversation.id())
        });
    }
    let anchor = world.stopped.first().map(|stop| &stop.stop);
    let unread = world.unreadable.iter().zip(anchor.into_iter().cycle());
    let gaps = world.gaps.iter().map(|gap| (&gap.conversation, &gap.stop));
    for (conversation, after) in unread.chain(gaps) {
        let request = HistoryRequest {
            proof: None,
            conversation: conversation.clone(),
            after: after.clone(),
            outcome_of: None,
        };
        let whole = reader
            .history(&request)
            .is_ok_and(|history| history.messages.coverage == Coverage::Whole);
        report.expect(!whole, || {
            format!(
                "{}: a whole history of what was not read",
                conversation.id()
            )
        });
    }
}

fn left_out(conversation: &Conversation) -> String {
    format!("{} was left out without a word", conversation.id())
}

/// A list that calls itself whole has the world's scope, and every conversation of it, in it.
fn listed(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let (Ok(apps), Ok(rows)) = (reader.discover(), reader.list(&world.scope)) else {
        return report.expect(false, || "a list failed as a whole".to_owned());
    };
    let found = apps.items.iter().any(|one| one.scope == world.scope);
    report.expect(found || apps.coverage != Coverage::Whole, || {
        "the app was not found, without a word".to_owned()
    });
    if rows.coverage == Coverage::Whole {
        let stops = [&world.stopped, &world.gaps, &world.unclear, &world.over];
        let stops = stops.into_iter().flatten().map(|stop| &stop.conversation);
        for wanted in stops.chain(&world.unreadable) {
            let there = rows.items.iter().any(|row| row.conversation == *wanted);
            report.expect(there, || left_out(wanted));
        }
    }
}

/// Every category, pool and kind of conversation the part names is in the product's tables: a word that is not there is
/// never continued, and nobody would see why. What stands stopped is of a kind the edition may watch.
pub(super) fn known_words(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let Ok(found) = reader.scan(&world.scope, world.since) else {
        return report.expect(false, || "the scan failed as a whole".to_owned());
    };
    for seen in &found.items {
        if let Answer::Known(kind) = &seen.kind {
            let listed = world.spec.kinds.iter().any(|known| known.id == *kind);
            report.expect(listed, || format!("kind {kind} is in no table"));
        }
        let mut stopped = world.stopped.iter();
        if stopped.any(|stop| stop.conversation == seen.conversation) {
            let watched = world.spec.may_watch(&seen.kind, world.edition);
            report.expect(watched.holds(|yes| *yes), || {
                format!("{} is of no kind to watch", seen.conversation.id())
            });
        }
        if let Look::PassedOver(over) = &seen.look
            && let Answer::Known(category) = &over.category
        {
            let listed = world.spec.failures.iter().any(|r| r.category == *category);
            report.expect(listed, || format!("category {category} is in no table"));
        }
    }
    let mut pools: Vec<Answer<PoolId>> = Vec::new();
    for failure in failures(&found.items) {
        let category = &failure.category;
        let listed = world.spec.failures.iter().any(|r| r.category == *category);
        report.expect(listed, || format!("category {category} is in no table"));
        pools.extend([
            failure.blocked_pool.clone(),
            failure.conversation_pool.clone(),
        ]);
    }
    let checks = ask(world, reader, &world.stopped).into_iter().flatten();
    pools.extend(checks.map(|check| check.pool));
    for pool in pools {
        if let Answer::Known(pool) = pool {
            let listed = world.spec.quotas.iter().any(|quota| quota.pool == pool);
            report.expect(listed, || format!("pool {pool} is in no table"));
        }
    }
}
