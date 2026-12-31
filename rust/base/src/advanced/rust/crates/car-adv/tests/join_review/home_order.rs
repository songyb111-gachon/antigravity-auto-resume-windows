use super::*;

#[path = "dependencies.rs"]
mod dependencies;

fn add_here(runtime: &Runtime, words: &str) -> Value {
    let reply = ask(
        runtime,
        "advanced-prompt-add",
        fields([
            ("thread_id", text(THREAD)),
            ("words", text(words)),
            ("trigger", text("after_turn")),
            ("generation", generation(runtime)),
        ]),
    );
    done(&reply);
    field(&reply, "prompt")
}

fn watched(runtime: &Runtime) -> Vec<Value> {
    let code = runtime.code("prompt_queue").unwrap();
    let mut code = code.try_borrow_mut().unwrap();
    let Some(Ok(car_adv::capabilities::Said::Value(Value::Array(ref keys)))) =
        code.watched_due(&On)
    else {
        panic!("no watched result")
    };
    keys.clone()
}

fn two_homes(name: &str, check: impl FnOnce(&Runtime)) {
    scratch(name, &["prompt_queue"], |runtime| {
        save(runtime);
        drive(runtime, "Second");
        assert_eq!(add_here(runtime, "second one"), 2.into());
        assert_eq!(add_here(runtime, "second two"), 3.into());
        check(runtime);
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn a_foreign_head_does_not_block_or_reorder_local_rows() {
    two_homes("order", |runtime| {
        let state = &runtime.state;
        let old = state.prompt(&1.into()).unwrap();
        let offered = runtime.records(&On).unwrap();
        assert_eq!(offered.len(), 1);
        assert_eq!(field(&offered[0], "words"), text("second one"));
        assert_eq!(state.prompt(&1.into()).unwrap(), old);
        assert_eq!(runtime.records(&On).unwrap(), offered);
        state.cancel_prompt(&2.into(), &Value::Null).unwrap();
        let next = runtime.records(&On).unwrap();
        assert_eq!(field(&next[0], "words"), text("second two"));
        let list = ask(runtime, "advanced-prompts", Map::new());
        let Value::Array(ref rows) = field(&list, "prompts") else {
            panic!()
        };
        assert_eq!(field(&rows[0], "gate_reason"), text("other_home"));
        drive(runtime, "First");
        let own = runtime.records(&On).unwrap();
        assert_eq!(field(&own[0], "words"), text("for first only"));
    });
}

#[test]
fn watched_selection_keeps_the_local_head() {
    two_homes("watch-order", |runtime| {
        let due = watched(runtime);
        assert_eq!(due.len(), 1);
        assert!(matches!(&due[0],Value::Str(s) if s.as_str().unwrap().starts_with("2:")));
        runtime
            .state
            .change_prompt(
                &2.into(),
                &[("due_at".into(), Value::Float(runtime.now() + 3600.))],
            )
            .unwrap();
        assert!(watched(runtime).is_empty());
        assert!(runtime.records(&On).unwrap().is_empty());
    });
}

#[test]
fn foreign_waiting_and_ready_rows_expire_without_taking_a_local_turn() {
    for ready in [false, true] {
        two_homes(&format!("expire-{ready}"), |runtime| {
            let state = &runtime.state;
            if ready {
                drive(runtime, "First");
                assert_eq!(runtime.records(&On).unwrap().len(), 1);
                drive(runtime, "Second");
            }
            state
                .writing(|db| {
                    db.execute_batch(
                        "UPDATE prompts SET due_at=unixepoch()-86401 WHERE prompt_id=1;
                    UPDATE records SET created_at=unixepoch()-86401;",
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            let offered = runtime.records(&On).unwrap();
            let old = state.prompt(&1.into()).unwrap().unwrap();
            assert_eq!(old["reason"], text("expired"));
            assert_eq!(old["state"], text("done"));
            assert_eq!(old["sent_count"], 1.into());
            assert_eq!(offered.len(), 1);
            assert_eq!(field(&offered[0], "words"), text("second one"));
            drive(runtime, "First");
            assert!(runtime.records(&On).unwrap().is_empty());
        });
    }
}
