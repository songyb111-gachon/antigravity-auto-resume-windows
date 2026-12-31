//! What time does to a prepared send, and what a turn's place proves.
use car_machine::app::error::{Answer, Reason};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::{Fake, SPEC};
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::time::Duration;

const P: ProductId = ProductId::Codex;

/// A clear stop of the fake, and the act of its route.
fn scene(fake: &Fake) -> (Check, Occurrence, Act) {
    let world = fake.world();
    let found = fake.scan(&world.scope, world.since).expect("scan");
    let mut stops = found.items.into_iter().filter_map(|seen| match seen.look {
        Look::Failure(failure) => Some(failure.occurrence),
        _ => None,
    });
    let check = fake.check(&world.stopped[..1]).remove(0).expect("check");
    let act = Act::Write(Write {
        to: Place::Pipe("queue".to_owned()),
        body: Text {
            pieces: vec![
                Piece::Fixed(check.conversation.id().to_string()),
                Piece::Words,
            ],
            encoding: Encoding::Plain,
        },
    });
    (check, stops.next().expect("stop"), act)
}

fn after(time: Time, seconds: f64) -> Time {
    Time::new(time.seconds() + seconds).expect("time")
}

fn prepare(
    fake: &Fake,
    route: &RouteSpec,
    end: Option<f64>,
) -> Result<(Check, Prepared), PrepareFault> {
    let (check, stop, act) = scene(fake);
    let now = check.observed_at;
    let marker = Marker::read(P, "[codex-auto-resume:0123456789abcdef]").expect("marker");
    let request = PrepareRequest {
        check: &check,
        cause: Cause::Stop(&stop),
        route,
        proof: &Proof::Marker(marker),
        reserved_at: now,
        not_before: now,
        now,
    };
    let made = Prepared::new(&request, act, None, end.map(|end| after(now, end)))?;
    Ok((check, made))
}

/// Each number that is needed and missing shuts the route, and one that is not needed is not asked for.
#[test]
fn a_time_nobody_measured_keeps_the_route_shut() {
    let fake = Fake::new(None).expect("fake");
    let whole = SPEC.routes[0].clone();
    let life = Lifetime::Expires(Duration::from_secs(30));
    let lacks = |route: &RouteSpec, end| {
        let fault = prepare(&fake, route, end).err();
        (route.unmeasured().map(Reason::as_str), fault)
    };
    let shut = Some(PrepareFault::NotMeasured);
    assert_eq!(lacks(&whole, None), (None, None));
    let mut route = whole.clone();
    route.look_age = None;
    assert_eq!(lacks(&route, None), (Some("look_age_not_measured"), shut));
    let mut route = whole.clone();
    route.reply_wait = None;
    assert_eq!(lacks(&route, None), (Some("reply_wait_not_measured"), shut));
    // A hook's answer has no reply to wait for.
    route.action = ActionKind::ReplyToHook;
    assert_eq!(route.unmeasured(), None);
    let mut route = whole.clone();
    route.time_left = None;
    assert_eq!(lacks(&route, None), (None, None));
    // An end was put in all the same: nobody knows how close to it is too close.
    assert_eq!(lacks(&route, Some(30.0)), (None, shut));
    route.lifetime = life;
    let missing = Some("time_left_not_measured");
    assert_eq!(lacks(&route, Some(30.0)), (missing, shut));
    route.time_left = whole.time_left;
    assert_eq!(lacks(&route, Some(30.0)), (None, None));
}

