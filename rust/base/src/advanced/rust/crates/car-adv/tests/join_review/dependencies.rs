use super::*;

fn dependent(runtime: &Runtime, edit: Option<Value>) -> Value {
    let mut args = fields([
        ("thread_id", text(THREAD)),
        ("words", text("depends")),
        ("trigger", text("after_turn")),
        ("depends", Value::Bool(true)),
        ("generation", generation(runtime)),
    ]);
    if let Some(id) = edit {
        args.shift_remove("thread_id");
        args.insert("prompt".into(), id);
        ask(runtime, "advanced-prompt-edit", args)
    } else {
        ask(runtime, "advanced-prompt-add", args)
    }
}

#[test]
fn add_requires_a_predecessor_in_the_saved_home() {
    scratch("dep-add", &["prompt_queue"], |runtime| {
        save(runtime);
        drive(runtime, "Second");
        assert_eq!(
            field(&dependent(runtime, None), "refusal"),
            text("dependency_unknown")
        );
        add_here(runtime, "local");
        done(&dependent(runtime, None));
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn edit_checks_the_rows_home_even_when_another_is_driven() {
    two_homes("dep-edit", |runtime| {
        drive(runtime, "First");
        assert_eq!(
            field(&dependent(runtime, Some(2.into())), "refusal"),
            text("dependency_unknown")
        );
        done(&dependent(runtime, Some(3.into())));
    });
}

#[test]
fn a_missing_local_predecessor_never_authorizes_delivery() {
    two_homes("dep-old", |runtime| {
        runtime
            .state
            .writing(|db| {
                db.execute_batch("UPDATE prompts SET depends=1 WHERE prompt_id=2")
                    .unwrap();
                Ok(())
            })
            .unwrap();
        assert!(watched(runtime).is_empty());
        assert!(runtime.records(&On).unwrap().is_empty());
        let row = runtime.state.prompt(&2.into()).unwrap().unwrap();
        assert_eq!(row["state"], text("held"));
        assert_eq!(row["reason"], text("dependency_failed"));
    });
}

#[test]
fn resuming_a_due_row_ignores_other_homes() {
    two_homes("dep-resume", |runtime| {
        let state = &runtime.state;
        state.writing(|db| {
            db.execute_batch("UPDATE prompts SET state='held',reason='dependency_failed',due_at=1 WHERE prompt_id=2").unwrap();
            Ok(())
        }).unwrap();
        assert!(state.go_on_prompt(&2.into(), &Value::Null).unwrap());
        assert_eq!(
            state.prompt(&2.into()).unwrap().unwrap()["state"],
            text("ready")
        );
    });
}

#[test]
fn saving_again_does_not_turn_a_finished_foreign_row_into_a_predecessor() {
    scratch("dep-done", &["prompt_queue"], |runtime| {
        save(runtime);
        runtime
            .state
            .cancel_prompt(&1.into(), &Value::Null)
            .unwrap();
        drive(runtime, "Second");
        let id = add_here(runtime, "local");
        assert_eq!(
            field(&dependent(runtime, Some(id)), "refusal"),
            text("dependency_unknown")
        );
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn clearing_a_predecessor_skips_the_interleaved_home() {
    two_homes("dep-clear", |runtime| {
        drive(runtime, "First");
        done(&dependent(runtime, None));
        let state = &runtime.state;
        state.writing(|db| {
            db.execute_batch("UPDATE prompts SET state='done',reason='delivered',words=NULL WHERE prompt_id=1;
                UPDATE prompts SET depends=1 WHERE prompt_id=2").unwrap();
            Ok(())
        }).unwrap();
        state
            .clear_done(&Value::Array(vec![1.into()]), &generation(runtime))
            .unwrap();
        let depends = |id: i32| state.prompt(&id.into()).unwrap().unwrap()["depends"].clone();
        assert_eq!(depends(2), Value::Bool(true));
        assert_eq!(depends(4), Value::Bool(false));
    });
}

#[test]
fn a_legacy_predecessor_counts_before_binding() {
    scratch("dep-legacy", &["prompt_queue"], |runtime| {
        drive(runtime, "First");
        legacy(runtime, "old");
        done(&dependent(runtime, None));
        let offered = runtime.records(&On).unwrap();
        assert_eq!(field(&offered[0], "words"), text("old"));
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_paused_first_scan_elsewhere_cannot_detach_a_legacy_dependency() {
    for edit in [false, true] {
        scratch(&format!("dep-scan-{edit}"), &["prompt_queue"], |runtime| {
            drive(runtime, "First");
            let old = legacy(runtime, "later");
            runtime
                .state
                .change_prompt(
                    &old,
                    &[("due_at".into(), Value::Float(runtime.now() + 3600.))],
                )
                .unwrap();
            let id = edit.then(|| add_here(runtime, "edit"));
            done(&dependent(runtime, id));
            drive(runtime, "Second");
            assert!(runtime.records(&Paused).unwrap().is_empty());
            drive(runtime, "First");
            assert!(runtime.records(&On).unwrap().is_empty());
            assert!(watched(runtime).is_empty());
            assert!(
                runtime
                    .state
                    .prompt(&old)
                    .unwrap()
                    .unwrap()
                    .contains_key("home_note")
            );
            inuse::forget(&runtime.paths.home);
        });
    }
}

#[test]
fn clearing_a_delivered_predecessor_frees_one_already_due() {
    scratch("dep-due", &["prompt_queue"], |runtime| {
        save(runtime);
        let id = field(&dependent(runtime, None), "prompt");
        let state = &runtime.state;
        state
            .writing(|db| {
                db.execute_batch(
                    "UPDATE prompts SET state='done',reason='delivered',words=NULL WHERE prompt_id=1;
                     UPDATE prompts SET state='ready' WHERE prompt_id=2",
                )
                .unwrap();
                Ok(())
            })
            .unwrap();
        state
            .clear_done(&Value::Array(vec![1.into()]), &generation(runtime))
            .unwrap();
        // Its next occurrence would otherwise be held for a message that arrived.
        let row = state.prompt(&id).unwrap().unwrap();
        assert_eq!(row["depends"], Value::Bool(false));
        inuse::forget(&runtime.paths.home);
    });
}
