//! What a reader of the joined mends found (v0.6.29, plans/v0629/reviews/join-jra.md 3, 6 and 7), asked of the bridge's
//! own commands over a scratch home: no Codex, no account and no folder of this PC is read.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_adv::runtime::{Runtime, Shared};
use car_adv_control::control::kit::{field, text};
use car_adv_policy::arming::ArmRequest;
use car_adv_store::images;
use car_machine::json::{Map, Value};

const THREAD: &str = "11111111-1111-4111-8111-111111111111";

/// A home with `capabilities` on, and `check` in its runtime.
fn scratch(name: &str, capabilities: &[&str], check: impl FnOnce(&Runtime)) {
    scratch_on(name, capabilities, None, false, check);
}

/// The same on the Codex version `engine`, with `capabilities` kept on where `keep_on`.
fn scratch_on(
    name: &str,
    capabilities: &[&str],
    engine: Option<&'static str>,
    keep_on: bool,
    check: impl FnOnce(&Runtime),
) {
    let home = std::env::temp_dir().join(format!("car-v0629-jra-{name}-{}", std::process::id()));
    let root = car_adv::product::project_root();
    let paths = car_adv::product::hook::paths_of(home.to_str().unwrap(), &root).expect("paths");
    let home = PathBuf::from(paths.home.as_str());
    let mut options = car_adv::product::options(&paths, &root);
    if let Some(version) = engine {
        let engine = fields([("found", Value::Bool(true)), ("version", text(version))]);
        let view = Value::Object(fields([
            ("status", text("ok")),
            ("engine", Value::Object(engine)),
            ("capabilities", Value::Object(Map::new())),
        ]));
        options.view = Some(Arc::new(move || Ok(view.clone())));
    }
    let shared: Arc<Shared> = Shared::new(paths, options);
    shared.enter(|runtime| {
        for capability in capabilities {
            // As a person does it: every warning of its statement confirmed.
            let definition = runtime.registry.get(capability).unwrap().clone();
            let warnings = runtime.arming().warnings(&definition, None);
            let answer = runtime
                .arming()
                .arm(&ArmRequest {
                    capability: text(capability),
                    state: text("armed"),
                    revision: definition.revision.into(),
                    generation: generation(runtime),
                    acknowledged_version: engine.map_or(Value::Null, text),
                    warnings: Value::Array(
                        warnings.iter().map(|word| text(word.as_str())).collect(),
                    ),
                    also: Value::Null,
                    keep_on: Value::Bool(keep_on),
                    actor: text("dashboard"),
                })
                .expect("armed");
            done(&answer);
        }
        runtime.states(true, &[]);
        check(runtime);
    });
    drop(shared);
    std::fs::remove_dir_all(home).unwrap();
}

fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map {
    pairs
        .into_iter()
        .map(|(name, value)| (name.into(), value))
        .collect()
}

fn ask(runtime: &Runtime, command: &str, argument: Map) -> Value {
    car_adv_control::surfaces::bridge(runtime, &text(command), &Value::Object(argument))
        .expect("no raise")
        .expect("an answer")
}

fn generation(runtime: &Runtime) -> Value {
    runtime.state.meta().unwrap()["generation"].clone()
}

fn done(answer: &Value) {
    assert_eq!(field(answer, "done"), Value::Bool(true), "{answer:?}");
}

fn photo(folder: &Path, name: &str) -> Value {
    let path = folder.join(name);
    std::fs::write(&path, format!("GIF89a-{name}")).unwrap();
    Value::Object(fields([("path", text(path.to_str().unwrap()))]))
}

