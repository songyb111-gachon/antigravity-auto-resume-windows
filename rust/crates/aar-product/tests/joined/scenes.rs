use crate::{app::*, evening::*};
use app_contract::{
    ids::TurnId,
    traits::{HistoryRequest, Reader},
};
use serde_json::json;

fn stopped(name: &str) -> Rig {
    let evening = Evening::new(name);
    let mut rig = Rig::new(&evening);
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    rig
}

fn at(rig: &mut Rig, time: f64) {
    rig.evening.clock.set(time);
    rig.tick();
}

fn after(rig: &mut Rig) {
    for delta in [60., 90., 120., 180., 300., 600.] {
        at(rig, RESET + delta);
    }
}

fn report(rig: &Rig) -> Vec<(String, String)> {
    rig.records()
        .iter()
        .map(|row| (text(row, "state"), text(row, "last_error")))
        .collect()
}

#[test]
fn the_one_route_is_the_desktop_relay_and_it_is_open() {
    let evening = Evening::new("open");
    let parts = evening.parts();
    let [route] = parts.spec.routes else {
        panic!("one desktop route")
    };
    assert_eq!(route.reply_wait.unwrap().as_secs(), 50);
    // A last look is never older than a request may still live, or a slow one could never be sent.
    let (age, left) = (route.look_age.unwrap(), route.time_left.unwrap());
    assert!(age + left <= std::time::Duration::from_secs(30));
    assert_eq!(route.surface.as_str(), "desktop");
    parts.app.with(&mut |app| {
        assert!(app.reader.is_some() && app.activity.is_some());
        assert!(app.sender.is_some() && app.meter.is_some());
    });
    let (source, backend) = aar_product::joined(parts).unwrap();
    assert_eq!(source.0.shut(), None);
    assert!(std::rc::Rc::ptr_eq(&source.0, &backend.0));
}

#[test]
fn next_limit_waits_for_its_own_reset() {
    let mut rig = stopped("second-reset");
    rig.evening.relay.set(Relay::StopsAgain);
    after(&mut rig);
    assert_eq!(rig.evening.sent.borrow().len(), 1, "{:?}", report(&rig));
    let Some(Error::Limit(_, next)) = rig.evening.talk.borrow().steps.last().unwrap().error else {
        panic!()
    };
    rig.evening.relay.set(Relay::Sends);
    at(&mut rig, next - 1.);
    assert_eq!(rig.evening.requests.borrow().len(), 1);
    for delta in [60., 120., 180., 300., 600.] {
        at(&mut rig, next + delta);
    }
    assert_eq!(
        rig.evening.sent.borrow().len(),
        2,
        "{:?} {:?}",
        report(&rig),
        rig.told()
    );
    assert_eq!(rig.records().len(), 2);
    assert!(report(&rig).iter().any(|(state, _)| state == "recovered"));
}

#[test]
fn immediate_failure_did_no_work() {
    let mut rig = stopped("failed");
    rig.evening.relay.set(Relay::Fails);
    at(&mut rig, RESET + 60.);
    rig.evening.relay.set(Relay::Sends);
    let app = &rig.evening.files;
    let talk = rig.evening.talk.borrow().clone();
    let end = app
        .desktop()
        .history(&HistoryRequest {
            proof: None,
            conversation: talk.conversation(),
            after: anchor(&talk.id, 3),
            outcome_of: TurnId::read(P, event(&talk.id, 4).as_str()),
        })
        .unwrap()
        .outcome;
    assert!(end.holds(|turn| turn.progress.holds(|did| !did)), "{end:?}");
    for delta in [90., 120., 180., 300., 600., 1200., 1800.] {
        at(&mut rig, RESET + delta);
    }
    // engine/outcome.py:79-93 registers the new failure separately.
    assert!(
        report(&rig).contains(&("recovery_turn_failed".into(), "turn_failed".into())),
        "{:?}",
        report(&rig)
    );
    assert_eq!(
        rig.evening.sent.borrow().len(),
        2,
        "{:?} {:?}",
        report(&rig),
        rig.told()
    );
}

#[test]
fn no_heartbeat_no_publication() {
    let mut rig = stopped("off");
    rig.evening.beats.set(false);
    after(&mut rig);
    assert!(rig.evening.requests.borrow().is_empty());
}

