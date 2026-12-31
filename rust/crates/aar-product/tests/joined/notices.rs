//! What a person is told of a conversation that nobody continues (`engine/notices.py`).
use crate::{app::*, evening::*};
use car_machine::json;
use serde_json::json;

fn asked(rig: &mut Rig, more: &str) {
    let values = format!(
        r#"{{"notifications": true, "notify_needs_you": true, "notify_needs_you_auth": true,
            "notify_needs_you_failure": true, "notify_needs_you_invalid": true, "notify_needs_you_policy": true{more}}}"#
    );
    let values = json::from_str(&values).expect("settings");
    rig.engine.apply_policy(&values, None);
}
fn told(rig: &Rig) -> usize {
    let log = rig.log.borrow();
    log.iter().filter(|one| *one == "needs_you_notice").count()
}

#[test]
fn a_sign_in_that_ran_out_is_told_once_and_never_continued() {
    told_once("auth", 401);
}

/// Codex's engine has no such reason, and a store that did not know it would open for nobody.
#[test]
fn a_missing_permission_is_told_once_and_never_continued() {
    told_once("permission", 7);
}

fn told_once(name: &str, code: u64) {
    let evening = Evening::new(name);
    let failed = Some(Error::Code(code));
    let talk = Talk::new(3, &[(EVENING - 900., None), (EVENING + 5., failed)]);
    evening.files.write(&talk);
    evening.other.replace(Some(talk));
    let mut rig = Rig::new(&evening);
    rig.tick();
    // Nobody asked to be told.
    assert_eq!(told(&rig), 0);
    asked(&mut rig, "");
    for _ in 0..3 {
        rig.tick();
    }
    assert_eq!(told(&rig), 1, "{:?}", rig.told());
    let state = evening.files.scene.root.join("state");
    drop(rig);
    let mut rig = Rig::open(&evening, state.to_str().unwrap());
    asked(&mut rig, "");
    rig.run(RESET + 600., 300.);
    assert_eq!(told(&rig), 0, "the store knows it");
    // The only record and the only send are the other conversation's.
    assert_eq!(rig.records().len(), 1);
    assert_eq!(*evening.requests.borrow(), [id(1).as_str()]);
}

#[test]
fn a_turn_that_stands_still_is_told_and_one_that_moves_is_not() {
    let evening = Evening::new("stall");
    let mut talk = Talk::new(3, &[(EVENING - 900., None)]);
    talk.push(14, EVENING + 5., "Go on.", None);
    talk.push(15, EVENING + 6., "", None);
    talk.steps.last_mut().unwrap().status = 2;
    evening.files.write(&talk);
    let list = |talk: &mut Talk, at: f64| {
        talk.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING", "last_modified_time": iso(at)});
        evening.files.put_summary(&evening.files.summaries(), talk);
    };
    list(&mut talk, EVENING + 6.);
    let mut rig = Rig::new(&evening);
    asked(&mut rig, r#", "stall_after": "m15""#);
    // The app writes its list now and then while a long command runs, and no step.
    for minute in 1..=20 {
        evening.clock.set(EVENING + 60. * f64::from(minute));
        list(&mut talk, evening.clock.get() - 30.);
        rig.tick();
    }
    assert_eq!(told(&rig), 0, "{:?}", rig.told());
    let moved = evening.clock.get() - 30.;
    evening.clock.set(moved + 899.);
    rig.tick();
    assert_eq!(told(&rig), 0);
    evening.clock.set(moved + 901.);
    rig.tick();
    rig.tick();
    assert_eq!(told(&rig), 1, "{:?}", rig.told());
}
