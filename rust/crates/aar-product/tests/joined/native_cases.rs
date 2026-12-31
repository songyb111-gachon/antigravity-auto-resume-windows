use super::*;

// run_relay.py:243-277 and engine/delivery.py:207-213 queue a successful
// child. engine/reconcile.py:84-98,299-325 checks its one marker against the conversation.
#[test]
fn reset_to_receipt_to_recovered() {
    let mut rig = start(Scene::Send);
    later(&mut rig);
    assert_eq!(rig.state(), "recovered");
    let e = &rig.evening;
    assert_eq!(e.sent.borrow().len(), 1);
    let marker = text(&rig.records()[0], "marker");
    let transcript = fs::read_to_string(e.files.transcript(&id(1))).unwrap();
    assert_eq!(transcript.matches(&marker).count(), 1);
    assert!(e.files.scene.names("results").is_empty());
}

// store/claims.py:64-79 and engine/delivery.py:214-230 keep the wait
// on refusal unless Cancel won. source.py:883-897 rejects a later turn.
macro_rules! refused {
    ($name:ident, $scene:ident, $state:literal) => {
        #[test]
        fn $name() {
            let rig = start(Scene::$scene);
            assert!(rig.evening.sent.borrow().is_empty());
            assert_eq!(rig.state(), $state);
        }
    };
}

// transport.py:160-161 and states.py:170-181 poll after an elapsed reset
// without consuming a launch retry when final consent was withdrawn.
refused!(pause, Pause, "waiting_poll");
refused!(switch_off, Off, "waiting_poll");
refused!(observe_only, Observe, "waiting_poll");
refused!(cancel, Cancel, "cancelled");

#[test]
fn person_writes_between_request_and_take() {
    let mut rig = start(Scene::Person);
    assert_eq!(rig.state(), "waiting_retry");
    later(&mut rig);
    assert_eq!(rig.state(), "superseded_by_user");
    assert!(rig.evening.sent.borrow().is_empty());
}

// run_relay.py:223-231 and relay.py:249-270 leave a taken request
// without a receipt uncertain. engine/delivery.py:231-237 forbids a retry.
#[test]
fn death_either_side_of_spawn_keeps_the_claim() {
    for scene in [Scene::Before, Scene::After] {
        let mut rig = start(scene);
        assert_eq!(rig.state(), "submission_unknown");
        later(&mut rig);
        assert_eq!(rig.evening.requests.borrow().len(), 1);
        assert_eq!(
            rig.evening.sent.borrow().len(),
            usize::from(scene == Scene::After)
        );
    }
}

// run_relay.py:301-331 serializes competing takes and copies by rename
// and request ID. The reservation marker also survives a new request ID.
#[test]
fn one_start_for_two_relays_or_two_copies() {
    for scene in [Scene::Race, Scene::Replay] {
        let mut rig = start(scene);
        later(&mut rig);
        assert_eq!(rig.evening.sent.borrow().len(), 1);
        assert_eq!(rig.state(), "recovered");
    }
}

// relay.py:127-164 checks identity, home and time. source.py:892 checks
// the pool. Standard transport never selects a model. Check it again here.
refused!(old_generation, Older, "waiting_retry");
refused!(expired, Expired, "waiting_retry");
refused!(named_model, Model, "waiting_retry");
refused!(unverified_advanced_model, Advanced, "waiting_retry");
refused!(index_names_a_plug, PlugIndex, "waiting_poll");
refused!(wrong_folder, WrongFolder, "waiting_poll");
refused!(wrong_pool, Pool, "waiting_retry");
refused!(different_turn, ChangedTurn, "waiting_retry");
refused!(plug_conflict, PlugConflict, "waiting_poll");
refused!(missing_pool, MissingPool, "waiting_retry");

#[test]
fn other_home_or_conversation() {
    for scene in [Scene::Home, Scene::WrongThread] {
        assert!(start(scene).evening.sent.borrow().is_empty());
    }
}

// A watcher in Python keeps no index of open reservations, and an old conversation keeps every recovery it had
// (run_relay.py:213-219 counts neither).
#[test]
fn claims_of_a_python_watcher_and_of_a_long_life() {
    for scene in [Scene::Owner, Scene::NoIndex, Scene::LongLife] {
        assert_eq!(start(scene).evening.sent.borrow().len(), 1, "{scene:?}");
    }
}

// store/session.py:68's ten-second SQLite wait admits one second but
// refuses thirty. run_relay.py:247-268 releases before the child wait.
#[test]
fn short_writer() {
    assert_eq!(start(Scene::Short).evening.sent.borrow().len(), 1);
}
#[test]
fn long_writer() {
    assert!(start(Scene::Long).evening.sent.borrow().is_empty());
}

// store/claims.py:64-79 serializes consent per claim, across both conversations.
#[test]
fn fifty_contests_leave_one_send_each() {
    let mut rig = start(Scene::Contend);
    later(&mut rig);
    assert_eq!(rig.records().len(), 2);
    assert!(
        rig.records()
            .iter()
            .all(|r| text(r, "state") == "recovered")
    );
    assert_eq!(rig.evening.sent.borrow().len(), 2);
    assert_eq!(rig.evening.requests.borrow().len(), 2);
}