#[test]
fn no_reading_after_a_written_reset() {
    let mut rig = stopped("unread");
    rig.evening.left.set(None);
    after(&mut rig);
    // usage.py:73-86 and livequota.py:40-52,71-76 allow the written reset.
    assert_eq!(
        rig.evening.sent.borrow().len(),
        1,
        "{:?} {:?}",
        report(&rig),
        rig.told()
    );
}

#[test]
fn exhausted_live_reading_beats_a_passed_reset() {
    let mut rig = stopped("empty");
    rig.evening.left.set(Some(0.));
    after(&mut rig);
    assert!(rig.evening.requests.borrow().is_empty());
}

#[test]
fn refusal_never_delivers() {
    let mut rig = stopped("refused-before-launch");
    rig.evening.relay.set(Relay::Refuses);
    at(&mut rig, RESET + 60.);
    // Python engine/delivery.py:214-230 retries a proven non-start.
    // A new request is possible, but the relay never wrote a conversation turn.
    assert_eq!(rig.state(), "waiting_retry");
    for delta in [90., 120., 180., 300., 600.] {
        at(&mut rig, RESET + delta);
    }
    assert!(!rig.evening.requests.borrow().is_empty());
    assert!(rig.evening.sent.borrow().is_empty());
}

/// While 0.1.4's relay still runs beside this watcher, its refusal keeps the wait as it did under 0.1.4, and a request it
/// never answered stays "perhaps sent" (`relay::watcher::confirmed`).
#[test]
fn a_relay_of_the_python_version_refuses_and_the_wait_goes_on() {
    let mut rig = stopped("old-relay");
    rig.evening.old.set(true);
    rig.evening.relay.set(Relay::Refuses);
    at(&mut rig, RESET + 60.);
    assert_eq!(rig.state(), "waiting_retry", "{:?}", report(&rig));
    rig.evening.relay.set(Relay::Sends);
    for delta in [180., 600., 1200., 1800., 7200.] {
        at(&mut rig, RESET + delta);
    }
    assert_eq!(rig.evening.sent.borrow().len(), 1);
    assert_eq!(rig.state(), "recovered");

    let mut rig = stopped("old-relay-silent");
    rig.evening.old.set(true);
    rig.evening.relay.set(Relay::Silent);
    at(&mut rig, RESET + 60.);
    assert_eq!(rig.state(), "submission_unknown");
}

/// The relay's program can be stuck behind a living heartbeat. The marker is ours, so nothing was sent and nothing will be:
/// the conversation is still waited for, and continued once when the relay is back (`relay.request_send`: "withdrawn").
#[test]
fn a_request_nobody_took_is_taken_back_and_tried_again() {
    let mut rig = stopped("silent");
    rig.evening.relay.set(Relay::Silent);
    at(&mut rig, RESET + 60.);
    assert_eq!(rig.evening.requests.borrow().len(), 1);
    assert_eq!(rig.state(), "waiting_retry", "{:?}", report(&rig));
    let relay = rig.evening.files.scene.root.join("relay");
    let count = |folder: &str| std::fs::read_dir(relay.join(folder)).unwrap().count();
    let left = [
        app_antigravity::relay::document::ROUTED,
        app_antigravity::relay::document::LEGACY,
    ];
    assert!(
        left.iter()
            .all(|drop| !relay.join(drop).is_dir() || count(drop) == 0)
    );
    assert_eq!(count("claims"), 1, "its name can never be used");
    rig.evening.relay.set(Relay::Sends);
    for delta in [180., 300., 600., 1200., 1800., 3600.] {
        at(&mut rig, RESET + delta);
    }
    assert_eq!(rig.evening.sent.borrow().len(), 1, "{:?}", report(&rig));
    assert_eq!(rig.state(), "recovered");
}

#[test]
fn lost_answer_after_write_is_not_permission_to_send_again() {
    let mut rig = stopped("lost");
    rig.evening.relay.set(Relay::Lost);
    after(&mut rig);
    at(&mut rig, RESET + 7200.);
    assert_eq!(rig.evening.requests.borrow().len(), 1);
    assert_eq!(rig.evening.sent.borrow().len(), 1);
}

#[test]
fn person_continued_before_reset() {
    let mut rig = stopped("person");
    rig.evening.arrives("I have another question.", None);
    after(&mut rig);
    assert!(rig.evening.requests.borrow().is_empty());
}

