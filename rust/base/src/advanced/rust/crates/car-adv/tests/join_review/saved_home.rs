//! Keep the runtime, the saved row and the conversation ID across a change of home.
use super::*;
use car_adv_codex::codex::inuse;

struct On;
impl car_policy::plug::View for On {
    fn thread_enabled(&self, _: &str) -> Result<bool, car_policy::plug::ReadFailed> {
        Ok(true)
    }
}

fn drive(runtime: &Runtime, name: &str) {
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let root = PathBuf::from(&runtime.paths.home);
    let folder = root.join(name);
    std::fs::create_dir_all(&folder).unwrap();
    inuse::tell(
        &runtime.paths.home,
        &root.join("no-codex.exe").to_string_lossy(),
        &folder.to_string_lossy(),
        &os,
    )
    .unwrap();
}

fn save(runtime: &Runtime) {
    drive(runtime, "First");
    done(&ask(
        runtime,
        "advanced-prompt-add",
        fields([
            ("thread_id", text(THREAD)),
            ("words", text("for first only")),
            ("trigger", text("after_turn")),
            ("generation", generation(runtime)),
        ]),
    ));
}

#[test]
fn a_copy_in_another_home_cannot_take_the_message() {
    scratch("saved-home", &["prompt_queue"], |runtime| {
        save(runtime);
        drive(runtime, "Second");
        assert!(runtime.records(&On).unwrap().is_empty());
        drive(runtime, "First");
        assert_eq!(runtime.records(&On).unwrap().len(), 1);
        drive(runtime, "Second");
        assert!(runtime.records(&On).unwrap().is_empty());
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_waiting_message_says_which_check_stopped_it() {
    scratch("saved-why", &["prompt_queue"], |runtime| {
        save(runtime);
        drive(runtime, "Second");
        let list = ask(runtime, "advanced-prompts", Map::new());
        let Value::Array(ref rows) = field(&list, "prompts") else {
            panic!("{list:?}")
        };
        assert_eq!(field(&rows[0], "gate_reason"), text("other_home"));
        assert_eq!(field(&rows[0], "state"), text("waiting"));
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_legacy_row_keeps_the_first_home_that_drove_it() {
    scratch("saved-legacy", &["prompt_queue"], |runtime| {
        runtime
            .state
            .add_prompt(
                &text(THREAD),
                &text("legacy"),
                &text("after_turn"),
                &Default::default(),
            )
            .unwrap();
        drive(runtime, "First");
        let first = runtime.records(&On).unwrap();
        assert_eq!(first.len(), 1);
        drive(runtime, "Second");
        assert!(runtime.records(&On).unwrap().is_empty());
        let list = ask(runtime, "advanced-prompts", Map::new());
        let Value::Array(ref rows) = field(&list, "prompts") else {
            panic!("{list:?}")
        };
        assert_eq!(field(&rows[0], "gate_reason"), text("other_home"));
        drive(runtime, "First");
        assert_eq!(runtime.records(&On).unwrap(), first);
        inuse::forget(&runtime.paths.home);
    });
}

struct Paused;
impl car_policy::plug::View for Paused {
    fn watch_only(&self) -> bool {
        true
    }
}

fn legacy(runtime: &Runtime, words: &str) -> Value {
    runtime
        .state
        .add_prompt(
            &text(THREAD),
            &text(words),
            &text("after_turn"),
            &Default::default(),
        )
        .unwrap()
        .into()
}

#[test]
fn the_first_look_binds_the_whole_backlog_even_during_a_pause() {
    scratch("backlog", &["prompt_queue"], |runtime| {
        let a = legacy(runtime, "before");
        let b = legacy(runtime, "behind");
        save(runtime);
        let row = |id: &Value| runtime.state.prompt(id).unwrap().unwrap();
        let saved = row(&3.into());
        drive(runtime, "Second");
        assert!(runtime.records(&Paused).unwrap().is_empty());
        for id in [&a, &b] {
            let before = row(id);
            assert!(before.contains_key("home_note"));
            assert_eq!(before["record_id"], Value::Null);
            assert_eq!(before["state"], text("waiting"));
        }
        assert_eq!(row(&3.into()), saved);
        // An older editor rewrites prompt fields without knowing the option.
        let note = row(&a)["home_note"].clone();
        runtime
            .state
            .edit_prompt(
                &a,
                &generation(runtime),
                &text("edited"),
                &text("after_turn"),
                &Default::default(),
            )
            .unwrap();
        assert_eq!(row(&a)["home_note"], note);
        let offered = runtime.records(&On).unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(field(&offered[0], "words"), text("edited"));
        assert!(runtime.records(&Paused).unwrap().is_empty());
        assert_eq!(runtime.records(&On).unwrap(), offered);
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_locked_store_does_not_lend_a_ready_occurrence_to_another_home() {
    scratch("locked-home", &["prompt_queue"], |runtime| {
        drive(runtime, "First");
        let id = legacy(runtime, "ready");
        let ready = runtime.records(&On).unwrap();
        assert_eq!(ready.len(), 1);
        let db = rusqlite::Connection::open(&runtime.state.path).unwrap();
        db.execute_batch(
            "DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'home:*';
                          BEGIN IMMEDIATE",
        )
        .unwrap();
        runtime
            .state
            .read(|db| {
                db.unwrap().busy_timeout(std::time::Duration::ZERO).unwrap();
                Ok(())
            })
            .unwrap();
        assert!(runtime.records(&On).unwrap().is_empty());
        assert!(
            !runtime
                .state
                .prompt(&id)
                .unwrap()
                .unwrap()
                .contains_key("home_note")
        );
        db.execute_batch("ROLLBACK").unwrap();
        assert_eq!(runtime.records(&On).unwrap(), ready);
        drive(runtime, "Second");
        assert!(runtime.records(&On).unwrap().is_empty());
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_failed_second_note_rolls_back_both_and_retries_next_look() {
    scratch("rollback-home", &["prompt_queue"], |runtime| {
        drive(runtime, "First");
        let a = legacy(runtime, "one");
        let b = legacy(runtime, "two");
        let db = rusqlite::Connection::open(&runtime.state.path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER deny_second BEFORE INSERT ON options
            WHEN NEW.choice GLOB 'home:2:*' BEGIN SELECT RAISE(ABORT,'full'); END",
        )
        .unwrap();
        assert!(runtime.records(&On).unwrap().is_empty());
        for id in [&a, &b] {
            let row = runtime.state.prompt(id).unwrap().unwrap();
            assert!(!row.contains_key("home_note"));
            assert_eq!(row["record_id"], Value::Null);
        }
        db.execute_batch("DROP TRIGGER deny_second").unwrap();
        assert_eq!(runtime.records(&On).unwrap().len(), 1);
        assert!(
            runtime
                .state
                .prompt(&b)
                .unwrap()
                .unwrap()
                .contains_key("home_note")
        );
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn two_starts_read_the_same_unbound_rows_but_only_one_home_commits() {
    scratch("race-home", &["prompt_queue"], |runtime| {
        let state = &runtime.state;
        let a = legacy(runtime, "a");
        let b = legacy(runtime, "b");
        state
            .change_prompt(&b, &[("state".into(), text("held"))])
            .unwrap();
        let other = car_adv_store::state::AdvancedState::new(
            state.paths.clone(),
            state.registry.clone(),
            Box::new(|| 0.),
            state.tokens.clone(),
        );
        drive(runtime, "First");
        let (_, first) = inuse::told(Some(&runtime.paths.home)).unwrap();
        // Both connections see the old rows. The other gets the write lock first.
        state
            .watched_prompts(|| {
                other.watched_prompts(|| Some(first.clone())).unwrap();
                Some("D:/Second".to_owned())
            })
            .unwrap();
        for id in [&a, &b] {
            let row = state.prompt(id).unwrap().unwrap();
            assert!(row.contains_key("home_note"));
            assert!(car_adv_store::state::prompts::matches_home(&row, || Some(
                first.clone()
            )));
        }
        assert!(runtime.records(&Paused).unwrap().is_empty());
        state.cancel_prompt(&a, &Value::Null).unwrap();
        assert!(runtime.records(&On).unwrap().is_empty());
        assert_eq!(state.prompt(&b).unwrap().unwrap()["state"], text("held"));
        inuse::forget(&runtime.paths.home);
    });
}

#[path = "home_order.rs"]
mod home_order;

#[path = "foreign_flight.rs"]
mod foreign_flight;