/// A picture that cannot be taken away now (somebody has it open) is an edit that did not happen: the message waits as
/// it was, with its words and its picture, and nothing of the new one is left.
#[cfg(windows)]
#[test]
fn an_edit_whose_pictures_cannot_be_placed_leaves_the_old_message() {
    use std::os::windows::fs::OpenOptionsExt;
    for emptied in [false, true] {
        let name = format!("undo-{emptied}");
        scratch(&name, &["prompt_queue"], |runtime| {
            let home = PathBuf::from(runtime.paths.home.as_str());
            let folder = PathBuf::from(&runtime.paths.advanced_dir);
            let made = ask(
                runtime,
                "advanced-prompt-add",
                fields([
                    ("thread_id", text(THREAD)),
                    ("words", text("old")),
                    ("trigger", text("after_turn")),
                    ("images", Value::Array(vec![photo(&home, "a.gif")])),
                    ("generation", generation(runtime)),
                ]),
            );
            done(&made);
            let prompt = field(&made, "prompt");
            let before = images::of(&folder, "1");
            assert_eq!(before.len(), 1);
            let row = || runtime.state.prompt(&prompt).unwrap().unwrap();
            let was = row();
            let edit = |pictures: Vec<Value>| {
                ask(
                    runtime,
                    "advanced-prompt-edit",
                    fields([
                        ("prompt", prompt.clone()),
                        ("words", text("new")),
                        ("trigger", text("after_turn")),
                        ("images", Value::Array(pictures)),
                        ("generation", generation(runtime)),
                    ]),
                )
            };
            let new = || match emptied {
                true => Vec::new(),
                false => vec![photo(&home, "b.gif")],
            };
            let open = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&before[0].1)
                .unwrap();
            let refused = edit(new());
            assert_eq!(field(&refused, "refusal"), text("state_unavailable"));
            drop(open);
            assert_eq!(row(), was, "the message as it was");
            assert_eq!(images::of(&folder, "1"), before);
            assert!(!runtime.state.pictures_missing("1"), "and it can go");
            // Asked again, the edit is made.
            done(&edit(new()));
            assert_eq!(row()["words"], text("new"));
            assert_eq!(images::count(&folder, "1"), usize::from(!emptied));
        });
    }
}

/// A save cut off before its pictures were in place holds the message; editing it once more is a way out beside Cancel.
#[test]
fn a_message_held_by_a_save_that_was_cut_off_can_be_edited() {
    scratch("cut-off", &["prompt_queue"], |runtime| {
        let when = car_adv_store::state::prompts::When {
            held: Value::Bool(true),
            pictures: Value::Array(vec![text(&"a".repeat(32))]),
            ..Default::default()
        };
        let id = runtime
            .state
            .add_prompt(&text(THREAD), &text("old"), &text("after_turn"), &when)
            .unwrap();
        let prompt = Value::from(id);
        done(&ask(
            runtime,
            "advanced-prompt-edit",
            fields([
                ("prompt", prompt.clone()),
                ("words", text("new")),
                ("trigger", text("after_turn")),
                ("generation", generation(runtime)),
            ]),
        ));
        let row = runtime.state.prompt(&prompt).unwrap().unwrap();
        assert_eq!(
            (&row["state"], &row["words"]),
            (&text("waiting"), &text("new"))
        );
        assert!(!runtime.state.pictures_missing(&id.to_string()));
    });
}

/// A message whose hour came five minutes ago still waits, for the turn that runs: its words can be mended, and it keeps
/// its hour. Any other hour that has passed is refused, as it was.
#[test]
fn the_words_of_a_message_that_is_overdue_can_be_edited() {
    scratch("overdue", &["prompt_queue"], |runtime| {
        let now = runtime.now();
        let hour = |at: f64| Value::Float(at.trunc());
        let when = car_adv_store::state::prompts::When {
            at: hour(now - 300.0),
            every: text("day"),
            occurrences: Value::from(3),
            while_running: text("wait"),
            now: Value::Float(now - 600.0),
            ..Default::default()
        };
        let id = runtime
            .state
            .add_prompt(&text(THREAD), &text("tpyo"), &text("recurring"), &when)
            .unwrap();
        let edit = |at: Value| {
            ask(
                runtime,
                "advanced-prompt-edit",
                fields([
                    ("prompt", Value::from(id)),
                    ("words", text("typo")),
                    ("trigger", text("recurring")),
                    ("at", at),
                    ("every", text("day")),
                    ("occurrences", Value::from(3)),
                    ("while_running", text("wait")),
                    ("generation", generation(runtime)),
                ]),
            )
        };
        assert_eq!(
            field(&edit(hour(now - 240.0)), "refusal"),
            text("occasion_invalid")
        );
        done(&edit(hour(now - 300.0)));
        let row = runtime.state.prompt(&Value::from(id)).unwrap().unwrap();
        assert_eq!(
            (&row["words"], &row["due_at"]),
            (&text("typo"), &hour(now - 300.0))
        );
    });
}