/// The fake's route: a look lasts five seconds, and five must be left before the end.
#[test]
fn under_the_lock_an_old_look_or_a_near_end_stops_the_act() {
    let fake = Fake::new(None).expect("fake");
    let route = SPEC.routes[0].clone();
    let (check, prepared) = prepare(&fake, &route, Some(30.0)).expect("prepared");
    let start = check.observed_at;
    let looked = |at: f64| Check {
        observed_at: after(start, at),
        ..check.clone()
    };
    let says = |look: &Check, now: f64| prepared.timing(look, after(start, now));
    for (look, now, wanted) in [
        (0.0, 0.0, Timing::Act),
        (0.0, 5.0, Timing::Act),
        (0.0, 5.5, Timing::LookAgain),
        (5.0, 5.5, Timing::Act),
        // The clock was set back: how old the look is cannot be told.
        (6.0, 5.0, Timing::LookAgain),
        (24.0, 25.0, Timing::Act),
        (24.0, 25.5, Timing::PrepareAgain),
        (0.0, 40.0, Timing::PrepareAgain),
    ] {
        assert_eq!(says(&looked(look), now), wanted, "{look} {now}");
    }
    let other = fake.check(&fake.world().stopped[1..2]).remove(0);
    assert_eq!(says(&other.expect("check"), 0.0), Timing::LookAgain);
    let mut another_stop = looked(0.0);
    another_stop.stop.index = Sequence::new(77).expect("index");
    assert_eq!(says(&another_stop, 0.0), Timing::LookAgain);
    // Without an end only the look grows old.
    let (_, waits) = prepare(&fake, &route, None).expect("prepared");
    assert_eq!(
        waits.timing(&looked(900.0), after(start, 900.0)),
        Timing::Act
    );
}

/// A turn proves a silent continuation by standing after the stop. The failed turn, an older one and one without a place do not,
/// and one of another history is not known to.
#[test]
fn a_turn_is_proof_only_after_the_stop() {
    let fake = Fake::new(None).expect("fake");
    let (_, stop, _) = scene(&fake);
    let turn = |number: u32| {
        TurnId::read(P, &format!("00000009-0000-4000-8000-{number:012x}")).expect("turn")
    };
    let at = |history: &HistoryId, more: i64| {
        Answer::Known(Position {
            history: history.clone(),
            index: Sequence::new(stop.position().index.get() + more).expect("index"),
        })
    };
    let proves = |position, named: &TurnId| {
        let end = TurnEnd {
            outcome: TurnOutcome::Completed,
            position,
            progress: Answer::Known(true),
            joined: Answer::Known(Joined::Nobody),
            ended_at: Answer::of(None, "not_said"),
            only_compacted: Answer::Known(false),
        };
        end.proves(named, &stop)
    };
    let own = &stop.position().history;
    assert!(proves(at(own, 1), &turn(1)).holds(|yes| *yes));
    for older in [0, -1] {
        assert!(proves(at(own, older), &turn(1)).holds(|yes| !*yes));
    }
    // The stop itself, whatever place it is given and also where it has none.
    let failed = TurnId::read(P, stop.failed().as_str()).expect("turn");
    for place in [at(own, 1), Answer::of(None, "not_projected")] {
        assert!(proves(place, &failed).holds(|yes| !*yes));
    }
    let unplaced = proves(Answer::of(None, "not_projected"), &turn(1));
    assert_eq!(unplaced.why_unknown(), Some(Reason::new("not_projected")));
    let another = fake.world().stopped[1].conversation.id().clone();
    let elsewhere = proves(at(&HistoryId::of(&another), 1), &turn(1));
    assert!(elsewhere.why_unknown().is_some());
}

/// One message settles it, and none does so only in a whole list. An app with no place where one could wait has none waiting.
#[test]
fn nothing_waits_only_in_a_whole_and_empty_list() {
    let fake = Fake::new(None).expect("fake");
    let world = fake.world();
    let clear = &world.stopped[0].conversation;
    let all = fake.application();
    assert!(all.nothing_waits(clear).holds(|nothing| *nothing));
    // A conversation that cannot be read may hide one.
    let unread = all.nothing_waits(&world.unreadable[0]);
    assert!(unread.why_unknown().is_some());
    let without = Application {
        pending: None,
        ..all
    };
    assert!(without.nothing_waits(clear).holds(|nothing| *nothing));
}
