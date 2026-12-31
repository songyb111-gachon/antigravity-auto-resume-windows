//! Stop and send across a watcher restart. Only the scratch state is real.
use car_adv_machine::vocabulary::ContinuationKind;
use car_adv_policy::registry;
use car_adv_store::state::AdvancedState;
use car_config::Paths;
use car_machine::json::Value;
use std::path::Path;
use std::sync::Arc;

const THREAD: &str = "11111111-1111-4111-8111-111111111111";
const NOW: u64 = 1_800_000_000;

#[derive(Debug)]
struct Scratch;
impl car_config::Links for Scratch {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}
impl car_adv_store::state::seam::Tokens for Scratch {
    fn hex(&self, count: usize) -> String {
        "ab".repeat(count)
    }
}

struct Home(AdvancedState, std::path::PathBuf);
impl Home {
    fn new(case: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("car-hunt-{case}-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        Self::at(folder)
    }
    fn at(folder: std::path::PathBuf) -> Self {
        let root = folder.to_str().unwrap();
        let paths = Paths::new(
            Some(root),
            root,
            &|_| None,
            car_config::Os::here(false, Arc::new(Scratch)),
        )
        .unwrap();
        Self(
            AdvancedState::new(
                paths,
                Arc::new(registry::shipped(false).unwrap()),
                Box::new(|| NOW as f64),
                Arc::new(Scratch),
            ),
            folder,
        )
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        self.0.close();
        std::fs::remove_dir_all(&self.1).unwrap();
    }
}

fn add(state: &AdvancedState, key: &Value, capability: &str, kind: ContinuationKind) -> bool {
    state
        .add_continuation(
            key,
            &capability.into(),
            &kind.as_str().into(),
            &THREAD.into(),
            &"Continue.".into(),
            &42.into(),
            &300.into(),
            &Value::Null,
        )
        .unwrap()
}

#[test]
fn stopping_keep_going_leaves_nothing_to_send_on_restart() {
    let home = Home::new("stop");
    let state = &home.0;
    let key = Value::from("a".repeat(64));
    state
        .set_keep_going(&THREAD.into(), &1.into(), &Value::Null)
        .unwrap();
    assert!(add(state, &key, "keep_going", ContinuationKind::KeepGoing));
    state
        .stop_keep_going(&"by_person".into(), &THREAD.into(), &Value::Null)
        .unwrap();
    state.close();
    assert!(
        state
            .continuations(&"keep_going".into(), &Value::Null, &Value::Bool(true))
            .unwrap()
            .is_empty()
    );
    assert!(!add(
        state,
        &"b".repeat(64).into(),
        "keep_going",
        ContinuationKind::KeepGoing
    ));
}

#[test]
fn a_sent_continuation_spends_one_in_the_same_write() {
    let home = Home::new("count");
    let state = &home.0;
    let key = Value::from("c".repeat(64));
    state
        .set_keep_going(&THREAD.into(), &2.into(), &Value::Null)
        .unwrap();
    assert!(add(state, &key, "keep_going", ContinuationKind::KeepGoing));
    for _ in 0..2 {
        state
            .continuation_moved(&key, &"sent".into(), &Value::Null, &THREAD.into())
            .unwrap();
        state.close();
        let Value::Object(row) = &state.keep_going(&THREAD.into()).unwrap() else {
            panic!()
        };
        assert_eq!(row.get("used"), Some(&1.into()));
    }
}

#[test]
fn disabling_after_reset_cancels_only_the_follow_up() {
    let home = Home::new("later");
    let state = &home.0;
    let cap = "usage_wrap_up";
    let key = Value::from("d".repeat(64));
    let wrap = Value::from("e".repeat(64));
    assert!(add(state, &key, cap, ContinuationKind::AfterReset));
    assert!(add(state, &wrap, cap, ContinuationKind::WrapUp));
    state
        .set_option(
            &cap.into(),
            &"wrap_after_reset".into(),
            &2.into(),
            &0.into(),
            &"dashboard".into(),
            &Value::Null,
        )
        .unwrap();
    state.close();
    let rows = state
        .continuations(&cap.into(), &Value::Null, &Value::Bool(true))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get("answer_id"), Some(&wrap));
    assert!(!add(
        state,
        &"f".repeat(64).into(),
        cap,
        ContinuationKind::AfterReset
    ));
}
