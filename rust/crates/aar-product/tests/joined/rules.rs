//! What the Python decides about the two pools and about records it wrote itself, asked of the joined engine.
use crate::{app::*, evening::*};
use car_machine::json::Value;

fn sent(rig: &Rig) -> usize {
    rig.evening.sent.borrow().len()
}
fn story(rig: &Rig) -> String {
    let rows = rig.records();
    let rows = rows
        .iter()
        .map(|row| (text(row, "state"), text(row, "last_error")));
    format!("{:?} {:?}", rows.collect::<Vec<_>>(), rig.told())
}

/// An error that names a model nobody knows says of no pool that it is used up. The conversation's own pool is no
/// substitute: what stopped may be the other one (`pools.pool_ready`: "unknown_blocked_pool").
#[test]
fn a_stop_of_an_unknown_pool_is_never_continued() {
    let evening = Evening::new("no-pool");
    let mut talk = Talk::new(3, &[(EVENING - 900., None)]);
    talk.turn(
        EVENING + 5.,
        "Go on.",
        Some(Error::Limit("a-model-nobody-knows", RESET)),
    );
    evening.files.write(&talk);
    evening.other.replace(Some(talk));
    let mut rig = Rig::new(&evening);
    rig.tick();
    assert_eq!(rig.records().len(), 2, "{}", story(&rig));
    for delta in [60., 120., 300., 600., 3600., 7200.] {
        evening.clock.set(RESET + delta);
        rig.tick();
    }
    let asked = evening.requests.borrow();
    assert_eq!(*asked, [id(1).as_str()], "{}", story(&rig));
}

/// 0.1.0 to 0.1.4 wrote when a turn stopped into `completed_at` and made the record's id from the time of the person's
/// message (`errors.identify`). After pause and resume the stop lies before the scan's window, so only the record tells of it.
#[test]
fn a_record_of_the_python_program_is_still_the_same_stop_after_a_pause() {
    for python in [false, true] {
        let evening = Evening::new("python-record");
        let mut rig = Rig::new(&evening);
        rig.tick();
        assert_eq!(rig.state(), "waiting_reset");
        drop(rig);
        if python {
            let file = evening.files.scene.root.join("state/state.sqlite");
            let db = rusqlite::Connection::open(file).unwrap();
            let changed = db
                .execute(
                    "UPDATE interruptions SET completed_at = ?1",
                    [EVENING + 2.0],
                )
                .unwrap();
            assert_eq!(changed, 1);
        }
        let mut rig = Rig::new(&evening);
        // Longer than the scan looks back (6 hours).
        let back = EVENING + 8. * 3600.;
        rig.store.set_enabled(false, EVENING + 100.).unwrap();
        rig.store.set_enabled(true, back).unwrap();
        for delta in [60., 120., 300., 600.] {
            evening.clock.set(back + delta);
            rig.tick();
        }
        assert_eq!(sent(&rig), 1, "{python}: {}", story(&rig));
        assert_eq!(rig.state(), "recovered", "{python}: {}", story(&rig));
    }
}

/// A passing error after the pool's last limit: the quota was there again for it, whatever that limit's reset says, so
/// the live reading decides and not a reset two hours away (`livequota._failed_since_stop`).
#[test]
fn a_passing_error_after_a_limit_needs_only_a_live_reading() {
    let evening = Evening::new("since-stop");
    let mut talk = Talk::new(3, &[(EVENING - 900., None)]);
    talk.turn(EVENING + 30., "Go on.", Some(Error::Server(GEMINI)));
    evening.files.write(&talk);
    evening.other.replace(Some(talk));
    evening.lifted.set(true);
    let mut rig = Rig::new(&evening);
    rig.tick();
    assert_eq!(rig.records().len(), 2, "{}", story(&rig));
    let mut at = EVENING + 60.;
    while at < RESET - 60. {
        at += 60.;
        evening.clock.set(at);
        rig.tick();
    }
    let asked = evening.requests.borrow().clone();
    assert_eq!(asked, [id(3).as_str()], "{}", story(&rig));
    let waits = rig
        .records()
        .iter()
        .filter(|row| row.get("state") == Some(&Value::from("waiting_reset")))
        .count();
    assert_eq!(waits, 1, "the limit itself waits: {}", story(&rig));
}

/// The person edits the message that stopped and tries again: the app takes the same step numbers, and the new turn stops as
/// well. The old wait is over, the new stop is continued once (`errors.identify` goes by the time of the message).
#[test]
fn a_message_tried_again_that_stops_again_is_one_wait() {
    tried_again(true);
}

/// The same with the key the shipped engine has.
#[test]
#[ignore = "the shared store's `owns_record` takes two attempts of one turn for one stop told by two watchers"]
fn a_message_tried_again_is_one_wait_with_the_folders_key() {
    tried_again(false);
}

fn tried_again(keyless: bool) {
    for watched in [true, false] {
        let evening = Evening::new("tried-again");
        evening.keyless.set(keyless);
        let mut rig = Rig::new(&evening);
        rig.tick();
        assert_eq!(rig.state(), "waiting_reset");
        let mut talk = evening.talk.borrow().clone();
        talk.steps.truncate(2);
        talk.turn(
            EVENING + 600.,
            "Asked in other words.",
            Some(Error::Limit(GEMINI, RESET)),
        );
        let files = &evening.files;
        files
            .steps(&talk.id)
            .execute("DELETE FROM steps WHERE idx >= 2", [])
            .unwrap();
        files.put_steps(&files.steps(&talk.id), &talk.steps[2..]);
        std::fs::write(files.transcript(&talk.id), []).unwrap();
        files.put_lines(&talk, &talk.steps);
        files.put_summary(&files.summaries(), &talk);
        evening.talk.replace(talk);
        if watched {
            evening.clock.set(EVENING + 660.);
            rig.tick();
        } else {
            drop(rig);
            rig = Rig::new(&evening);
        }
        for delta in [60., 120., 180., 300., 600., 1200., 3600., 7200.] {
            evening.clock.set(RESET + delta);
            rig.tick();
        }
        assert_eq!(sent(&rig), 1, "{watched}: {}", story(&rig));
        assert_eq!(
            evening.requests.borrow().len(),
            1,
            "{watched}: {}",
            story(&rig)
        );
    }
}