#[test]
fn editing_replaces_the_stopped_history() {
    let mut rig = stopped("edited");
    let mut talk = rig.evening.talk.borrow().clone();
    talk.steps.truncate(2);
    talk.turn(EVENING + 60., "Revised question", None);
    let files = &rig.evening.files;
    files
        .steps(&talk.id)
        .execute("DELETE FROM steps WHERE idx >= 2", [])
        .unwrap();
    files.put_steps(&files.steps(&talk.id), &talk.steps[2..]);
    std::fs::write(files.transcript(&talk.id), []).unwrap();
    files.put_lines(&talk, &talk.steps);
    files.put_summary(&files.summaries(), &talk);
    after(&mut rig);
    assert!(rig.evening.requests.borrow().is_empty());
}

#[test]
fn independent_pools_in_one_evening() {
    let evening = Evening::new("both");
    let second = Talk::new(
        2,
        &[
            (EVENING - 900., None),
            (EVENING + 5., Some(Error::Limit(CLAUDE, OTHER_RESET))),
        ],
    );
    evening.files.write(&second);
    evening.other.replace(Some(second));
    let mut rig = Rig::new(&evening);
    rig.tick();
    assert_eq!(rig.records().len(), 2);
    after(&mut rig);
    at(&mut rig, OTHER_RESET - 1.);
    assert_eq!(
        *evening.requests.borrow(),
        [id(1).as_str()],
        "{:?}",
        report(&rig)
    );
    for delta in [60., 120., 240., 600.] {
        at(&mut rig, OTHER_RESET + delta);
    }
    assert_eq!(
        *evening.requests.borrow(),
        [id(1).as_str(), id(2).as_str()],
        "{:?}",
        report(&rig)
    );
    assert!(report(&rig).iter().all(|(state, _)| state == "recovered"));
}

#[test]
fn restart_after_claim_before_answer() {
    let mut rig = stopped("restart");
    let evening = rig.evening.clone();
    evening.relay.set(Relay::Crash);
    at(&mut rig, RESET + 60.);
    assert!(
        evening
            .files
            .scene
            .root
            .join("restart/state.sqlite")
            .is_file()
    );
    drop(rig);
    evening.relay.set(Relay::Sends);
    let mut restarted = Rig::open(&evening, "restart");
    assert_eq!(restarted.records().len(), 1);
    restarted.tick();
    at(&mut restarted, RESET + 120.);
    assert_eq!(evening.requests.borrow().len(), 1);
    evening.arrives(&evening.sent.borrow()[0], None);
    at(&mut restarted, RESET + 600.);
    at(&mut restarted, RESET + 7200.);
    assert_eq!(evening.requests.borrow().len(), 1);
}

#[test]
fn running_turn_is_left_alone() {
    let mut rig = stopped("busy");
    let mut talk = rig.evening.talk.borrow().clone();
    talk.over = json!({"status":"CASCADE_RUN_STATUS_RUNNING"});
    rig.evening
        .files
        .put_summary(&rig.evening.files.summaries(), &talk);
    after(&mut rig);
    assert!(rig.evening.requests.borrow().is_empty());
}

/// The desktop lists a conversation of `agy` without its history, and with it once the person opened it there
/// (`source._counted_elsewhere`). Only the second one can have stopped in the desktop, and it is continued like any other.
#[test]
fn a_conversation_that_began_in_agy_is_continued_only_where_the_desktop_has_its_history() {
    let mut rig = stopped("cli-origin");
    let mut talk = rig.evening.talk.borrow().clone();
    talk.over = json!({"source":"CORTEX_TRAJECTORY_SOURCE_CLI"});
    let files = &rig.evening.files;
    files.put_summary(&files.summaries(), &talk);
    after(&mut rig);
    assert_eq!(rig.evening.sent.borrow().len(), 1, "{:?}", report(&rig));

    let evening = Evening::new("cli-only");
    let mut only = Talk::stopped(2);
    only.over = json!({"source":"CORTEX_TRAJECTORY_SOURCE_CLI"});
    evening.files.put_summary(&evening.files.summaries(), &only);
    let mut rig = Rig::new(&evening);
    rig.tick();
    after(&mut rig);
    assert_eq!(
        rig.records().len(),
        1,
        "the other conversation's: {:?}",
        report(&rig)
    );
    assert!(
        evening
            .requests
            .borrow()
            .iter()
            .all(|to| to == id(1).as_str())
    );
}