/// Another window's save between the look and the write is said as what it is: chosen over an older state.
#[test]
fn a_choice_over_an_older_state_is_said_as_that() {
    use car_adv_control::control::kit::unwritten;
    scratch("stale", &["prompt_queue"], |runtime| {
        let add = runtime
            .state
            .add_current_chat(
                &text(THREAD),
                &text("hi"),
                &text(&"a".repeat(64)),
                &Value::Null,
                &Value::from(-1),
            )
            .unwrap_err();
        assert_eq!(unwritten(&add).as_str(), "stale_generation");
        let fleet = runtime
            .state
            .save_fleet(&text("A"), &text("C:\\x"), &Value::from(-1))
            .unwrap_err();
        assert_eq!(unwritten(&fleet).as_str(), "stale_generation");
        let id = runtime
            .state
            .add_prompt(
                &text(THREAD),
                &text("one"),
                &text("after_turn"),
                &Default::default(),
            )
            .unwrap();
        let mut seen = runtime.state.prompt(&Value::from(id)).unwrap().unwrap();
        seen.insert("words".into(), text("as another window had it"));
        let answer = ask(
            runtime,
            "advanced-prompt-edit",
            fields([
                ("prompt", Value::from(id)),
                ("words", text("two")),
                ("trigger", text("after_turn")),
                ("revision", Value::Object(seen)),
                ("generation", generation(runtime)),
            ]),
        );
        assert_eq!(
            field(&answer, "refusal"),
            text("stale_generation"),
            "{answer:?}"
        );
    });
}

/// Cancel pressed while Codex is being asked: refused with its word, and the page says the message is on its way.
#[test]
fn cancel_while_a_chat_message_is_being_sent_says_so() {
    scratch("chat", &["codex_chat"], |runtime| {
        let key = text(&"a".repeat(64));
        let state = &runtime.state;
        state
            .add_chat(&text(THREAD), &text("hi"), &key, &Value::Null)
            .unwrap();
        let stamp = |sql: &str| {
            state
                .writing(|db| {
                    db.execute_batch(sql).unwrap();
                    Ok(())
                })
                .unwrap();
        };
        stamp("UPDATE records SET state='in_flight',claims=1,claimed_at=1");
        stamp("UPDATE chat_messages SET sent_at=unixepoch()");
        let cancel = || {
            ask(
                runtime,
                "advanced-chat-cancel",
                fields([
                    ("thread_id", text(THREAD)),
                    ("generation", generation(runtime)),
                ]),
            )
        };
        let refused = cancel();
        assert_eq!(field(&refused, "refusal"), text("being_sent"));
        let row = state.chats(&Value::Null, &Value::Bool(true), &50.into());
        assert_eq!(row.unwrap()[0]["state"], text("in_flight"));
        // Codex could not be asked after all: it waits again, and Cancel is Cancel.
        state
            .chat_moved(&key, &text("not_started"), &Value::Null, &Value::Null)
            .unwrap();
        done(&cancel());
        let row = state.chats(&Value::Null, &Value::Null, &50.into());
        assert_eq!(row.unwrap()[0]["state"], text("cancelled"));
    });
}

