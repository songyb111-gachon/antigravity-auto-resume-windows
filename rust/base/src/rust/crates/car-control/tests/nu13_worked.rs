//! v0.6.27 beta.3 (seat nu13; NU11-13-DESIGN section 3.4): the "worked here" grade. A compatibility view carries `local`
//! beside `reported`: the recoveries this product made on this computer with the exact Codex the view names, counted
//! from the records and logs the own report reads - as it counts them - and nothing else. It decides nothing.
//!
//! Every test runs on a scratch home with records written through the store's own `register` and then given the words
//! the watcher gives a finished one; the logs are written by hand, one engine line per Codex.

mod twin_common;

use car_control::bridge::Command;

use car_control::ownreport::evidence;
use car_control::ownreport::reading;
use car_control::worked::{self, COUNTED, NEWEST, NONE_YET, UNAVAILABLE};
use car_control::{Control, commands};
use car_machine::json::{Map, Str, Value, from_str};
use car_store::records::Register;
use car_store::session::Store;

const NOW: f64 = 1_700_000_000.0;
const THIS: &str = "codex-cli 0.167.0";
const OTHER: &str = "codex-cli 0.166.0";

fn view_of(version: &str) -> Value {
    from_str(&format!(
        "{{\"status\": \"ok\", \"overall\": \"compatible\", \"engine\": {{\"found\": true, \"version\": \"{version}\"}}, \
         \"reported\": {{\"state\": \"none_yet\"}}}}"
    ))
    .expect("JSON")
}

fn stamp_of(when: f64) -> String {
    evidence::iso(when)
        .unwrap()
        .replace('T', " ")
        .replace('Z', "")
}

/// A scratch home whose state exists and whose log names `engines` ((time, version)) in order.
struct Home {
    made: twin_common::Made,
    next: u32,
}

impl Home {
    fn new(name: &str, engines: &[(f64, &str)]) -> Home {
        let made = twin_common::made(name);
        // A status opens the state and makes it (the watcher's own look does the same).
        commands::run(&made.control, Command::Status, &Map::new())
            .expect("a status opens the state");
        let logs = std::path::PathBuf::from(&made.control.paths.logs_dir);
        std::fs::create_dir_all(&logs).unwrap();
        let mut text = String::new();
        for (when, version) in engines {
            text.push_str(&format!(
                "[{}] watcher: Codex engine {version} passes its local checks (`codex queue` still offers --thread/--message)\n",
                stamp_of(*when)
            ));
        }
        std::fs::write(&made.control.paths.log_file, text).unwrap();
        Home { made, next: 0 }
    }

    fn control(&self) -> &Control {
        &self.made.control
    }

    fn state(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(&self.made.control.paths.state_dir)
    }

    /// One more finished record found at `at`: delivered (resumed one second later, settled after five) unless
    /// `delivered` is false, in `state`, with `extra` columns set after.
    fn record(
        &mut self,
        at: f64,
        state: &str,
        delivered: bool,
        extra: &[(&str, String)],
    ) -> String {
        self.next += 1;
        let n = self.next;
        let key: String = format!("{n:064x}");
        let mut detection = Map::new();
        let mut put = |name: &str, value: Value| {
            detection.insert(Str::new(name), value);
        };
        put(
            "thread_id",
            Value::from(format!("0a1b2c3d-0001-7000-8000-{n:012}").as_str()),
        );
        put(
            "turn_id",
            Value::from(format!("0a1b2c3d-0002-7000-8000-{n:012}").as_str()),
        );
        put("completed_at", Value::Float(at - 5.0));
        put("started_at", Value::Float(at - 10.0));
        put("ordinal", Value::from(2));
        put("interruption_id", Value::from(key.as_str()));
        put("reset_at", Value::Float(at + 50.0));
        put("limit_type", Value::from("codex.primary"));
        put("uncertain", Value::Bool(false));
        put("category", Value::from("usage_limit"));
        {
            let store =
                Store::open(&self.state(), self.made.control.host.links()).expect("the state");
            store
                .register(&detection, at, &Register::default())
                .unwrap();
        }
        let database = rusqlite::Connection::open(self.state().join("state.sqlite")).unwrap();
        database
            .execute(
                "UPDATE interruptions SET state = ?1, resumed_at = ?2, outcome_at = ?3, submitted_at = ?4,                  recovery_turn_id = ?5 WHERE interruption_id = ?6",
                (
                    state,
                    delivered.then_some(at + 1.0),
                    delivered.then_some(at + 5.0),
                    delivered.then_some(at),
                    delivered.then_some(format!("0a1b2c3d-0004-7000-8000-{n:012}")),
                    key.as_str(),
                ),
            )
            .unwrap();
        for (column, value) in extra {
            database
                .execute(
                    &format!("UPDATE interruptions SET {column} = ?1 WHERE interruption_id = ?2"),
                    (value.as_str(), key.as_str()),
                )
                .unwrap();
        }
        key
    }
}

fn local(view: &Value) -> Map {
    let Value::Object(map) = view else {
        panic!("an object")
    };
    match map.get("local") {
        Some(Value::Object(local)) => local.clone(),
        other => panic!("no local: {other:?}"),
    }
}

fn counts(worked: &worked::Worked) -> (i64, i64, i64) {
    (worked.recovered, worked.failed, worked.neither)
}

/// What the own report counts for one version, record by record: its body's records through the reporter's rule.
fn own_report_counts(control: &Control, view: &Value, version: &str) -> Option<(i64, i64, i64)> {
    let found = reading::read_all(control, Some(Some(view.clone()))).expect("the own report reads");
    let Value::Object(found) = &found else {
        panic!()
    };
    let Some(Value::Array(versions)) = found.get("versions") else {
        panic!()
    };
    for entry in versions {
        let Value::Object(entry) = entry else {
            continue;
        };
        if entry.get("codex_version") != Some(&Value::from(version)) {
            continue;
        }
        let Some(Value::Object(body)) = entry.get("body") else {
            return None;
        };
        let Some(Value::Array(records)) = body.get("records") else {
            return None;
        };
        let (mut worked, mut failed, mut neither) = (0, 0, 0);
        for record in records {
            let Value::Object(graded) = &evidence::graded(std::slice::from_ref(record)) else {
                panic!()
            };
            if graded.get("worked") == Some(&Value::Bool(true)) {
                worked += 1;
            } else if graded.get("failed") == Some(&Value::Bool(true)) {
                failed += 1;
            } else {
                neither += 1;
            }
        }
        return Some((worked, failed, neither));
    }
    None
}

