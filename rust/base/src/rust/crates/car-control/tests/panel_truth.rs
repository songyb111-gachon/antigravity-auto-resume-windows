//! What the MCP tools say is what is so (v0.6.29): a power action whose file cannot be read is not called off, a list
//! with the finished recoveries is the history's and says when it is not all of it, and the panel opens while an upgrade
//! is pending. Each over a scratch installation (twin_common) through the server's own loop.

mod twin_common;
use std::fs;

use std::os::windows::fs::OpenOptionsExt;

use car_control::lifecycle::{WATCHER_START_TIMEOUT, start_timeout};
use car_control::mcp::server::Server;
use car_machine::json::{Map, Str, Value};
use car_store::open::Windows;
use car_store::records::Register;
use car_store::session::Store;
use twin_common::{Made, made};

const NOW: f64 = 1_790_000_000.0;

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    match value {
        Value::Object(map) => map
            .get(name)
            .unwrap_or_else(|| panic!("no {name} in {value:?}")),
        other => panic!("not an object: {other:?}"),
    }
}

fn has(value: &Value, name: &str) -> bool {
    matches!(value, Value::Object(map) if map.contains_key(name))
}

/// The result of one tool call: its sentence, its data, and whether it was refused.
fn call(made: &Made, tool: &str, arguments: &str) -> (String, Value, bool) {
    let line = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{{\"name\":\"{tool}\",\"arguments\":{arguments}}}}}\n"
    );
    let mut output = Vec::new();
    Server::new(&made.control).serve(&mut line.as_bytes(), &mut output);
    let answer = car_machine::json::from_str(&String::from_utf8(output).unwrap()).unwrap();
    let result = field(&answer, "result");
    let Value::Array(content) = field(result, "content") else {
        panic!("no content: {result:?}")
    };
    let Value::Str(text) = field(&content[0], "text") else {
        panic!("no text: {result:?}")
    };
    (
        text.as_str().unwrap().to_owned(),
        field(result, "structuredContent").clone(),
        has(result, "isError"),
    )
}

fn armed(made: &Made) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(&made.control.paths.power_action_file);
    let text = format!(
        "{{\"format\": \"{}\", \"armed\": {{\"nonce\": \"{}\", \"action\": \"shut_down\", \"after\": \"all_recovered\", \
         \"repeat\": \"once\", \"grace_seconds\": 300, \"armed_at\": {NOW}, \"since\": {NOW}, \"carried\": [], \
         \"stop_at\": null}}, \"shown\": null, \"last\": null}}",
        car_policy::settings::poweraction::FORMAT,
        "a".repeat(car_machine::domain::ids::POWER_NONCE_LENGTH),
    );
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_power_action_that_cannot_be_read_is_not_called_off() {
    let made = made("power-unread");
    let path = armed(&made);
    let (why, _) = made.control.read_power_action().unwrap();
    assert_eq!(why, "ok", "the arming is one the product believes");
    // Another program - a backup, a scan - holds the file and lets nobody read beside it.
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let (said, data, refused) = call(&made, "turn_off_power_action", "{}");
    assert!(refused, "{said}");
    assert!(said.contains("could not be read"), "{said}");
    assert_eq!(field(&data, "error_code"), &Value::from("state_busy"));
    let nonce = Value::from("a".repeat(car_machine::domain::ids::POWER_NONCE_LENGTH));
    assert!(made.control.stop_power_countdown(&nonce, "toast").is_err());
    drop(held);
    // Asked again once it can be read, it is turned off; and then it is already off, as with no file or a wrong one.
    let (said, _, refused) = call(&made, "turn_off_power_action", "{}");
    assert!(
        !refused && said.starts_with("The power action is off"),
        "{said}"
    );
    for file in [None, Some("not one")] {
        let (said, _, refused) = call(&made, "turn_off_power_action", "{}");
        assert!(
            !refused && said == "The power action was already off.",
            "{said}"
        );
        match file {
            None => std::fs::write(&path, "not one").unwrap(),
            Some(_) => std::fs::remove_file(&path).unwrap(),
        }
    }
    let (said, _, _) = call(&made, "turn_off_power_action", "{}");
    assert_eq!(said, "The power action was already off.");
}

fn state(made: &Made) -> std::path::PathBuf {
    std::path::PathBuf::from(&made.control.paths.state_dir)
}

/// `count` recoveries found a minute apart, the first `waiting` of them still waiting and the rest recovered.
fn records(made: &Made, count: usize, waiting: usize) -> Vec<String> {
    let mut keys = Vec::new();
    {
        let store = Store::open(&state(made), made.host.links()).unwrap();
        for n in 1..=count {
            let at = NOW - 1_000_000.0 + 60.0 * n as f64;
            let key = format!("{n:064x}");
            let mut detection = Map::new();
            for (name, value) in [
                (
                    "thread_id",
                    Value::from(format!("0a1b2c3d-0001-7000-8000-{n:012}")),
                ),
                (
                    "turn_id",
                    Value::from(format!("0a1b2c3d-0002-7000-8000-{n:012}")),
                ),
                ("completed_at", Value::Float(at - 5.0)),
                ("started_at", Value::Float(at - 10.0)),
                ("ordinal", Value::from(2)),
                ("interruption_id", Value::from(key.as_str())),
                ("reset_at", Value::Float(at + 50.0)),
                ("limit_type", Value::from("codex.primary")),
                ("uncertain", Value::Bool(false)),
                ("category", Value::from("usage_limit")),
            ] {
                detection.insert(Str::from(name), value);
            }
            store
                .register(&detection, at, &Register::default())
                .unwrap();
            keys.push(key);
        }
    }
    let database = rusqlite::Connection::open(state(made).join("state.sqlite")).unwrap();
    for (n, key) in keys.iter().enumerate().skip(waiting) {
        let at = NOW - 1_000_000.0 + 60.0 * (n + 1) as f64;
        database
            .execute(
                "UPDATE interruptions SET state = 'recovered', resumed_at = ?1, outcome_at = ?2, submitted_at = ?3, \
                 recovery_turn_id = ?4 WHERE interruption_id = ?5",
                (at + 1.0, at + 5.0, at, format!("0a1b2c3d-0004-7000-8000-{n:012}"), key.as_str()),
            )
            .unwrap();
    }
    keys
}

fn listed(data: &Value) -> Vec<String> {
    let Value::Array(rows) = field(data, "pending") else {
        panic!("no rows")
    };
    rows.iter()
        .map(|row| match field(row, "interruption_id") {
            Value::Str(id) => id.as_str().unwrap().to_owned(),
            other => panic!("{other:?}"),
        })
        .collect()
}

const FINISHED: &str = "{\"include_finished\": true}";

#[test]
fn finished_recoveries_are_the_ones_the_history_shows() {
    let made = made("finished-cleared");
    let keys = records(&made, 4, 1);
    let (said, data, _) = call(&made, "list_pending", FINISHED);
    assert_eq!(
        (said.as_str(), listed(&data)),
        ("4 recoveries listed.", keys.clone())
    );
    call(&made, "clear_recovery_history", "{}");
    let (said, data, _) = call(&made, "list_pending", FINISHED);
    assert_eq!(
        (said.as_str(), listed(&data)),
        ("1 recovery listed.", keys[..1].to_vec())
    );
}

#[test]
fn a_list_that_is_not_all_of_it_says_so_and_keeps_what_waits() {
    let made = made("finished-bound");
    let keys = records(&made, 203, 1);
    let (said, data, _) = call(&made, "list_pending", FINISHED);
    let ids = listed(&data);
    assert_eq!(
        ids.len(),
        201,
        "the latest 200, and the older one that waits"
    );
    assert_eq!(ids[0], keys[0], "what waits is there whatever its age");
    assert_eq!(ids[1..], keys[3..], "oldest first");
    assert!(said.starts_with("201 recoveries listed."), "{said}");
    assert!(said.contains("older than these are not in it"), "{said}");
}

#[test]
fn the_panel_opens_while_an_older_watcher_owns_the_state() {
    let made = made("panel-upgrade");
    records(&made, 2, 2);
    let (_, data, refused) = call(&made, "open_settings", "{}");
    assert!(!refused && listed(&data).len() == 2 && !has(&data, "pending_error"));
    older(&made);
    made.host.installing.lock().unwrap().extend([true; 40]);
    let (said, data, refused) = call(&made, "open_settings", "{}");
    assert!(!refused, "{said}");
    assert_eq!(
        field(field(&data, "status"), "upgrade_pending"),
        &Value::Bool(true)
    );
    assert!(listed(&data).is_empty());
    let Value::Str(why) = field(&data, "pending_error") else {
        panic!("no reason")
    };
    assert!(
        why.as_str().unwrap().starts_with("Upgrade pending"),
        "{why:?}"
    );
    assert!(has(&data, "settings") && has(&data, "schema"));
}

/// The state as v0.6.15 left it: schema 4 has these same tables, and its number.
fn older(made: &Made) {
    rusqlite::Connection::open(state(made).join("state.sqlite"))
        .unwrap()
        .execute_batch("PRAGMA user_version=4; PRAGMA application_id=0")
        .unwrap();
}

#[test]
fn a_whole_number_of_minutes_is_one_however_it_is_written() {
    let made = made("minutes");
    let keys = records(&made, 1, 1);
    let ask = |minutes: &str| {
        format!(
            "{{\"interruption_id\": \"{}\", \"thread_id\": \"0a1b2c3d-0001-7000-8000-000000000001\", \"minutes\": {minutes}}}",
            keys[0]
        )
    };
    let (_, data, refused) = call(&made, "postpone_recovery", &ask("30.5"));
    assert!(refused);
    assert_eq!(field(&data, "error_code"), &Value::from("invalid_time"));
    let (said, data, refused) = call(&made, "postpone_recovery", &ask("30.0"));
    assert!(!refused, "{said}");
    assert_eq!(field(&data, "not_before"), &Value::Float(NOW + 1800.0));
}

#[test]
fn a_rust_installation_waits_for_its_host_and_no_python() {
    let made = made("start-wait");
    let home = made.folder.join("home");
    std::fs::create_dir_all(home.join("runtimes")).unwrap();
    std::fs::write(home.join("runtimes").join("chosen.json"), "{}").unwrap();
    assert!(
        start_timeout(&home, None) > 100.0,
        "a Python installation asks the chosen Python first"
    );
    let host = car_platform::startup::host_program(&home);
    std::fs::create_dir_all(host.parent().unwrap()).unwrap();
    std::fs::write(&host, "").unwrap();
    assert_eq!(start_timeout(&home, None), WATCHER_START_TIMEOUT);
}

#[test]
fn a_clock_rollback_cannot_hide_an_arming_from_off() {
    let m = made("rollback");
    let path = armed(&m);
    let future = fs::read_to_string(&path)
        .unwrap()
        .replace(&NOW.to_string(), &(NOW + 600.).to_string());
    fs::write(path, future).unwrap();
    assert_eq!(m.control.read_power_action_at(NOW + 600.).unwrap().0, "ok");
    let (said, _, refused) = call(&m, "turn_off_power_action", "{}");
    assert!(!refused, "{said}");
    let (_, doc) = m.control.read_power_action_at(NOW + 600.).unwrap();
    assert_eq!(field(&doc, "armed"), &Value::Null);
}

#[test]
fn a_locked_arming_is_not_reported_as_off() {
    let m = made("power-locked");
    let path = armed(&m);
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(path)
        .unwrap();
    assert!(m.control.power_options().is_err());
    drop(held);
    assert!(m.control.power_options().is_ok());
}

#[test]
fn no_pending_limit_can_be_cut_out_of_the_batch() {
    let m = made("power-full");
    records(&m, 257, 257);
    let choice = car_machine::json::from_str(
        r#"{"action":"shut_down","after":"all_recovered","repeat":"once","grace_minutes":5}"#,
    )
    .unwrap();
    m.host
        .allow_power
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(
        m.control
            .arm_power_action(&choice, "dashboard", false)
            .is_err()
    );
    assert!(!std::path::Path::new(&m.control.paths.power_action_file).exists());
}

#[test]
fn a_first_limit_after_a_day_does_not_revive_once() {
    use car_policy::settings::poweraction::{Facts, LAPSE_SECONDS, decide};
    let m = made("power-lapse");
    armed(&m);
    let mut facts = Facts::new(Value::Float(NOW + LAPSE_SECONDS + 2.));
    facts.read = "ok".into();
    facts.document = m.control.read_power_action().unwrap().1;
    for delta in [1., -1.] {
        let at = NOW + LAPSE_SECONDS + delta;
        facts.rows = vec![car_machine::json::from_str(&format!(
            r#"{{"state":"waiting_reset","category":"usage_limit","detected_at":{at},"interruption_id":"sample"}}"#
        )).unwrap()];
        assert_eq!(
            decide(&facts).unwrap().word,
            if delta > 0. {
                Some("lapsed")
            } else {
                Some("recovery_open")
            }
        );
    }
}

#[test]
fn a_limit_detected_during_the_power_check_is_a_member() {
    let m = made("power-overlap");
    m.host
        .allow_power
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let choice = car_machine::json::from_str(
        r#"{"action":"shut_down","after":"all_recovered","repeat":"once","grace_minutes":5}"#,
    )
    .unwrap();
    m.control
        .arm_power_action(&choice, "dashboard", false)
        .unwrap();
    let (_, doc) = m.control.read_power_action().unwrap();
    let row = car_machine::json::from_str(&format!(
        r#"{{"category":"usage_limit","detected_at":{},"interruption_id":"sample"}}"#,
        NOW + 1.
    ))
    .unwrap();
    assert!(car_policy::settings::poweraction::is_member(&row, field(&doc, "armed")).unwrap());
}

#[test]
fn a_clock_rollback_does_not_discard_the_stop_button() {
    let m = made("power-stop-rollback");
    let path = armed(&m);
    let future = fs::read_to_string(&path)
        .unwrap()
        .replace(&NOW.to_string(), &(NOW + 600.).to_string());
    fs::write(path, future).unwrap();
    let nonce = Value::from("a".repeat(car_machine::domain::ids::POWER_NONCE_LENGTH));
    assert_eq!(
        m.control.stop_power_countdown(&nonce, "card").unwrap(),
        "stopped"
    );
    let (_, doc) = m.control.read_power_action_at(NOW + 600.).unwrap();
    assert_eq!(field(field(&doc, "armed"), "stop_at"), &Value::Float(NOW));
}

#[test]
fn final_notice_distinguishes_return_from_stop_and_windows_refusal() {
    let m = made("power-return");
    let nonce = Value::from("a".repeat(car_machine::domain::ids::POWER_NONCE_LENGTH));
    // Each in a word v0.6.26 knows: it drops a file with any other, and the armed action with it.
    for (case, result) in [
        ("back at the PC", "skipped"),
        ("held by something else", "unavailable"),
        ("stopped", "skipped"),
        ("refused", "failed"),
    ] {
        armed(&m);
        if case == "stopped" {
            m.control.stop_power_countdown(&nonce, "toast").unwrap();
        }
        let ended = m.control.power_batch_finish(&nonce, Some(NOW));
        assert_eq!(
            ended,
            Some(if case == "stopped" { "skipped" } else { "done" })
        );
        assert!(!m.control.power_withheld(NOW - 1., true, NOW + 1.));
        match case {
            "stopped" => assert!(!m.control.power_withheld(NOW, true, NOW + 1.)),
            "refused" => assert!(m.control.power_refused(Some(NOW + 1.))),
            _ => assert!(m.control.power_withheld(NOW, result == "skipped", NOW + 1.)),
        }
        let (why, view) = m.control.read_power_action_at(NOW + 2.).unwrap();
        assert_eq!(why, "ok");
        assert_eq!(field(field(&view, "last"), "result"), &Value::from(result));
    }
}
