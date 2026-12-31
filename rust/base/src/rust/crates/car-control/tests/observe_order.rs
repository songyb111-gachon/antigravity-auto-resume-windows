//! Observe only is one switch kept in two places, the settings file and the state every send asks. Another save is let in
//! only once both say what this one said (PLAT-5): otherwise a save that stops between the two could write the state last,
//! and Observe only would stand in the file while the state let sends through.

mod twin_common;

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use car_machine::json::{Map, Str, Value};
use car_machine::pyfile;
use car_store::session::Links;
use car_store::{Options, Store};

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &std::path::Path) -> bool {
        false
    }
}

fn store(folder: &std::path::Path) -> Store {
    Store::open_with(
        folder,
        Options {
            migrate: true,
            check: true,
            clock: Box::new(|| 1_790_000_000.0),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap()
}

fn observe_only(on: bool) -> Value {
    let mut map = Map::new();
    map.insert(Str::from("observe_only"), Value::Bool(on));
    Value::Object(map)
}

#[test]
fn the_file_is_held_until_the_state_says_the_same() {
    let made = twin_common::made("observe-order");
    let state = made.control.state_dir();
    drop(store(&state));
    made.control.update_settings(&observe_only(true)).unwrap();
    let file = made.control.settings_path();
    let lock = file.with_file_name("settings.json.lock");
    // Another program writes into the state: the save below stops between the file and the state, as one that is put
    // aside there would.
    let (busy, begun) = channel();
    let writer = {
        let state = state.clone();
        std::thread::spawn(move || {
            store(&state)
                .submission_guard("none", |_| {
                    busy.send(()).unwrap();
                    for _ in 0..500 {
                        let said = std::fs::read_to_string(&file).unwrap_or_default();
                        if said.contains("\"observe_only\": false") {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    // The save is written and on its way to the state.
                    std::thread::sleep(Duration::from_millis(200));
                    pyfile::sole(&lock).map_err(|error| error.raw_os_error())
                })
                .unwrap()
        })
    };
    begun.recv().unwrap();
    made.control.update_settings(&observe_only(false)).unwrap();
    let held = writer.join().unwrap();
    assert_eq!(held.unwrap_err(), Some(pyfile::IN_USE), "let go too early");
    let on = store(&state)
        .settings()
        .unwrap()
        .get("observe_only")
        .cloned();
    assert_eq!(on, Some(Value::Bool(false)));
}

#[test]
fn observe_only_is_not_confirmed_when_the_state_cannot_take_it() {
    let made = twin_common::made("observe-refused");
    let file = made.control.state_dir().join("state.sqlite");
    std::fs::write(&file, b"damaged").unwrap();
    assert!(made.control.update_settings(&observe_only(true)).is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"damaged");
    assert!(!made.control.settings_path().exists());
}

#[test]
fn restoring_through_mcp_keeps_dashboard_messages_private_and_intact() {
    let made = twin_common::made("reset-messages");
    let control = &made.control;
    let changes = car_machine::json::from_str(r#"{"custom_message":"Keep this text","custom_message_by_thread":{"11111111-1111-4111-8111-111111111111":"Keep these words"},"observe_only":true}"#).unwrap();
    let saved = control.update_settings(&changes).unwrap();
    let Value::Object(call) = &car_machine::json::from_str(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"restore_default_settings","arguments":{}}}"#).unwrap() else { unreachable!() };
    let reply = car_control::mcp::server::Server::new(control)
        .handle(call)
        .unwrap();
    let after = control.stored_settings().unwrap();
    assert_eq!(
        after.get("observe_only"),
        Some(&Value::Bool(false)),
        "{reply:?}"
    );
    for name in ["custom_message", "custom_message_by_thread"] {
        assert!(saved.get(name).is_some_and(|v| *v != Value::Null));
        assert_eq!(after.get(name), saved.get(name));
    }
    assert!(!format!("{reply:?}").contains("Keep "));
    let defaults = control.restore_defaults().unwrap();
    assert_eq!(defaults.get("custom_message"), Some(&Value::Null));
}