/// The standard mix on this engine: three recovered, three failed (two kinds), two neither (one not delivered).
fn standard_mix(home: &mut Home, from: f64) {
    for (index, state, delivered) in [
        (0, "recovered", true),
        (1, "recovery_turn_failed", true),
        (2, "recovered", true),
        (3, "terminal_failure", true),
        (4, "turn_started", true),
        (5, "failed", true),
        (6, "waiting_reset", false),
        (7, "recovered", true),
    ] {
        home.record(from + f64::from(index) * 100.0, state, delivered, &[]);
    }
}

#[test]
fn the_grade_counts_recovered_failed_and_neither_as_the_own_report_does() {
    let mut home = Home::new("nu13-count", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    let view = view_of(THIS);
    let worked = home.control().worked_here(&view);
    assert_eq!(worked.state, COUNTED);
    assert_eq!(counts(&worked), (3, 3, 2));
    // The day of the newest recovery: the eighth record's settlement.
    let last = evidence::iso(NOW + 700.0 + 5.0).unwrap();
    assert_eq!(worked.last_day.as_deref(), Some(&last[..10]));
    assert_eq!(
        own_report_counts(home.control(), &view, THIS),
        Some(counts(&worked)),
        "the own report counts the same records the same way"
    );
}

#[test]
fn reading_the_grade_leaves_the_own_report_exactly_as_it_was() {
    let mut home = Home::new("nu13-report-equal", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    let view = view_of(THIS);
    let before = reading::read_all(home.control(), Some(Some(view.clone()))).unwrap();
    let shown = home.control().with_local(view.clone());
    let after = reading::read_all(home.control(), Some(Some(view))).unwrap();
    assert_eq!(before, after);
    assert_eq!(local(&shown).get("recovered"), Some(&Value::from(3)));
}

#[test]
fn another_engines_records_and_another_routes_records_are_not_counted() {
    let mut home = Home::new(
        "nu13-others",
        // A record counts for an engine only where the log names that engine on both sides of it.
        &[
            (NOW - 20_000.0, OTHER),
            (NOW - 15_000.0, OTHER),
            (NOW - 1000.0, THIS),
        ],
    );
    // Three recoveries on the older Codex, before the newer one's line.
    for index in 0..3 {
        home.record(
            NOW - 19_000.0 + f64::from(index) * 100.0,
            "recovered",
            true,
            &[],
        );
    }
    // On this Codex: one recovered, one failed - and a recovery an advanced route carried (its own client id mark), one
    // that a gate marked plugged, which the standard route did not carry either.
    home.record(NOW, "recovered", true, &[]);
    home.record(NOW + 100.0, "failed", true, &[]);
    let routed = home.record(NOW + 200.0, "recovered", true, &[]);
    // The product's own mark of a continuation an advanced route sent, derived from the record's interruption id.
    let mark = car_machine::domain::ids::continuation_client_id(&routed);
    let database = rusqlite::Connection::open(home.state().join("state.sqlite")).unwrap();
    database
        .execute(
            "UPDATE interruptions SET recovery_client_id = ?1 WHERE interruption_id = ?2",
            (mark.as_str(), routed.as_str()),
        )
        .unwrap();
    drop(database);
    home.record(
        NOW + 300.0,
        "recovered",
        true,
        &[(
            "gate_eval",
            "{\"goal_continuation\": [\"PASS\", \"plugged\"]}".to_owned(),
        )],
    );
    let here = home.control().worked_here(&view_of(THIS));
    assert_eq!(
        counts(&here),
        (1, 1, 0),
        "only the standard route's, on this version"
    );
    let there = home.control().worked_here(&view_of(OTHER));
    assert_eq!(counts(&there), (3, 0, 0));
    assert_eq!(
        own_report_counts(home.control(), &view_of(THIS), THIS),
        Some(counts(&here))
    );
    assert_eq!(
        own_report_counts(home.control(), &view_of(OTHER), OTHER),
        Some(counts(&there))
    );
}

#[test]
fn a_view_that_cannot_be_used_has_no_grade() {
    let mut home = Home::new("nu13-unusable", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    for text in [
        "null",
        "3",
        "{\"status\": \"absent\", \"engine\": {\"found\": false, \"version\": null}}",
        "{\"status\": \"stale\", \"engine\": {\"found\": true, \"version\": \"codex-cli 0.167.0\"}}",
        "{\"status\": \"engine_changed\", \"engine\": {\"found\": true, \"version\": \"codex-cli 0.167.0\"}}",
        "{\"status\": \"ok\", \"engine\": {\"found\": false, \"version\": \"codex-cli 0.167.0\"}}",
        "{\"status\": \"ok\", \"engine\": {\"found\": true, \"version\": null}}",
        "{\"status\": \"ok\", \"engine\": {\"found\": true, \"version\": \"0.167.0+local\"}}",
        "{\"status\": \"ok\"}",
    ] {
        let view = from_str(text).unwrap();
        let worked = home.control().worked_here(&view);
        assert_eq!(worked.state, UNAVAILABLE, "{text}");
        assert_eq!(counts(&worked), (0, 0, 0), "{text}");
        assert_eq!(worked.last_day, None, "{text}");
    }
}

#[test]
fn no_recoveries_on_this_engine_is_none_yet_and_a_damaged_state_is_unavailable() {
    let home = Home::new("nu13-none", &[(NOW - 1000.0, THIS)]);
    let worked = home.control().worked_here(&view_of(THIS));
    assert_eq!(worked.state, NONE_YET);
    assert_eq!(counts(&worked), (0, 0, 0));
    // A home that has never had a state: nothing has been recovered here.
    let fresh = twin_common::made("nu13-fresh");
    assert_eq!(fresh.control.worked_here(&view_of(THIS)).state, NONE_YET);
    // A state that is not a database cannot be read: it is not "none".
    std::fs::write(
        home.state().join("state.sqlite"),
        b"not a database at all, just text",
    )
    .unwrap();
    assert_eq!(
        home.control().worked_here(&view_of(THIS)).state,
        UNAVAILABLE
    );
}

#[test]
fn more_than_the_newest_five_hundred_counts_only_the_newest() {
    let mut home = Home::new("nu13-newest", &[(NOW - 1000.0, THIS)]);
    // 10 failed, the oldest; then 500 recovered. The own report refuses 510 records; the grade takes the newest 500.
    for index in 0..10 {
        home.record(NOW + f64::from(index) * 10.0, "failed", true, &[]);
    }
    for index in 0..NEWEST as u32 {
        home.record(
            NOW + 1000.0 + f64::from(index) * 10.0,
            "recovered",
            true,
            &[],
        );
    }
    let view = view_of(THIS);
    let worked = home.control().worked_here(&view);
    assert_eq!(
        counts(&worked),
        (500, 0, 0),
        "the ten oldest are not counted"
    );
    assert_eq!(
        own_report_counts(home.control(), &view, THIS),
        None,
        "the own report refuses them"
    );
}

#[test]
fn the_grade_holds_five_keys_of_numbers_and_one_day_and_no_word_of_a_record() {
    let mut home = Home::new("nu13-content", &[(NOW - 1000.0, THIS)]);
    let planted = "PLANTED-conversation-title-and-path C:\\Users\\ExampleUser\\secret";
    home.record(
        NOW,
        "recovered",
        true,
        &[
            ("last_error", planted.to_owned()),
            ("limit_type", planted.to_owned()),
        ],
    );
    home.record(
        NOW + 100.0,
        "recovery_turn_failed",
        true,
        &[("last_error", planted.to_owned())],
    );
    let shown = home.control().with_local(view_of(THIS));
    let local = local(&shown);
    let keys: Vec<&str> = local.keys().filter_map(|key| key.as_str()).collect();
    assert_eq!(
        keys,
        ["state", "recovered", "failed", "neither", "last_day"]
    );
    let text = format!("{local:?}");
    assert!(
        !text.contains("PLANTED") && !text.contains("ExampleUser"),
        "{text}"
    );
    assert!(!text.contains("0a1b2c3d"), "no conversation id: {text}");
    assert!(matches!(local.get("recovered"), Some(Value::Int(_))));
    assert!(
        matches!(local.get("last_day"), Some(Value::Str(day)) if day.as_str().is_some_and(|day| day.len() == 10))
    );
}

#[test]
fn the_view_is_the_same_view_with_one_more_key_and_the_count_changes_nothing_in_it() {
    let mut home = Home::new("nu13-nothing-else", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    let empty = twin_common::made("nu13-nothing-else-empty");
    for text in [
        "{\"status\": \"ok\", \"overall\": \"incompatible\", \"acting\": \"incompatible\", \"engine\": {\"found\": true, \
         \"version\": \"codex-cli 0.167.0\"}, \"capabilities\": {\"exact_thread_recovery\": {\"state\": \"FAILED_HERE\", \
         \"reason\": \"queue_interface_changed\"}}, \"reported\": {\"state\": \"reported\", \"worked\": 0}}",
        "{\"status\": \"ok\", \"overall\": \"unknown\", \"engine\": {\"found\": true, \"version\": \"codex-cli 0.167.0\"}}",
        "{\"status\": \"absent\", \"overall\": \"unknown\"}",
    ] {
        let view = from_str(text).unwrap();
        for control in [home.control(), &empty.control] {
            let Value::Object(shown) = &control.with_local(view.clone()) else {
                panic!()
            };
            let Value::Object(original) = &view else {
                panic!()
            };
            let mut without = shown.clone();
            assert!(without.shift_remove("local").is_some());
            assert_eq!(
                &without, original,
                "every word of the view is as it was: {text}"
            );
            // `local` is the last key, after `reported` where there is one.
            assert_eq!(
                shown.keys().last().and_then(|key| key.as_str()),
                Some("local")
            );
        }
    }
    assert_eq!(home.control().with_local(Value::Null), Value::Null);
}

#[test]
fn the_bridge_and_diagnostics_carry_it_and_no_deciding_crate_reads_it() {
    let mut home = Home::new("nu13-wire", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    *home.made.host.view.lock().unwrap() = view_of(THIS);
    let Value::Object(reply) = &commands::run(home.control(), Command::Compatibility, &Map::new())
        .expect("the compatibility command")
        .into_value()
    else {
        panic!("an object")
    };
    let Some(view) = reply.get("compatibility") else {
        panic!("{reply:?}")
    };
    let shown = local(view);
    assert_eq!(shown.get("state"), Some(&Value::from(COUNTED)));
    assert_eq!(shown.get("recovered"), Some(&Value::from(3)));
    let exported = home.control().bundle_compatibility();
    assert_eq!(local(&exported).get("failed"), Some(&Value::from(3)));
    // Nothing that decides asks for it: only the control layer and the front ends over it name the module.
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for deciding in [
        "car-machine",
        "car-policy",
        "car-codex",
        "car-engine",
        "car-store",
        "car-scheduler",
        "car-config",
        "car-watcher",
    ] {
        let mut stack = vec![crates.join(deciding).join("src")];
        while let Some(folder) = stack.pop() {
            for entry in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    assert!(
                        !text.contains("car_control::worked") && !text.contains("worked_here("),
                        "{} reads the worked-here grade",
                        path.display()
                    );
                }
            }
        }
    }
}

#[test]
fn the_grade_is_kept_until_a_record_or_a_log_changes() {
    let mut home = Home::new("nu13-kept", &[(NOW - 1000.0, THIS)]);
    home.record(NOW, "recovered", true, &[]);
    let view = view_of(THIS);
    let home_name = home.control().paths.home.clone();
    assert_eq!(counts(&home.control().worked_here(&view)), (1, 0, 0));
    assert_eq!(worked::computed(&home_name), 1);
    for _ in 0..5 {
        assert_eq!(counts(&home.control().worked_here(&view)), (1, 0, 0));
    }
    assert_eq!(
        worked::computed(&home_name),
        1,
        "five more looks read nothing again"
    );
    // A new record changes the state's stamp: the next look counts it.
    home.record(NOW + 100.0, "failed", true, &[]);
    assert_eq!(counts(&home.control().worked_here(&view)), (1, 1, 0));
    assert_eq!(worked::computed(&home_name), 2);
    // Another engine in the view is another grade, not the kept one.
    assert_eq!(
        counts(&home.control().worked_here(&view_of(OTHER))),
        (0, 0, 0)
    );
    assert_eq!(worked::computed(&home_name), 3);
    // A log that says the engine changed after them leaves the records unplaced: no longer counted on this version - and,
    // since the log still names this version before them, not "none yet" either (seat v23w, beta.3 live V23): "-".
    let mut log = std::fs::read_to_string(&home.control().paths.log_file).unwrap();
    log.push_str(&format!(
        "[{}] watcher: Codex engine {OTHER} passes its local checks (`codex queue` still offers --thread/--message)\n",
        stamp_of(NOW + 10_000.0)
    ));
    std::fs::write(&home.control().paths.log_file, log).unwrap();
    let moved = home.control().worked_here(&view);
    assert_eq!(
        moved.state, UNAVAILABLE,
        "the records can no longer be placed on this Codex, nor said to be on none"
    );
    assert_eq!(counts(&moved), (0, 0, 0));
    assert_eq!(
        worked::computed(&home_name),
        4,
        "a changed log is read again"
    );
}

#[test]
fn the_mcp_status_says_it_under_the_registrys_summary_and_nowhere_else_in_it() {
    let mut home = Home::new("nu13-mcp", &[(NOW - 1000.0, THIS)]);
    standard_mix(&mut home, NOW);
    let ask = |home: &Home| -> Map {
        let message = from_str(
            "{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"tools/call\", \"params\": {\"name\": \"get_status\", \"arguments\": {}}}",
        )
        .unwrap();
        let message = message.into_object().unwrap();
        let mut server = car_control::mcp::server::Server::new(home.control());
        let Some(Value::Object(reply)) = &server.handle(&message) else {
            panic!("a reply")
        };
        let Some(Value::Object(result)) = reply.get("result") else {
            panic!("{reply:?}")
        };
        let Some(Value::Object(status)) = result.get("structuredContent") else {
            panic!()
        };
        status.clone()
    };
    // No view: the summary says the registry's report is invalid, and the grade is unavailable beside it.
    let none = ask(&home);
    let Some(Value::Object(watcher)) = none.get("watcher") else {
        panic!("{none:?}")
    };
    let Some(Value::Object(compat)) = watcher.get("compatibility") else {
        panic!("{watcher:?}")
    };
    assert_eq!(
        local_of(compat).get("state"),
        Some(&Value::from(UNAVAILABLE))
    );
    // A view that names this Codex: the counts.
    *home.made.host.view.lock().unwrap() = view_of(THIS);
    let some = ask(&home);
    let Some(Value::Object(watcher)) = some.get("watcher") else {
        panic!()
    };
    let Some(Value::Object(compat)) = watcher.get("compatibility") else {
        panic!()
    };
    let grade = local_of(compat);
    assert_eq!(grade.get("recovered"), Some(&Value::from(3)));
    assert_eq!(grade.get("failed"), Some(&Value::from(3)));
    assert_eq!(grade.get("neither"), Some(&Value::from(2)));
    assert_eq!(
        compat.keys().last().and_then(|key| key.as_str()),
        Some("local")
    );
    assert!(!format!("{some:?}").contains("PLANTED"));
}

fn local_of(summary: &Map) -> Map {
    match summary.get("local") {
        Some(Value::Object(local)) => local.clone(),
        other => panic!("no local in the summary: {other:?}"),
    }
}

#[test]
fn the_day_is_the_newest_recovery_s_not_the_newest_record_s_and_not_the_oldest_s() {
    let mut home = Home::new("nu13-day", &[(NOW - 1000.0, THIS)]);
    let day = 86_400.0;
    home.record(NOW, "recovered", true, &[]);
    home.record(NOW + 3.0 * day, "recovered", true, &[]);
    // A later record that did not recover does not move the day.
    home.record(NOW + 5.0 * day, "recovery_turn_failed", true, &[]);
    let worked = home.control().worked_here(&view_of(THIS));
    let want = evidence::iso(NOW + 3.0 * day + 5.0).unwrap();
    assert_eq!(counts(&worked), (2, 1, 0));
    assert_eq!(worked.last_day.as_deref(), Some(&want[..10]));
}

#[test]
fn a_home_with_the_advanced_editions_files_counts_what_the_own_report_can_tell_the_route_of() {
    let mut home = Home::new("nu13-advanced", &[(NOW - 1000.0, THIS)]);
    for index in 0..3 {
        let at = NOW + f64::from(index) * 100.0;
        home.record(at, "recovered", true, &[("last_claim_at", format!("{at}"))]);
    }
    let view = view_of(THIS);
    assert_eq!(counts(&home.control().worked_here(&view)), (3, 0, 0));
    // The advanced edition keeps a spend ledger the Dashboard's report does not read: a claim it cannot tell the route of
    // is left out of the report's counts, whichever route carried it - and the grade, which cannot say what this version
    // came to, says it cannot (seat nufix2, REVIEW-nu11 NU11R-1): unavailable, never "none yet".
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    let worked = home.control().worked_here(&view);
    assert_eq!(worked.state, UNAVAILABLE);
    assert_eq!(counts(&worked), (0, 0, 0));
    assert_eq!(
        own_report_counts(home.control(), &view, THIS),
        Some((0, 0, 0))
    );
}

/// Seat nufix2 (NU11R-1): a claim beyond the reach on ANOTHER version leaves this version's grade as it is - "none yet"
/// where nothing of any route is placed on it - while the other version, which it is placed on, is unavailable.
#[test]
fn an_advanced_home_s_unroutable_claims_on_another_version_leave_this_one_s_grade_alone() {
    let mut home = Home::new(
        "nufix2-advanced-other",
        &[
            (NOW - 20_000.0, OTHER),
            (NOW - 15_000.0, OTHER),
            (NOW - 1000.0, THIS),
        ],
    );
    for index in 0..2 {
        let at = NOW - 19_000.0 + f64::from(index) * 100.0;
        home.record(at, "recovered", true, &[("last_claim_at", format!("{at}"))]);
    }
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    assert_eq!(home.control().worked_here(&view_of(THIS)).state, NONE_YET);
    assert_eq!(
        home.control().worked_here(&view_of(OTHER)).state,
        UNAVAILABLE
    );
}

/// NU11R-1 (seat nu11r, plans/v0627-rust/REVIEW-nu11.md): on a home with the advanced edition's files every claimed
/// record is "beyond reach" for the Dashboard's report (`by_route(rows, {}, Some(inf))`), which the own report says
/// (`left_out.beyond_reach`) - but the grade drops that count and says "none yet": a computer whose product recovered
/// three times with this Codex is told it recovered none. Design 3.2: "none yet" is for no records; a grade that cannot
/// tell the route of its records says it cannot (unavailable, "-"), never "none yet". Fails on 6e0f51082.
#[test]
fn nu11r_1_an_advanced_home_whose_claims_cannot_be_routed_never_reads_none_yet() {
    let mut home = Home::new("nu11r-1", &[(NOW - 1000.0, THIS)]);
    for index in 0..3 {
        let at = NOW + f64::from(index) * 100.0;
        home.record(at, "recovered", true, &[("last_claim_at", format!("{at}"))]);
    }
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    let view = view_of(THIS);
    // The own report itself says three records were left out as beyond its reach - it does not say "none".
    let told =
        reading::read_all(home.control(), Some(Some(view.clone()))).expect("the own report reads");
    let beyond = match &told {
        Value::Object(map) => match map.get("left_out") {
            Some(Value::Object(left)) => left.get("beyond_reach").cloned(),
            _ => None,
        },
        _ => None,
    };
    assert_eq!(beyond, Some(Value::from(3)));
    let worked = home.control().worked_here(&view);
    assert_ne!(
        worked.state, NONE_YET,
        "NU11R-1: three recoveries whose route the grade cannot tell are shown as \"none yet\""
    );
}

/// Seat nufix2 (REVIEW-nu11 NU11R-4): a record whose `recovery_client_id` holds a client id core does not derive - the
/// second route's fresh one, which the watch keeps as it keeps any queued item's - is still the standard route's: the
/// own report's `another_route` (and so the grade) counts it as before.
#[test]
fn a_record_carrying_a_fresh_client_id_is_still_counted_on_the_standard_route() {
    let mut home = Home::new("nufix2-fresh-client", &[(NOW - 1000.0, THIS)]);
    home.record(
        NOW,
        "recovered",
        true,
        &[(
            "recovery_client_id",
            "0f1e2d3c-4b5a-4968-8776-655443322110".to_owned(),
        )],
    );
    let view = view_of(THIS);
    assert_eq!(counts(&home.control().worked_here(&view)), (1, 0, 0));
    assert_eq!(
        own_report_counts(home.control(), &view, THIS),
        Some((1, 0, 0))
    );
}

/// Seat v23w (v0.6.27-beta.3 live acceptance, V23 note 3): on a PC with the Codex app the watcher names, at every start,
/// the command-line engine first and the app's engine only once it is taken up (minutes later). A recovery on the app's
/// engine that a later start follows is then one the log's engine lines cannot place - the next line names the
/// command-line engine (`next_line_other_version`) - so the own report leaves it out, and the grade, which placed none
/// on the app's engine, said "none yet" over two recoveries made on it. It cannot say "none": unavailable ("-").
#[test]
fn v23w_recoveries_a_later_watcher_start_follows_are_never_read_as_none_yet() {
    const CLI: &str = "codex-cli 0.167.0-alpha.4.1";
    const APP: &str = "codex-cli 0.174.0-alpha.17";
    let mut home = Home::new(
        "v23w-two-engines",
        &[
            (NOW - 1000.0, CLI),
            (NOW - 720.0, APP),
            // The update: the next watcher names the command-line engine first again, then the app's.
            (NOW + 5000.0, CLI),
            (NOW + 5276.0, APP),
        ],
    );
    home.record(NOW, "recovered", true, &[]);
    home.record(NOW + 100.0, "recovered", true, &[]);
    let view = view_of(APP);
    assert_eq!(
        own_report_counts(home.control(), &view, APP),
        Some((0, 0, 0)),
        "the own report cannot place them either (its rule stays as it is)"
    );
    let worked = home.control().worked_here(&view);
    assert_eq!(
        worked.state, UNAVAILABLE,
        "two recoveries on this Codex the log cannot place are not \"none yet\""
    );
    assert_eq!(counts(&worked), (0, 0, 0));
    // The command-line engine the log names after them could be theirs as well: it cannot say "none" either.
    assert_eq!(home.control().worked_here(&view_of(CLI)).state, UNAVAILABLE);
    // The maintainer's home holds the advanced edition's files: the same, not "none yet".
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    assert_eq!(home.control().worked_here(&view).state, UNAVAILABLE);
}

/// Seat v23w: a record the log cannot place whose surrounding engine lines name only other versions - and one older than
/// every line, whose first line after names another - is not this version's: "none yet" stays where nothing else is.
#[test]
fn v23w_unplaced_records_the_log_names_only_other_versions_around_leave_none_yet() {
    const THIRD: &str = "codex-cli 0.165.0";
    let mut home = Home::new(
        "v23w-others-only",
        &[
            (NOW - 20_000.0, OTHER),
            (NOW - 15_000.0, THIRD),
            (NOW - 1000.0, THIS),
        ],
    );
    // Older than every engine line (`no_engine_line_before`), the first line after it names OTHER.
    home.record(NOW - 30_000.0, "recovered", true, &[]);
    // Between OTHER and THIRD (`next_line_other_version`).
    home.record(NOW - 19_000.0, "recovered", true, &[]);
    assert_eq!(home.control().worked_here(&view_of(THIS)).state, NONE_YET);
    // On OTHER, which the log names around both, nothing is placed: it cannot say "none".
    assert_eq!(
        home.control().worked_here(&view_of(OTHER)).state,
        UNAVAILABLE
    );
}

// ------------------------------------------------------------------------------------------------ seat v23w2
// v0.6.27-beta.6 live acceptance V23 (FAIL): "none yet" again over two recoveries History holds on the app's engine. The
// shapes that still gave "none yet" after seat v23w, each with its own check; the own report's counts stay its rule's.

const CLI: &str = "codex-cli 0.167.0-alpha.4.1";
const APP: &str = "codex-cli 0.174.0-alpha.17";

impl Home {
    /// The log rewritten as `lines` ((time, text) in order), each with the logbook's stamp.
    fn log(&self, lines: &[(f64, String)]) {
        let mut text = String::new();
        for (when, line) in lines {
            text.push_str(&format!("[{}] {line}\n", stamp_of(*when)));
        }
        std::fs::write(&self.made.control.paths.log_file, text).unwrap();
    }
}

/// The watcher's engine line, in the words it writes when it has found and checked its engine.
fn engine_line(version: &str) -> String {
    format!(
        "engine {version} passes the engine checks. Delivery is still proven per interruption before anything is \
         marked resumed."
    )
}

/// One watcher run on a PC with the Codex app: its start (as the launcher and the loop write it), the command-line
/// engine first, the app's engine a minute later.
fn app_run(at: f64, app: &str) -> Vec<(f64, String)> {
    vec![
        (
            at,
            "watcher started as a supervised child (pid 4242)".to_owned(),
        ),
        (
            at + 0.5,
            "watcher started (pid 4243, state C:\\Users\\ExampleUser\\.codex-auto-resume\\state)"
                .to_owned(),
        ),
        (at + 1.0, engine_line(CLI)),
        (
            at + 60.0,
            format!(
                "compatibility: acting structurally_compatible, found compatible (engine {app}; data bundled, cache \
                 none)"
            ),
        ),
    ]
}

/// Shape (b): the logs no longer reach back to the recoveries (six files of 1 MB roll over), so no engine line stands
/// before them and the first after is a later start's command-line engine. The first run after them names the app's
/// engine too: "-", not "none yet". A version the logs name only from a later run on is not theirs: "none yet" stays.
#[test]
fn v23w2_recoveries_older_than_every_log_line_on_an_app_pc_are_never_none_yet() {
    const NEWER: &str = "codex-cli 0.175.0";
    let home = {
        let mut home = Home::new("v23w2-rolled", &[]);
        home.record(NOW, "recovered", true, &[]);
        home.record(NOW + 100.0, "recovered", true, &[]);
        home
    };
    let mut lines = Vec::new();
    for run in 0..3 {
        lines.extend(app_run(NOW + 10_000.0 + f64::from(run) * 10_000.0, APP));
    }
    lines.extend(app_run(NOW + 40_000.0, NEWER));
    home.log(&lines);
    let view = view_of(APP);
    assert_eq!(
        own_report_counts(home.control(), &view, APP),
        Some((0, 0, 0)),
        "the own report cannot place them (its rule stays as it is)"
    );
    assert_eq!(
        home.control().worked_here(&view).state,
        UNAVAILABLE,
        "two recoveries the first run after them may have made on this Codex are not \"none yet\""
    );
    assert_eq!(home.control().worked_here(&view_of(CLI)).state, UNAVAILABLE);
    assert_eq!(
        home.control().worked_here(&view_of(NEWER)).state,
        NONE_YET,
        "a Codex first named runs after them was not theirs"
    );
}

/// Shape (a): a health check (`doctor`, `status`) run beside the watcher writes its own discovery's engine - the
/// command-line build - into the watcher's log. Read as the watcher's, those lines placed the recoveries on the
/// command-line engine; by the watcher's own lines they are on the app's engine or cannot be placed.
#[test]
fn v23w2_a_health_check_s_engine_lines_are_not_the_watcher_s() {
    let home = {
        let mut home = Home::new("v23w2-doctor", &[]);
        home.record(NOW, "recovered", true, &[]);
        home.record(NOW + 50.0, "recovered", true, &[]);
        home
    };
    let mut lines = app_run(NOW - 5000.0, APP);
    // Each kind on both sides: the doctor's and the status's lines are both a health check's.
    for (at, command) in [
        (-150.0, "doctor"),
        (-100.0, "status"),
        (200.0, "status"),
        (300.0, "doctor"),
    ] {
        lines.push((
            NOW + at,
            format!("({command}, pid 4321) {}", engine_line(CLI)),
        ));
    }
    lines.extend(app_run(NOW + 5000.0, APP));
    home.log(&lines);
    let view = view_of(APP);
    assert_eq!(
        own_report_counts(home.control(), &view_of(CLI), CLI),
        Some((2, 0, 0)),
        "the own report places them by every engine line, as v0.6.26 did"
    );
    assert_eq!(
        home.control().worked_here(&view).state,
        UNAVAILABLE,
        "recoveries the watcher made while it named this Codex are not \"none yet\""
    );
    // The command-line engine keeps the own report's counts.
    assert_eq!(
        counts(&home.control().worked_here(&view_of(CLI))),
        (2, 0, 0)
    );
}

/// Shape (d): recoveries an advanced route carried (a gate the edition's plug decided, a continuation it sent) are this
/// product's recoveries on this Codex: the grade counts the standard route's alone, so it cannot say what this version
/// came to - "-", never "none yet". Carried on another version, they leave this one's "none yet" alone.
#[test]
fn v23w2_recoveries_another_route_carried_are_never_none_yet() {
    let mut home = Home::new(
        "v23w2-routed",
        &[(NOW - 20_000.0, OTHER), (NOW - 15_000.0, OTHER)],
    );
    home.record(
        NOW - 19_000.0,
        "recovered",
        true,
        &[(
            "gate_eval",
            "{\"thread_available\": [\"PASS\", \"plugged\"]}".to_owned(),
        )],
    );
    assert_eq!(home.control().worked_here(&view_of(THIS)).state, NONE_YET);
    assert_eq!(
        home.control().worked_here(&view_of(OTHER)).state,
        UNAVAILABLE
    );
    let mut home = Home::new("v23w2-routed-here", &[(NOW - 1000.0, THIS)]);
    home.record(
        NOW,
        "recovered",
        true,
        &[(
            "gate_eval",
            "{\"thread_available\": [\"PASS\", \"plugged\"]}".to_owned(),
        )],
    );
    let routed = home.record(NOW + 100.0, "recovered", true, &[]);
    let mark = car_machine::domain::ids::continuation_client_id(&routed);
    rusqlite::Connection::open(home.state().join("state.sqlite"))
        .unwrap()
        .execute(
            "UPDATE interruptions SET recovery_client_id = ?1 WHERE interruption_id = ?2",
            (mark.as_str(), routed.as_str()),
        )
        .unwrap();
    let view = view_of(THIS);
    assert_eq!(
        own_report_counts(home.control(), &view, THIS),
        Some((0, 0, 0))
    );
    let worked = home.control().worked_here(&view);
    assert_eq!(
        worked.state, UNAVAILABLE,
        "two recoveries another route carried on this Codex are not \"none yet\""
    );
    assert_eq!(counts(&worked), (0, 0, 0));
}

/// Shape (c): the log's stamps read nine hours off the records' times (a zone the writer and the reader disagree on)
/// put the recoveries before every line the logs hold: the first run after them names the app's engine - "-".
#[test]
fn v23w2_a_log_read_hours_off_the_records_never_reads_none_yet() {
    const SHIFT: f64 = 9.0 * 3600.0;
    let home = {
        let mut home = Home::new("v23w2-zone", &[]);
        home.record(NOW, "recovered", true, &[]);
        home.record(NOW + 600.0, "recovered", true, &[]);
        home
    };
    let mut lines = Vec::new();
    for run in 0..4 {
        for (when, text) in app_run(NOW - 3600.0 + f64::from(run) * 7200.0, APP) {
            lines.push((when + SHIFT, text));
        }
    }
    home.log(&lines);
    assert_eq!(home.control().worked_here(&view_of(APP)).state, UNAVAILABLE);
}

/// The limit: a run that never took the app's engine up made its recovery on the command-line engine, by the watcher's
/// own lines on both sides of it - the app's engine reads "none yet" and the command-line engine counts it.
#[test]
fn v23w2_a_recovery_the_watcher_s_lines_place_on_another_engine_leaves_none_yet() {
    let home = {
        let mut home = Home::new("v23w2-placed-elsewhere", &[]);
        home.record(NOW, "recovered", true, &[]);
        home
    };
    let mut lines = vec![
        (
            NOW - 5000.0,
            "watcher started (pid 4243, state C:\\Users\\ExampleUser\\.codex-auto-resume\\state)"
                .to_owned(),
        ),
        (NOW - 4999.0, engine_line(CLI)),
    ];
    lines.extend(app_run(NOW + 5000.0, APP));
    home.log(&lines);
    assert_eq!(home.control().worked_here(&view_of(APP)).state, NONE_YET);
    assert_eq!(
        counts(&home.control().worked_here(&view_of(CLI))),
        (1, 0, 0)
    );
}

/// The epoch of a stamp the maintainer's log writes in Korea's time (UTC+9, no summer time).
fn kst(stamp: &str) -> f64 {
    let number = |range: std::ops::Range<usize>| stamp[range].parse::<i64>().unwrap();
    let (year, month, day) = (number(0..4), number(5..7), number(8..10));
    let (hour, minute, second) = (number(11..13), number(14..16), number(17..19));
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (days * 86_400 + hour * 3600 + minute * 60 + second - 9 * 3600) as f64
}

/// Seat v23w2: the maintainer's beta.6 home as the measurement session read it (plans/v0627-beta6-v23-facts.md,
/// redacted): the two 12-09 recoveries with their stored epochs, the advanced edition's files, and one log of 622 KB from
/// 10-20 whose every watcher start writes the command-line engine's pair (`verified`) and the app's pair
/// (`structurally_compatible`) 30-60 s later, with a doctor's pairs between them on 12-08 and 12-10. Diagnostics named the
/// app's engine and read "none yet". With these lines the watcher's last line before each recovery names the app's
/// engine, so a record of the standard route already read "-" (seat v23w); "none yet" came only where the records were
/// not the standard route's - the advanced edition's marker-free continuation (`engine/markerfree.rs`, the plug's
/// `ClientId` delivery) sends through `codex queue` too, under the client id core derives from the record
/// (`ids::continuation_client_id`), which the own report's `another_route` reads as another route's. Both are checked.
#[test]
fn v23w2_the_maintainers_beta6_home_reads_no_none_yet() {
    for marker_free in [false, true] {
        let worked = maintainers_home(marker_free);
        assert_eq!(
            worked.state, UNAVAILABLE,
            "marker-free {marker_free}: {worked:?}"
        );
    }
}

fn maintainers_home(marker_free: bool) -> worked::Worked {
    let mut home = Home::new(&format!("v23w2-maintainer-{marker_free}"), &[]);
    let rows = [
        (
            1796760530.3316717,
            1796763224.8430412,
            1796763235.801012,
            1796766104.823228,
        ),
        (
            1796814668.6223447,
            1796821726.8884,
            1796821735.000894,
            1796822105.2235994,
        ),
    ];
    for (detected, claimed, resumed, outcome) in rows {
        let key = home.record(detected, "recovered", true, &[]);
        let client = if marker_free {
            car_machine::domain::ids::continuation_client_id(&key)
        } else {
            "5f0c3b1e-8a2d-4c6f-9e17-2b3a4c5d6e7f".to_owned()
        };
        rusqlite::Connection::open(home.state().join("state.sqlite"))
            .unwrap()
            .execute(
                "UPDATE interruptions SET detected_at = ?1, last_claim_at = ?2, submitted_at = ?2, resumed_at = ?3, \
                 outcome_at = ?4, recovery_turn_status = 'completed', last_error = 'progress_observed', \
                 uncertain = 1, home_key = '', recovery_client_id = ?5 WHERE interruption_id = ?6",
                (
                    detected,
                    claimed,
                    resumed,
                    outcome,
                    client.as_str(),
                    key.as_str(),
                ),
            )
            .unwrap();
    }
    let advanced = std::path::PathBuf::from(&home.control().paths.advanced_dir);
    std::fs::create_dir_all(&advanced).unwrap();
    std::fs::write(advanced.join(car_config::paths::OWNER_MARKER), b"ours").unwrap();
    let pair = |version: &str, word: &str| {
        vec![
            format!(
                "engine {version} is {word}: the engine checks pass. Delivery is still proven per interruption \
                 before anything is marked resumed."
            ),
            format!(
                "compatibility: acting {word}, found {word} (engine {version}; data cache, cache ok)"
            ),
        ]
    };
    let mut lines: Vec<(f64, String)> = Vec::new();
    // Six weeks of a watcher's lines before (10-20 to 12-08), none of them an engine line, as filler of the log's size.
    let first = kst("2026-10-20 05:59:00");
    for index in 0..5200 {
        lines.push((
            first + f64::from(index) * 900.0,
            "conversation 0a1b2c3d-0001-7000-8000-000000000001 is idle; nothing to recover yet (polled the Codex \
             state database, 0 waiting)"
                .to_owned(),
        ));
    }
    let mut say = |stamp: &str, texts: Vec<String>| {
        for text in texts {
            lines.push((kst(stamp), text));
        }
    };
    let start = |pid: u32| {
        vec![format!(
            "watcher started (pid {pid}, state C:\\Users\\ExampleUser\\.codex-auto-resume\\config)"
        )]
    };
    let doctor = |version: &str| {
        vec![format!(
            "(doctor, pid 9001) engine {version} is verified: the engine checks pass. Delivery is still proven per \
             interruption before anything is marked resumed."
        )]
    };
    for (when, pid) in [
        ("2026-12-08 20:55:42", 100),
        ("2026-12-08 22:47:57", 101),
        ("2026-12-09 00:51:33", 102),
    ] {
        say(when, start(pid));
    }
    say("2026-12-08 20:55:42", pair(CLI, "verified"));
    say("2026-12-08 20:56:19", pair(APP, "structurally_compatible"));
    say("2026-12-08 20:57:26", doctor(CLI));
    say("2026-12-08 20:57:27", doctor(APP));
    say("2026-12-08 22:47:58", pair(CLI, "verified"));
    say("2026-12-08 22:47:58", doctor(CLI));
    say("2026-12-08 22:48:01", doctor(APP));
    say("2026-12-08 22:48:34", pair(APP, "structurally_compatible"));
    say("2026-12-09 00:51:34", pair(CLI, "verified"));
    say("2026-12-09 00:52:13", pair(APP, "structurally_compatible"));
    say(
        "2026-12-09 05:08:50",
        vec!["blocking limit bucket uncertain".to_owned()],
    );
    say(
        "2026-12-09 05:53:45",
        vec!["reserved interruption; submitting continuation via codex queue".to_owned()],
    );
    say(
        "2026-12-09 06:41:44",
        vec!["recovered (progress_observed)".to_owned()],
    );
    say("2026-12-09 17:06:18", start(103));
    say("2026-12-09 17:06:20", pair(CLI, "verified"));
    say("2026-12-09 17:07:07", pair(APP, "structurally_compatible"));
    say(
        "2026-12-09 22:08:47",
        vec!["reserved interruption; submitting continuation via codex queue".to_owned()],
    );
    say(
        "2026-12-09 22:15:05",
        vec!["recovered (progress_observed)".to_owned()],
    );
    say("2026-12-09 23:34:14", start(104));
    say("2026-12-09 23:34:14", pair(CLI, "verified"));
    say("2026-12-09 23:34:49", pair(APP, "structurally_compatible"));
    say("2026-12-10 00:41:44", doctor(CLI));
    say("2026-12-10 00:41:46", doctor(APP));
    say("2026-12-10 00:42:02", start(105));
    say("2026-12-10 00:42:03", pair(CLI, "verified"));
    say("2026-12-10 00:42:38", pair(APP, "structurally_compatible"));
    say("2026-12-10 01:10:46", doctor(CLI));
    say("2026-12-13 03:03:50", start(106));
    say("2026-12-13 03:03:51", pair(CLI, "verified"));
    say("2026-12-13 03:03:54", pair(APP, "structurally_compatible"));
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    home.log(&lines);
    let size = std::fs::metadata(&home.control().paths.log_file)
        .unwrap()
        .len();
    assert!(size > 500_000 && size < 1_000_000, "{size}");
    home.control().worked_here(&view_of(APP))
}
