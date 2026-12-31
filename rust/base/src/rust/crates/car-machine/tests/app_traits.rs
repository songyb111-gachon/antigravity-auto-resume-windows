//! A reader cannot answer for another stop or another time. What a sender cannot do is in `act.rs`.
use car_machine::app::error::{FaultKind, Found, Read, Reason};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::Fake;
use car_machine::app::traits::*;

/// A reader that answers with whatever `turn` makes of a sound part's answers.
struct Bent<'a, F>(&'a Fake, F);

impl<F: Fn(Vec<Read<Check>>) -> Vec<Read<Check>>> Reader for Bent<'_, F> {
    fn discover(&self) -> Read<Found<Instance>> {
        self.0.discover()
    }
    fn probe(&self, instance: &Instance, route: &RouteId) -> Read<Probe> {
        self.0.probe(instance, route)
    }
    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        self.0.list(scope)
    }
    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>> {
        self.0.scan(scope, since)
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        (self.1)(self.0.check(requests))
    }
    fn history(&self, request: &HistoryRequest) -> Read<History> {
        self.0.history(request)
    }
}

/// What becomes of a reader's answers `after` seconds past the moment they were made.
fn asked(
    reader: &dyn Reader,
    requests: &[CheckRequest],
    after: f64,
) -> Vec<Option<(FaultKind, Reason)>> {
    let now = requests[0].not_older_than.seconds() + after;
    let answers = check(reader, requests, || Time::new(now).unwrap());
    let fault = |one: Read<Check>| one.err().map(|fault| (fault.kind, fault.reason));
    answers.into_iter().map(fault).collect()
}

#[test]
fn only_an_answer_to_the_question_is_taken() {
    let fake = Fake::new(None).expect("fake");
    let requests = fake.world().stopped;
    assert_eq!(asked(&fake, &requests, 0.0), [None, None, None]);
    let wrong = Some((FaultKind::Malformed, Reason::NOT_THE_QUESTION));
    let swapped = Bent(&fake, |mut all: Vec<_>| {
        all.swap(0, 1);
        all
    });
    assert_eq!(asked(&swapped, &requests, 5.0), [wrong, wrong, None]);
    // One answer short: which one is missing cannot be told, so none is taken.
    let short = Bent(&fake, |all: Vec<_>| all.into_iter().take(2).collect());
    assert_eq!(asked(&short, &requests, 5.0), [wrong; 3]);
    let old = Bent(&fake, |all: Vec<Read<Check>>| {
        let aged = |one: Check| Check {
            observed_at: Time::new(one.observed_at.seconds() - 1.0).unwrap(),
            ..one
        };
        all.into_iter().map(|one| one.map(aged)).collect()
    });
    assert_eq!(
        asked(&old, &requests, 5.0),
        [Some((FaultKind::Changed, Reason::STALE)); 3]
    );
}

struct Two<'a> {
    fake: &'a Fake,
    older: CheckRequest,
    newer: CheckRequest,
}

/// Two stops of one conversation.
fn two_stops(fake: &Fake) -> Two<'_> {
    let newer = fake.world().stopped[0].clone();
    let older = CheckRequest {
        stop: Anchor {
            index: Sequence::new(1).unwrap(),
            ..newer.stop.clone()
        },
        ..newer.clone()
    };
    Two { fake, older, newer }
}

/// What came after one of them is not what came after the other.
#[test]
fn an_answer_about_another_stop_of_the_conversation_is_refused() {
    let fake = Fake::new(None).unwrap();
    let two = two_stops(&fake);
    let requests = [two.older, two.newer];
    assert_eq!(asked(two.fake, &requests, 0.0), [None, None]);
    let swapping = Bent(&fake, |mut all: Vec<Read<Check>>| {
        all.swap(0, 1);
        all
    });
    let wrong = Some((FaultKind::Malformed, Reason::NOT_THE_QUESTION));
    assert_eq!(asked(&swapping, &requests, 0.0), [wrong, wrong]);
}

/// The clock is read after the part has looked, so an honest answer is never from later than now.
#[test]
fn an_answer_from_later_than_now_is_refused_and_one_that_took_its_time_is_not() {
    let fake = Fake::new(None).unwrap();
    let requests = [fake.world().stopped[0].clone()];
    assert_eq!(asked(&fake, &requests, 30.0), [None]);
    let later = Some((FaultKind::Changed, Reason::FROM_LATER));
    assert_eq!(asked(&fake, &requests, -1.0), [later]);
}
