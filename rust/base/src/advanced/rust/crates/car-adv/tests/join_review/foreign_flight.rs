use super::*;

fn handed_over(runtime: &Runtime, age: i64) {
    save(runtime);
    assert_eq!(runtime.records(&On).unwrap().len(), 1);
    runtime
        .state
        .writing(|db| {
            db.execute_batch(&format!(
                "UPDATE records SET state='in_flight', claims=1, claimed_at=unixepoch()-{age};
             UPDATE prompts SET launching_at=unixepoch()-{age}, sent_at=unixepoch()-{age},
                 trigger='recurring', every='day', occurrences=3;"
            ))
            .unwrap();
            Ok(())
        })
        .unwrap();
}

fn cancel(runtime: &Runtime) -> Value {
    let answer = ask(
        runtime,
        "advanced-prompt-cancel",
        fields([("prompt", 1.into()), ("generation", generation(runtime))]),
    );
    done(&answer);
    field(&answer, "cancelled")
}

fn ended(runtime: &Runtime) {
    let row = runtime.state.prompt(&1.into()).unwrap().unwrap();
    assert_eq!(row["state"], text("done"));
    assert_eq!(row["reason"], text("unknown"));
    assert_eq!(row["words"], Value::Null);
    assert_eq!(row["sent_count"], 1.into());
    assert_eq!(row["record_state"], text("finished"));
    assert_eq!(row["withdraw"], Value::Bool(false));
    drive(runtime, "First");
    assert!(runtime.records(&On).unwrap().is_empty());
    assert_eq!(runtime.state.prompt(&1.into()).unwrap().unwrap(), row);
    inuse::forget(&runtime.paths.home);
}

#[test]
fn a_driven_home_still_watches_and_withdraws_after_a_day() {
    scratch("flight-local", &["prompt_queue"], |runtime| {
        handed_over(runtime, 86401);
        assert_eq!(runtime.records(&Paused).unwrap().len(), 1);
        assert_eq!(cancel(runtime), text("withdrawing"));
        let watch = runtime.records(&Paused).unwrap();
        assert_eq!(field(&watch[0], "withdraw"), Value::Bool(true));
        inuse::forget(&runtime.paths.home);
    });
}

#[test]
fn an_absent_home_ends_unproven_after_a_day_even_while_paused() {
    scratch("flight-aged", &["prompt_queue"], |runtime| {
        handed_over(runtime, 86000);
        drive(runtime, "Second");
        let before = runtime.state.prompt(&1.into()).unwrap();
        assert!(runtime.records(&Paused).unwrap().is_empty());
        assert_eq!(runtime.state.prompt(&1.into()).unwrap(), before);
        runtime
            .state
            .writing(|db| {
                db.execute_batch(
                    "UPDATE prompts SET sent_at=unixepoch()-86400, launching_at=unixepoch()-86400",
                )
                .unwrap();
                Ok(())
            })
            .unwrap();
        assert!(runtime.records(&Paused).unwrap().is_empty());
        ended(runtime);
    });
}

#[test]
fn cancel_keeps_a_foreign_hand_over_in_sight_until_its_home_gives_it_back() {
    for back in [false, true] {
        scratch(
            &format!("flight-cancel-{back}"),
            &["prompt_queue"],
            |runtime| {
                handed_over(runtime, 30);
                drive(runtime, "Second");
                // Codex there may still run it: no word of a cancellation, and the row stays.
                assert_eq!(cancel(runtime), text("withdraw_refused"));
                let list = ask(runtime, "advanced-prompts", Map::new());
                let Value::Array(ref rows) = field(&list, "prompts") else {
                    panic!("{list:?}")
                };
                assert_eq!(field(&rows[0], "state"), text("ready"));
                assert_eq!(field(&rows[0], "in_codex"), Value::Bool(true));
                assert_eq!(field(&rows[0], "reason"), text("withdraw_refused"));
                assert_eq!(field(&rows[0], "gate_reason"), text("other_home"));
                assert_eq!(field(&rows[0], "occurrences"), 1.into(), "no later one");
                assert!(runtime.records(&Paused).unwrap().is_empty());
                if back {
                    drive(runtime, "First");
                    let watch = runtime.records(&Paused).unwrap();
                    assert_eq!(field(&watch[0], "withdraw"), Value::Bool(true));
                    inuse::forget(&runtime.paths.home);
                } else {
                    runtime
                        .state
                        .writing(|db| {
                            db.execute_batch("UPDATE prompts SET sent_at=unixepoch()-86401")
                                .unwrap();
                            Ok(())
                        })
                        .unwrap();
                    assert!(runtime.records(&Paused).unwrap().is_empty());
                    ended(runtime);
                }
            },
        );
    }
}

#[test]
fn an_unproven_end_in_an_absent_home_is_told_once_like_any_other() {
    use car_adv::engine::localproof::LocalProof;
    use car_adv_policy::proof::Route;
    const ENGINE: &str = "codex-cli 9.9.9";
    for keep_on in [false, true] {
        let name = format!("flight-told-{keep_on}");
        scratch_on(&name, &["prompt_queue"], Some(ENGINE), keep_on, |runtime| {
            let queue = text("prompt_queue");
            let told = || {
                let arming = runtime.state.arming().unwrap()["prompt_queue"].clone();
                let unknown = runtime
                    .state
                    .counted_since(&queue, &text("unknown"), &0.into())
                    .unwrap();
                let seen = LocalProof::shared(&runtime.paths)
                    .record(Route::PromptQueueAfterTurn, ENGINE, runtime.now())
                    .map_or(0, |record| record.unknown);
                (
                    field(&arming, "state"),
                    field(&arming, "reason"),
                    unknown,
                    seen,
                )
            };
            handed_over(runtime, 86000);
            drive(runtime, "Second");
            assert!(runtime.records(&Paused).unwrap().is_empty());
            assert_eq!(told(), (text("armed"), Value::Null, 0, 0));
            let aged = "UPDATE prompts SET sent_at=unixepoch()-86401";
            // An end the state refused is no end yet.
            runtime
                .state
                .writing(|db| {
                    db.execute_batch(aged).unwrap();
                    db.execute_batch(
                        "CREATE TRIGGER deny_end BEFORE UPDATE ON records
                         BEGIN SELECT RAISE(ABORT,'full'); END",
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            assert!(runtime.records(&Paused).unwrap().is_empty());
            assert_eq!(told(), (text("armed"), Value::Null, 0, 0));
            runtime
                .state
                .writing(|db| {
                    db.execute_batch("DROP TRIGGER deny_end").unwrap();
                    Ok(())
                })
                .unwrap();
            let state = if keep_on { "armed" } else { "off" };
            for _ in 0..2 {
                assert!(runtime.records(&Paused).unwrap().is_empty());
                assert_eq!(told(), (text(state), text("submission_unknown"), 1, 1));
            }
            ended(runtime);
        });
    }
}
