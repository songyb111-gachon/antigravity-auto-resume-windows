use super::*;
struct On;
impl car_policy::plug::View for On {
    fn thread_enabled(&self, _: &str) -> Result<bool, car_policy::plug::ReadFailed> {
        Ok(true)
    }
}

fn check(case: &str) {
    scratch(case, &["prompt_queue"], |runtime| {
        let home = PathBuf::from(runtime.paths.home.as_str());
        let add = |words, images| {
            let made = ask(
                runtime,
                "advanced-prompt-add",
                fields([
                    ("thread_id", text(THREAD)),
                    ("words", text(words)),
                    ("trigger", text("after_turn")),
                    ("images", Value::Array(images)),
                    ("generation", generation(runtime)),
                ]),
            );
            done(&made);
            field(&made, "prompt")
        };
        let id = add("first", vec![photo(&home, "a.gif")]);
        let state = &runtime.state;
        let due = Value::Float(runtime.now() - 86401.);
        state.change_prompt(&id, &[("due_at".into(), due)]).unwrap();
        state.close();
        let copies = || images::of(state.folder(), "1");
        match case {
            "legacy-ready" | "legacy-ready-lost" => {
                // An older writer revised the words and then made its occurrence.
                let key = "b".repeat(64);
                state.writing(|db| {
                        db.execute_batch(&format!(
                            "UPDATE prompts SET words='changed';
                             INSERT INTO records(record_id,capability,thread_id,state,created_at,claims)
                             SELECT '{key}','prompt_queue',thread_id,'waiting',due_at,0 FROM prompts;
                             UPDATE prompts SET state='ready',record_id='{key}';"
                        )).unwrap();
                        Ok(())
                    }).unwrap();
                if case == "legacy-ready-lost" {
                    std::fs::remove_file(&copies()[0].1).unwrap();
                }
            }
            "legacy-swap" => {
                // Two old edits, each followed by reopening and reading the store.
                let saved = state.pictures_kept(&id).unwrap();
                for bytes in [b"GIF89a-b", b"GIF89a-c"] {
                    let copy = images::stage(state.folder(), &*state.tokens, bytes, "gif").unwrap();
                    images::place(state.folder(), "1", &[copy]).unwrap();
                    state.close();
                    assert!(state.pictures_missing("1"));
                    assert_eq!(state.pictures_kept(&id).unwrap(), saved);
                    assert!(runtime.records(&On).unwrap().is_empty());
                    state.close();
                }
            }
            _ => std::fs::remove_file(&copies()[0].1).unwrap(),
        }
        state.close();
        let next = add("second", vec![]);
        assert!(runtime.records(&On).unwrap().is_empty());
        state.close();
        assert_eq!(
            state.prompt(&id).unwrap().unwrap()["reason"],
            text("expired")
        );
        assert_eq!(runtime.records(&On).unwrap().len(), 1);
        let key = state.prompt(&next).unwrap().unwrap()["record_id"].clone();
        assert_ne!(key, Value::Null);
        state.close();
        assert_eq!(runtime.records(&On).unwrap().len(), 1);
        assert_eq!(state.prompt(&next).unwrap().unwrap()["record_id"], key);
        done(&ask(
            runtime,
            "advanced-prompt-cancel",
            fields([("prompt", next), ("generation", generation(runtime))]),
        ));
        state.close();
        assert!(runtime.records(&On).unwrap().is_empty());
    });
}
#[test]
fn waiting_copy_lost() {
    check("legacy-wait")
}
#[test]
fn ready_words_changed() {
    check("legacy-ready");
    check("legacy-ready-lost")
}

#[test]
fn picture_replaced_twice() {
    check("legacy-swap")
}
