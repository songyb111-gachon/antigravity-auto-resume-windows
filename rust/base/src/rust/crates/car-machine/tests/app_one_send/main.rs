//! One send from the reservation to its proof, in the order `Sender` (src/traits.rs) tells, over a store in memory and a made-up
//! Codex. The runner and the scenes come from the independent second look (2026-12-23). Everything is synthetic; nothing of
//! Codex is run, and the times nobody has measured are made up.
#![allow(dead_code)]
use car_machine::app::error::*;
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::SPEC;
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::time::Duration;

mod app;
#[path = "../common/app.rs"]
mod common;
mod runner;
#[path = "../app_fit_codex/sending.rs"]
mod sending;
#[path = "../app_fit_codex/shapes.rs"]
mod shapes;
use app::{App, BEGIN};
use common::timed;
use runner::{End, Store, proven, send};
use sending::{arguments, client, marker};
use shapes::*;

const WAITS: End = End::Waits("something_waits");

fn words() -> String {
    format!("Please go on.\n\n{MARKER}")
}

fn queue(app: &App, store: &Store) -> End {
    send(app, store, &timed(QUEUE), &marker(), &words())
}

fn one_shot(app: &App, store: &Store) -> End {
    send(app, store, &timed(ONE_SHOT), &marker(), &words())
}

fn silent() -> RouteSpec {
    RouteSpec {
        words: false,
        ..timed(ONE_SHOT)
    }
}

fn silently(app: &App, store: &Store) -> End {
    send(app, store, &silent(), &Proof::Turn, "unused")
}

// ------------------------------------------------------------------------------------------------ each route goes through
#[test]
fn the_queue_route_goes_through() {
    let (app, store) = (App::new("loaded"), Store::default());
    assert_eq!(queue(&app, &store), End::Proven);
    assert_eq!((app.acts(), store.reservations.get()), (1, 1));
    let line = arguments(&app.did.borrow()[0].text);
    let to = app.conversation.id().as_str();
    let message = format!("--message={}", words());
    assert_eq!(line, ["queue", "--thread", to, &message]);
    assert_eq!(store.open.get(), None);
}

/// The Codex core has no number for the age of the last look, so its own tables send nothing until one is measured.
#[test]
fn a_route_without_a_measured_look_age_sends_nothing() {
    let (app, store) = (App::new("loaded"), Store::default());
    let end = send(&app, &store, &QUEUE, &marker(), &words());
    assert_eq!((end, app.acts()), (End::Waits("not_prepared"), 0));
    assert_eq!(store.open.get(), None);
    let missing = Some(Reason::new("look_age_not_measured"));
    assert_eq!([QUEUE.unmeasured(), ONE_SHOT.unmeasured()], [missing; 2]);
    assert_eq!(timed(QUEUE).unmeasured(), None);
}

#[test]
fn a_second_codex_home_is_the_one_the_program_works_on() {
    let scope = Scope {
        surface: SurfaceId::lit("desktop"),
        root: SPEC.identities.root(&"a".repeat(64)).unwrap(),
    };
    let there = Conversation::new(scope, conversation(1).id().clone()).unwrap();
    let app = App::of(there, "loaded", "D:\\second");
    assert_eq!(queue(&app, &Store::default()), End::Proven);
    assert_eq!(app.did.borrow()[0].home.as_deref(), Some("D:\\second"));
}

/// `prepare` opens a helper and resumes the thread in it before the last look (headless.rs). From then on
/// we hold the conversation ourselves: that is nobody's, as Codex's "ours" is. Where the part cannot tell whose the holder is,
/// or it is another session, nothing is sent and the helper goes.
#[test]
fn a_helper_of_our_own_does_not_shut_out_its_own_turn() {
    for (proof, words) in [(marker(), words()), (client(), "Please go on.".to_owned())] {
        let app = App::closed(turn(5));
        let end = send(&app, &Store::default(), &timed(ONE_SHOT), &proof, &words);
        assert_eq!((end, app.acts()), (End::Proven, 1));
        assert_eq!(
            app.helpers.get(),
            1,
            "a used helper stays until its turn ends"
        );
    }
    for (holder, why) in [("unknown", "not_known_stopped"), ("session", "not_open")] {
        let mut app = App::closed(turn(5));
        app.ours = holder;
        let end = one_shot(&app, &Store::default());
        assert_eq!((end, app.acts()), (End::Waits(why), 0));
        assert_eq!(app.helpers.get(), 0);
    }
}

