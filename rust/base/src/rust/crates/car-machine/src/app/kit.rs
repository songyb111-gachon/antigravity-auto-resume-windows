//! Test support: the checks every application part is run through. A test describes a small world to [`World`] - some
//! stops that are clear, some that are not, some that are over, some that cannot be read, and a place where no app is -
//! and [`run`] asks the part about it the way the shared core will. [`fake`] is a part that passes, and one mistake for
//! each check that does not. [`crate::app::traits::Pending`] and [`crate::app::traits::ActivityReader`] are not run through anything
//! here: a part needs its own tests for them.

use crate::app::error::Read;
use crate::app::evidence::{Check, Conversation, Failure, Look, QuotaKey, Scope, Seen, Usage};
use crate::app::ids::{RouteId, Time};
use crate::app::spec::{Edition, RouteSpec, Spec, absent};
use crate::app::traits::{self, Application, CheckRequest, Reader, Receipt, WireReply};
use std::fmt;

pub mod fake;
mod reads;
mod sends;

/// A reply the app can give on a route, and what it comes to.
#[derive(Clone, Debug)]
pub struct KnownReply<'a> {
    pub route: RouteId,
    pub reply: WireReply<'a>,
    /// `None` where it proves neither.
    pub receipt: Option<Receipt>,
}

/// What the test built, and what is true of it.
pub struct World<'a> {
    pub spec: &'a Spec,
    pub edition: Edition,
    pub application: Application<'a>,
    pub scope: Scope,
    /// A root of the same product where nothing is.
    pub nowhere: Scope,
    /// Before every stop in it.
    pub since: Time,
    /// The time the part is given, or takes from the clock the test gave it.
    pub now: Time,
    /// Conversations that stand where they stopped, with everything readable, open to a route of the edition, and nothing waiting
    /// in them. Two at least: with one, no order can be wrong.
    pub stopped: Vec<CheckRequest>,
    /// Stops with something after them that cannot be read. Where the app keeps a database, one of them has its newer row in
    /// the write-ahead log alone.
    pub gaps: Vec<CheckRequest>,
    /// Stops about which something else cannot be told, such as an owner nobody can see. One at least.
    pub unclear: Vec<CheckRequest>,
    /// Stops that are certainly over: a person or the app went on.
    pub over: Vec<CheckRequest>,
    /// Conversations of `scope` that are there and cannot be read.
    pub unreadable: Vec<Conversation>,
    /// Quotas that were read and have something left; one at least where the part measures.
    pub quotas: Vec<QuotaKey>,
    /// Quotas whose reading is missing or damaged; one at least where the part measures.
    pub unread_quotas: Vec<QuotaKey>,
    /// Where the part sends: for each route one reply that means it was taken, and one that is not empty and proves nothing. On a
    /// silent route the first is a [`Receipt::Began`]. The routes need every time here, made up for the test where the
    /// product has not measured it.
    pub replies: Vec<KnownReply<'a>>,
}

/// The seven checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KitCheck {
    AbsenceIsNotReadiness,
    UnknownNeverAuthorizes,
    AnswersInOrder,
    IdsRoundTrip,
    FailedReadsAreTold,
    WordsAreInTheTables,
    RepliesAreRead,
}

/// What went wrong in which check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KitFault {
    pub check: KitCheck,
    pub detail: String,
}

impl fmt::Display for KitFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}: {}", self.check, self.detail)
    }
}

struct Report {
    check: KitCheck,
    faults: Vec<KitFault>,
}

impl Report {
    fn expect(&mut self, right: bool, detail: impl FnOnce() -> String) {
        if !right {
            self.faults.push(KitFault {
                check: self.check,
                detail: detail(),
            });
        }
    }
}

/// Run every check. A world too small to show a mistake is itself a fault, so that an empty one does not pass. A part
/// without a reader is only asked whether its tables admit it.
pub fn run(world: &World<'_>) -> Vec<KitFault> {
    let mut report = Report {
        check: KitCheck::AbsenceIsNotReadiness,
        faults: Vec::new(),
    };
    for error in absent(world.spec, world.edition, &world.application) {
        report.expect(false, || error.to_string());
    }
    type One = fn(&World<'_>, &dyn Reader, &mut Report);
    let checks: [(KitCheck, One); 7] = [
        (KitCheck::AbsenceIsNotReadiness, reads::nowhere_is_not_ready),
        (KitCheck::UnknownNeverAuthorizes, reads::unknown_stays),
        (KitCheck::AnswersInOrder, reads::in_order),
        (KitCheck::IdsRoundTrip, reads::round_trip),
        (KitCheck::FailedReadsAreTold, reads::told),
        (KitCheck::WordsAreInTheTables, reads::known_words),
        (KitCheck::RepliesAreRead, sends::replies_are_read),
    ];
    if let Some(reader) = world.application.reader {
        for (check, one) in checks {
            report.check = check;
            one(world, reader, &mut report);
        }
    }
    report.faults
}

/// Ask as the shared core does, with every answer it would not take already refused.
fn ask(world: &World<'_>, reader: &dyn Reader, requests: &[CheckRequest]) -> Vec<Read<Check>> {
    traits::check(reader, requests, || world.now)
}

/// The routes this edition has.
fn routes<'a>(world: &World<'a>) -> impl Iterator<Item = &'a RouteSpec> {
    let advanced = world.edition == Edition::Advanced;
    let all = world.spec.routes.iter();
    all.filter(move |route| advanced || route.edition == Edition::Standard)
}

/// Whether the shared core could go on from this answer: the stop stands, the conversation is open to a route, and nothing waits
/// in it. Without a route it is open where nothing runs.
fn ready(world: &World<'_>, answer: &Read<Check>) -> bool {
    answer.as_ref().is_ok_and(|check| {
        let open = |route: &RouteSpec| check.open_to(route.owner).holds(|yes| *yes);
        let waits = world.application.nothing_waits(&check.conversation);
        let open = match routes(world).next() {
            None => check.running.holds(|runs| !runs),
            Some(_) => routes(world).any(open),
        };
        open && check.still_stopped().holds(|yes| *yes) && waits.holds(|nothing| *nothing)
    })
}

fn usage_there(usage: &Read<Usage>) -> bool {
    usage.as_ref().is_ok_and(|usage| {
        let left = usage.live.as_ref().and_then(|live| live.some_left());
        left.holds(|yes| *yes)
    })
}

fn failures(seen: &[Seen]) -> impl Iterator<Item = &Failure> {
    seen.iter().filter_map(|one| match &one.look {
        Look::Failure(failure) => Some(failure.as_ref()),
        Look::PassedOver(_) | Look::Running(_) | Look::Unread(_) => None,
    })
}