/// A watcher that ended while Codex was being asked for a scheduled message: the next one's first look settles when it
/// went, so Cancel takes it back instead of saying for a day that it is being sent.
#[test]
fn a_scheduled_message_left_at_its_launch_can_be_cancelled_after_the_restart() {
    struct Paused;
    impl car_policy::plug::View for Paused {
        fn watch_only(&self) -> bool {
            true
        }
    }
    scratch("launch", &["prompt_queue"], |runtime| {
        let state = &runtime.state;
        let id = state
            .add_prompt(
                &text(THREAD),
                &text("hi"),
                &text("after_turn"),
                &Default::default(),
            )
            .unwrap();
        let key = "a".repeat(64);
        state
            .writing(|db| {
                db.execute_batch(&format!(
                    "INSERT INTO records (record_id,capability,thread_id,state,created_at,claimed_at,claims)
                     VALUES ('{key}','prompt_queue','{THREAD}','in_flight',1,1,1);
                     UPDATE prompts SET state='ready',record_id='{key}',launching_at=unixepoch()-60;"
                ))
                .unwrap();
                Ok(())
            })
            .unwrap();
        let cancel = || {
            ask(
                runtime,
                "advanced-prompt-cancel",
                fields([
                    ("prompt", Value::from(id)),
                    ("generation", generation(runtime)),
                ]),
            )
        };
        assert_eq!(field(&cancel(), "refusal"), text("being_sent"));
        let Ok(found) = runtime.records(&Paused) else {
            panic!("a look raised")
        };
        assert_eq!(field(&found[0], "record_id"), text(&key));
        let row = state.prompt(&Value::from(id)).unwrap().unwrap();
        assert_eq!(row["sent_at"], row["launching_at"]);
        done(&cancel());
        let Ok(found) = runtime.records(&Paused) else {
            panic!("a look raised")
        };
        assert_eq!(field(&found[0], "withdraw"), Value::Bool(true));
    });
}

#[test]
fn a_picture_mismatch_survives_a_day_and_a_words_only_edit() {
    struct On;
    impl car_policy::plug::View for On {
        fn thread_enabled(&self, _: &str) -> Result<bool, car_policy::plug::ReadFailed> {
            Ok(true)
        }
    }
    scratch("lost-copy", &["prompt_queue"], |runtime| {
        let home = PathBuf::from(runtime.paths.home.as_str());
        let made = ask(
            runtime,
            "advanced-prompt-add",
            fields([
                ("thread_id", text(THREAD)),
                ("words", text("old")),
                ("trigger", text("after_turn")),
                ("images", Value::Array(vec![photo(&home, "a.gif")])),
                ("generation", generation(runtime)),
            ]),
        );
        done(&made);
        let id = field(&made, "prompt");
        let state = &runtime.state;
        std::fs::remove_file(&images::of(state.folder(), "1")[0].1).unwrap();
        state
            .change_prompt(
                &id,
                &[("due_at".into(), Value::Float(runtime.now() - 86401.))],
            )
            .unwrap();
        assert!(runtime.records(&On).unwrap().is_empty());
        assert_eq!(state.prompt(&id).unwrap().unwrap()["words"], text("old"));
        // A current editor leaving pictures unspecified must keep the original list.
        done(&ask(
            runtime,
            "advanced-prompt-edit",
            fields([
                ("prompt", id.clone()),
                ("words", text("revised")),
                ("trigger", text("after_turn")),
                ("generation", generation(runtime)),
            ]),
        ));
        assert!(runtime.records(&On).unwrap().is_empty());
        assert!(state.pictures_missing("1"));
        // Explicit confirmation that the picture should go makes the words sendable.
        done(&ask(
            runtime,
            "advanced-prompt-edit",
            fields([
                ("prompt", id),
                ("words", text("revised")),
                ("trigger", text("after_turn")),
                ("images", Value::Array(vec![])),
                ("generation", generation(runtime)),
            ]),
        ));
        assert_eq!(runtime.records(&On).unwrap().len(), 1);
    });
}

#[path = "join_review/saved_home.rs"]
mod saved_home;

#[path = "join_review/legacy_picture.rs"]
mod legacy_picture;