#[test]
fn a_silent_continuation_goes_through_by_the_turn_it_names() {
    let app = App::closed(turn(5));
    let end = silently(&app, &Store::default());
    assert_eq!((end, app.acts()), (End::Proven, 1));
    let sent = app.did.borrow()[0].text.clone();
    assert!(sent.contains(r#""input":[]"#) && !sent.contains(MARKER));
}

// ----------------------------------------------------------------------------------------------------- 3. what waits
/// The last look of the Codex core also asks what waits (`foreign_queued` and `marker_presence`,
/// car-engine/src/delivery.rs:135-148). A list that is not whole may miss one.
#[test]
fn what_waits_in_the_app_holds_a_send_back() {
    for ours in [false, true] {
        let app = App::new("loaded");
        let item = queued(&app.conversation, 7, ours);
        app.waiting.replace(vec![item]);
        let store = Store::default();
        assert_eq!((queue(&app, &store), app.acts()), (WAITS, 0));
        // Once it is gone, the same send goes through.
        app.waiting.replace(Vec::new());
        assert_eq!((queue(&app, &store), app.acts()), (End::Proven, 1));
    }
    let app = App::new("loaded");
    app.waiting_unread.set(true);
    assert_eq!((queue(&app, &Store::default()), app.acts()), (WAITS, 0));
}

#[test]
fn a_stop_that_is_over_at_the_last_look_is_not_continued() {
    let (app, store) = (App::new("loaded"), Store::default());
    app.person_at.set(BEGIN + 2.0);
    assert_eq!((queue(&app, &store), app.acts()), (End::Over, 0));
    assert_eq!(store.open.get(), None);
}

// ----------------------------------------------------------------------------------------------------- 4. under the lock
/// The store may wait ten seconds for its lock. A person's turn that began meanwhile is seen, because the look has grown old and
/// is made again; without one the send goes through, and nothing is prepared twice.
#[test]
fn a_late_lock_looks_once_more() {
    for (person, wanted) in [(true, (End::Over, 0)), (false, (End::Proven, 1))] {
        let (app, store) = (App::new("loaded"), Store::default());
        store.lock_waits.replace(vec![10.0]);
        if person {
            app.person_at.set(BEGIN + 7.0);
        }
        assert_eq!((queue(&app, &store), app.acts()), wanted);
        assert_eq!(store.reservations.get(), 1);
    }
    // A lock that is late every time ends in a reason to wait.
    let (app, store) = (App::closed(turn(5)), Store::default());
    store.lock_waits.replace(vec![10.0; 99]);
    let end = one_shot(&app, &store);
    assert_eq!((end, app.acts()), (End::Waits("no_time"), 0));
    assert_eq!((app.helpers.get(), store.open.get()), (0, None));
}

/// A request with an end: the lock comes when two seconds are left, so nothing is written and it is prepared once more under the
/// same reservation.
#[test]
fn a_request_that_is_nearly_over_under_the_lock_is_prepared_again() {
    let route = RouteSpec {
        lifetime: Lifetime::Expires(Duration::from_secs(30)),
        ..timed(QUEUE)
    };
    let (app, store) = (App::new("loaded"), Store::default());
    store.lock_waits.replace(vec![25.0, 0.0]);
    let end = send(&app, &store, &route, &marker(), &words());
    assert_eq!((end, app.acts()), (End::Proven, 1));
    assert_eq!(store.reservations.get(), 1);
}

#[test]
fn a_pause_between_prepare_and_the_lock_stops_it() {
    let (app, store) = (App::new("loaded"), Store::default());
    store.pause_at.set(Some(BEGIN + 3.5));
    assert_eq!((queue(&app, &store), app.acts()), (End::NotAllowed, 0));
    assert_eq!(store.open.get(), None);
}

/// A Pause, a stop that is over, a message that waits: each ends after the helper was opened, and the app has to be able to open
/// the conversation again.
#[test]
fn a_helper_that_was_not_used_is_closed() {
    type Turn = fn(&App, &Store);
    let ways: [(Turn, End); 3] = [
        (
            |_, store| store.pause_at.set(Some(BEGIN + 3.5)),
            End::NotAllowed,
        ),
        (|app, _| app.person_at.set(BEGIN + 2.0), End::Over),
        (|app, _| app.waiting_unread.set(true), WAITS),
    ];
    for (turn_out, wanted) in ways {
        let (app, store) = (App::closed(turn(5)), Store::default());
        turn_out(&app, &store);
        assert_eq!((one_shot(&app, &store), app.acts()), (wanted, 0));
        assert_eq!(app.helpers.get(), 0);
    }
}

// ----------------------------------------------------------------------------------------------------- 5. the reply
#[test]
fn a_reply_that_never_comes_is_unclear_and_keeps_the_reservation() {
    let mut app = App::closed(turn(5));
    app.answers = None;
    let store = Store::default();
    assert_eq!(silently(&app, &store), End::Unclear);
    assert_eq!(silently(&app, &store), End::NotAllowed);
    assert_eq!((app.acts(), app.helpers.get()), (1, 1));
    // With a marker the history proves it all the same.
    let mut app = App::new("loaded");
    app.answers = None;
    assert_eq!(queue(&app, &Store::default()), End::Proven);
}

/// `turn/start` is answered within 25 seconds or not at all (`RECEIVE_SECONDS`).
#[test]
fn a_reply_is_waited_for_as_long_as_the_route_says() {
    for (takes, wanted) in [(25.0, End::Proven), (26.0, End::Unclear)] {
        let app = App::closed(turn(5));
        app.takes.set(takes);
        assert_eq!(silently(&app, &Store::default()), wanted);
        assert!(app.clock.get() < BEGIN + 40.0);
    }
}

// ----------------------------------------------------------------------------------------------------- `Proof::Turn`
#[test]
fn a_receipt_that_names_the_failed_turn_or_an_old_one_is_no_proof() {
    for (named, wanted) in [(1, End::Unclear), (9, End::Unclear), (5, End::Proven)] {
        let app = App::closed(turn(named));
        assert_eq!(silently(&app, &Store::default()), wanted, "{named}");
    }
}

/// Being the newest event is not asked for: a person who goes on takes nothing away. A turn that has no place yet is proof as soon
/// as it has one.
#[test]
fn a_silent_turn_stays_proof_after_a_person_went_on() {
    let app = App::closed(turn(5));
    app.placed.set(false);
    assert_eq!(silently(&app, &Store::default()), End::Unclear);
    let began = Answer::Known(Receipt::Began(turn(5)));
    let now = || proven(&app, &silent(), &Proof::Turn, &began);
    assert!(!now());
    app.placed.set(true);
    assert!(now());
    app.went_on.set(true);
    assert!(now());
    let taken = Answer::Known(Receipt::Accepted(None));
    assert!(!proven(&app, &silent(), &Proof::Turn, &taken));
}

// ----------------------------------------------------------------------------------------------------- beside the order
/// The clock may only be asked after the part has looked. One that was read before refuses every honest answer: it is loud, and
/// it allows nothing.
#[test]
fn a_clock_read_too_early_refuses_and_never_allows() {
    let app = App::new("loaded");
    let request = CheckRequest {
        conversation: app.conversation.clone(),
        stop: app.stop.anchor(),
        not_older_than: app.now(),
    };
    let early = app.now();
    let answer = check(&app, std::slice::from_ref(&request), || early).remove(0);
    assert_eq!(answer.err().map(|f| f.reason), Some(Reason::FROM_LATER));
    assert!(check(&app, &[request], || app.now()).remove(0).is_ok());
}

/// A person's turn whose first row is not written yet: only `running` knows of it, and the route is shut.
#[test]
fn a_turn_that_only_running_knows_of_is_held_back_by_the_route() {
    let app = App::new("loaded");
    let row = stopped("usage_limit");
    let quiet = look(&app.conversation, Some(&row), "loaded", Later::Nothing);
    assert!(quiet.open_to(QUEUE.owner).holds(|yes| *yes));
    let look = Check {
        running: Answer::Known(true),
        ..quiet
    };
    assert!(look.still_stopped().holds(|yes| *yes));
    assert!(look.open_to(QUEUE.owner).holds(|yes| !*yes));
}

/// `fits` (src/traits/send.rs) asks the route whether it has words.
#[test]
fn a_route_with_words_is_never_silent_and_a_silent_one_has_none() {
    let app = App::new("loaded");
    let row = stopped("usage_limit");
    let look = look(&app.conversation, Some(&row), "notLoaded", Later::Nothing);
    let own = RecordId::read(&"a".repeat(64)).unwrap();
    let make = |route: &RouteSpec, shaped_for: &RouteSpec, proof: &Proof, cause| {
        let shape = if shaped_for.words {
            marker()
        } else {
            Proof::Turn
        };
        let act = sending::one_shot(&look, &app.stop, shaped_for, &shape).unwrap();
        let request = PrepareRequest {
            check: &look,
            cause,
            route,
            proof,
            reserved_at: app.now(),
            not_before: app.now(),
            now: app.now(),
        };
        Prepared::new(&request, act.act().clone(), None, None).err()
    };
    let (loud, stop) = (timed(ONE_SHOT), Cause::Stop(&app.stop));
    let places = Some(PrepareFault::Places);
    assert_eq!(make(&loud, &silent(), &Proof::Turn, stop), places);
    assert_eq!(make(&silent(), &loud, &marker(), stop), places);
    assert_eq!(make(&silent(), &silent(), &Proof::Turn, stop), None);
    assert_eq!(make(&loud, &loud, &marker(), stop), None);
    // A turn is proof by its place after a stop. A message of the edition's own has none, so it needs words.
    assert_eq!(
        make(&silent(), &silent(), &Proof::Turn, Cause::Own(&own)),
        places
    );
    assert_eq!(make(&loud, &loud, &marker(), Cause::Own(&own)), None);
}
