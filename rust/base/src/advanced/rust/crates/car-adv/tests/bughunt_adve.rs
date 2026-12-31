//! Scripted Codex, clock, request and wake timer. Only the scratch state is real.
#[path = "../examples/advtime/anchor_ops.rs"]
#[allow(dead_code)]
mod anchor_ops;
#[path = "../examples/advtime/common.rs"]
#[allow(dead_code)]
mod common;
#[path = "../examples/advportfix/gil.rs"]
#[allow(dead_code)]
mod gil;
#[path = "../examples/advtime/wake_ops.rs"]
#[allow(dead_code)]
mod wake_ops;

use car_machine::json::{Map, Value};
use common::{Case, get, list};

fn scratch(name: &str, json: &str, run: impl FnOnce(&Map) -> Value) -> Map {
    let home =
        std::env::temp_dir().join(format!("car-v0629-hunt-adve-{name}-{}", std::process::id()));
    let Ok(mut case) = car_machine::compat::loads(json).unwrap().into_object() else {
        panic!("expected scripted case");
    };
    std::fs::create_dir(&home).unwrap();
    case.insert("home".into(), Value::from(home.to_str().unwrap()));
    let result = run(&case);
    std::fs::remove_dir_all(home).unwrap();
    let Ok(result) = result.into_object() else {
        panic!("expected scripted result");
    };
    result
}

#[test]
fn disabling_after_reset_between_idle_reads_cancels_the_request() {
    let result = scratch(
        "anchor",
        r#"{
        "capability":"window_anchor", "armed":["window_anchor"], "now":1800000000.0,
        "asked":{"code":0,"out":"","err":""},
        "setup":[["stamp",["window_anchor","anchor_seen_reset",1799999900],{}]],
        "steps":[["tick"],["run"],
            ["call","set_option",["window_anchor","anchor_after_reset",2],
                {"generation":0,"actor":"dashboard"}],
            ["clock",1800000025.0],["tick"],["run"]],
        "script":{"call:account/read":[{"account":{"type":"chatgpt"}}],
            "call:account/rateLimits/read":[
                {"rateLimitsByLimitId":{"codex":{"primary":{
                    "usedPercent":0,"windowDurationMins":300,"resetsAt":1800018000}}}},
                {"rateLimitsByLimitId":{"codex":{"primary":{
                    "usedPercent":0,"windowDurationMins":300,"resetsAt":1800018025}}}}
            ]}
    }"#,
        |case| {
            let result = anchor_ops::answer("an", case).unwrap().unwrap();
            // Check the Dashboard write actually succeeded before interpreting the log.
            let check = Case::new(case);
            let options = check
                .held
                .state
                .options(&Value::from("window_anchor"))
                .unwrap();
            check.close();
            assert_eq!(options.get("anchor_after_reset"), Some(&Value::from(2)));
            result
        },
    );
    let log = list(get(&result, "log"));
    assert!(
        !log.iter()
            .any(|entry| { list(entry).first() == Some(&Value::from("begin")) }),
        "{log:?}"
    );
}

/// The anchor's two readings twenty-five seconds apart, `setup` before the first and `between` them: how many requests
/// began.
fn anchor_requests(name: &str, setup: &str, now: &str, between: &str) -> usize {
    let result = scratch(
        name,
        &format!(
            r#"{{
        "capability":"window_anchor","armed":["window_anchor"],"now":{now}.0,
        "asked":{{"code":0,"out":"","err":""}},
        "setup":[{setup}],
        "steps":[["tick"],["run"],{between} ["clock",{later}.0],["tick"],["run"]],
        "script":{{"call:account/read":[{{"account":{{"type":"chatgpt"}}}}],
            "call:account/rateLimits/read":[
                {{"rateLimitsByLimitId":{{"codex":{{"primary":{{
                    "usedPercent":0,"windowDurationMins":300,"resetsAt":{reset}}}}}}}}},
                {{"rateLimitsByLimitId":{{"codex":{{"primary":{{
                    "usedPercent":0,"windowDurationMins":300,"resetsAt":{reset_later}}}}}}}}}
            ]}}
    }}"#,
            later = now.parse::<i64>().unwrap() + 25,
            reset = now.parse::<i64>().unwrap() + 18_000,
            reset_later = now.parse::<i64>().unwrap() + 18_025,
        ),
        |case| anchor_ops::answer("an", case).unwrap().unwrap(),
    );
    list(get(&result, "log"))
        .iter()
        .filter(|entry| list(entry).first() == Some(&Value::from("begin")))
        .count()
}

/// ADVE-3's neighbours: nothing changed, the request is made; a picked time taken away, or the whole capability turned
/// off, between the readings, and it is not; a time that stays picked while another goes keeps its own.
#[test]
fn the_request_is_made_only_while_what_brought_it_stands() {
    let seen = r#"["stamp",["window_anchor","anchor_seen_reset",1799999900],{}]"#;
    let now = "1800000000";
    assert_eq!(anchor_requests("anchor-on", seen, now, ""), 1);
    let on = format!(r#"["move",["window_anchor","armed"],{{"actor":"dashboard"}}],{seen}"#);
    assert_eq!(anchor_requests("anchor-armed", &on, now, ""), 1);
    let off = r#"["call","move",["window_anchor","off"],{"actor":"dashboard"}],"#;
    assert_eq!(anchor_requests("anchor-off", &on, now, off), 0);
    let minute = car_adv::engine::anchor::midnight(1_800_000_000.0, &car_platform::localclock::Crt)
        .map(|midnight| (1_800_000_000 - midnight) / 60)
        .unwrap();
    let time =
        car_adv::engine::anchor::encode_time(&Value::from(minute / 60), &Value::from(minute % 60))
            .unwrap();
    // Each write counts the settings' generation up by one.
    let set = |choice: &str, value: i64, generation: i64| {
        format!(
            r#""set_option",["window_anchor","{choice}",{value}],{{"generation":{generation},"actor":"dashboard"}}]"#
        )
    };
    let slot = format!(
        "[{},[{}",
        set("anchor_after_reset", 2, 0),
        set("anchor_at_1", time, 1)
    );
    assert_eq!(anchor_requests("anchor-slot", &slot, now, ""), 1);
    let gone = format!(r#"["call",{},"#, set("anchor_at_1", 1, 2));
    assert_eq!(anchor_requests("anchor-slot-off", &slot, now, &gone), 0);
    let other = format!(r#"["call",{},"#, set("anchor_at_2", time, 2));
    assert_eq!(anchor_requests("anchor-slot-both", &slot, now, &other), 1);
}

#[test]
fn disabling_usage_stop_removes_the_only_reason_to_wake() {
    let result = scratch(
        "wake",
        r#"{
        "capability":"wake_for_reset", "now":1800000000.0,
        "armed":["wake_for_reset","usage_meter","usage_pause"],
        "setup":[
            ["save_meter",[[{"bucket":"codex","window_minutes":300,
                "used_percent":98,"reset_at":1800003600}]],{}],
            ["mark_meter",["codex",300],{"paused_reset_at":1800003600}]],
        "steps":[["tick"],["run"],["due"],
            ["armed",["wake_for_reset","usage_meter"]],
            ["tick"],["run"],["due"]]
    }"#,
        |case| wake_ops::answer("wk", case).unwrap().unwrap(),
    );
    let answers = list(get(&result, "answers"));
    assert_eq!(answers[2], Value::Float(1800003480.0));
    assert_eq!(answers[6], Value::Null);
}

use car_adv::engine::autoswitch::{self, AutoSwitch};
use std::cell::RefCell;

#[derive(Default)]
struct Switches {
    times: Vec<Value>,
    requests: usize,
}

thread_local! {
    static SWITCHES: RefCell<Switches> = RefCell::new(Switches::default());
}

fn switch_requests(name: &str, prior: Vec<Value>, looks: &[f64]) -> usize {
    switches(name, WAITS, prior, looks, &mut |_, _| {}).0
}

const WAITS: &str = r#"{"records_in":[[{"category":"usage_limit","state":"waiting_reset",
    "detected_at":1799999000,"interruption_id":"33333333-3333-4333-8333-333333333333"}]]}"#;

/// A watcher started anew at each of `looks` (`before` it, with its number), core's view scripted by `view`: how many
/// switches were asked for, and the times the ledger keeps.
fn switches(
    name: &str,
    view_text: &str,
    prior: Vec<Value>,
    looks: &[f64],
    before: &mut dyn FnMut(usize, &Case),
) -> (usize, Vec<Value>) {
    // Only this integration test binary installs the hook. No account, token, process
    // inventory, sign-in file or app restart is used. Keep the attempt ledger across looks.
    autoswitch::install_replaced(Box::new(|method, args| {
        SWITCHES.with(|state| {
            let mut state = state.borrow_mut();
            Some(Ok(match method {
                "store.intent" | "swap.recover" | "why_not" => Value::Null,
                "waiting" => return None,
                "store.attempts" => Value::Array(state.times.clone()),
                "store.note_attempts" => {
                    state.times = list(&args[0]);
                    Value::Null
                }
                "choose" => Value::from(if state.requests == 0 {
                    "second"
                } else {
                    "third"
                }),
                "swap.switch" => {
                    state.requests += 1;
                    Value::from("switched")
                }
                _ => panic!("unexpected account call {method}"),
            }))
        })
    }));
    SWITCHES.with(|state| {
        *state.borrow_mut() = Switches {
            times: prior,
            requests: 0,
        }
    });
    scratch(
        name,
        &format!(
            r#"{{"capability":"account_auto_switch","armed":["account_auto_switch","account_switch"],
            "view":{view_text}}}"#
        ),
        |case| {
            let made = Case::new(case);
            let view = wake_ops::StandView::new(get(case, "view"), made.log.clone());
            for (nth, &now) in looks.iter().enumerate() {
                // A view that names `{nth}` is one of its own for each look.
                let own = view_text.contains("{nth}").then(|| {
                    let text = view_text.replace("{nth}", &nth.to_string());
                    let script = car_machine::compat::loads(&text).unwrap();
                    wake_ops::StandView::new(&script, made.log.clone())
                });
                let view = own.as_ref().unwrap_or(&view);
                *common::lock(&made.clock) = now;
                before(nth, &made);
                let home = std::path::PathBuf::from(&made.paths.home).join("codex");
                let mut seams = autoswitch::live_seams(&made.paths);
                seams.home = Box::new(move || Ok(home.clone()));
                seams.read_real = Box::new(|| panic!("account read"));
                seams.hands.busy = Box::new(|| panic!("busy read"));
                seams.hands.idle = Box::new(|| panic!("idle read"));
                seams.hands.restart = Some(Box::new(|_| panic!("restart")));
                let code = AutoSwitch::new(seams);
                made.held
                    .scoped(&mut |scoped| code.look(scoped, view, now).unwrap());
            }
            made.close();
            Value::Object(Map::new())
        },
    );
    SWITCHES.with(|state| {
        let state = state.borrow();
        (state.requests, state.times.clone())
    })
}

fn usage_wait(ids: &[&str]) -> String {
    let rows: Vec<String> = ids
        .iter()
        .map(|id| {
            format!(
                r#"{{"category":"usage_limit","state":"waiting_reset","detected_at":1799999000,
                "interruption_id":"{id}"}}"#
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// ADVE-9: a set another came after is still one that was tried.
#[test]
fn a_set_tried_before_another_is_not_tried_again() {
    let (one, both) = (usage_wait(&["one"]), usage_wait(&["one", "two"]));
    // Two reads of the waiting rows for a look that tries, one for a look that does not.
    let view = format!(r#"{{"records_in":[{one},{one},{both},{both},{one}]}}"#);
    let looks = [1800000000.0, 1800000060.0, 1800000120.0, 1800000180.0];
    let (requests, _) = switches("sets-before", &view, vec![], &looks, &mut |_, _| {});
    assert_eq!(requests, 2);
}

/// ADVE-9's neighbours: any number of restarts, and the same two waits in another order, are one try; a wait that joined
/// is a new set and gets its own.
#[test]
fn each_set_of_waits_is_tried_once_however_often_the_watcher_starts() {
    let (one, two) = (usage_wait(&["one", "two"]), usage_wait(&["two", "one"]));
    let more = usage_wait(&["one", "two", "three"]);
    // Two reads of the waiting rows for a look that tries, one for a look that does not.
    let view = format!(r#"{{"records_in":[{one},{one},{two},{one},{more},{more},{more}]}}"#);
    let looks: Vec<f64> = (0..5).map(|n| 1800000000.0 + 60.0 * f64::from(n)).collect();
    let mut seen = Vec::new();
    let (requests, _) = switches("sets", &view, vec![], &looks, &mut |_, _| {
        seen.push(SWITCHES.with(|state| state.borrow().requests));
    });
    assert_eq!(seen, [0, 1, 1, 1, 2]);
    assert_eq!(requests, 2);
}

/// The search for an account with room can outlast the wait it is for, and the person's yes: neither then switches, and
/// the set may be tried again later.
#[test]
fn nothing_is_switched_when_the_wait_or_the_yes_went_during_the_search() {
    let wait = usage_wait(&["one"]);
    let gone = format!(r#"{{"records_in":[{wait},[]]}}"#);
    let at = [1800000000.0];
    assert_eq!(switches("gone", &gone, vec![], &at, &mut |_, _| {}).0, 0);
    // `why_not` is replaced here and reads no settings: the first read is the one after the search. The first look finds
    // recovery paused there; the next, on again, tries the same set.
    let paused =
        format!(r#"{{"records_in":[{wait}],"settings":[{{"enabled":false}},{{"enabled":true}}]}}"#);
    let twice = [1800000000.0, 1800000060.0, 1800000120.0];
    let mut seen = Vec::new();
    let mut before = |_: usize, _: &Case| {
        seen.push(SWITCHES.with(|state| state.borrow().requests));
    };
    let (requests, _) = switches("paused", &paused, vec![], &twice, &mut before);
    assert_eq!((seen, requests), (vec![0, 0, 1], 1));
    let off = format!(r#"{{"records_in":[{wait}]}}"#);
    let mut turned = |_: usize, made: &Case| {
        for state in ["armed", "off"] {
            let dashboard = car_adv_store::state::arming::Move {
                actor: Value::from("dashboard"),
                ..Default::default()
            };
            let id = Value::from("account_auto_switch");
            made.held
                .state
                .move_capability(&id, &Value::from(state), &dashboard)
                .unwrap();
        }
    };
    assert_eq!(
        switches("turned-switch", &off, vec![], &at, &mut turned).0,
        0
    );
}

#[test]
fn a_watcher_restart_does_not_switch_twice_for_the_same_wait() {
    assert_eq!(
        switch_requests("episode", vec![], &[1800000000.0, 1800000060.0]),
        1
    );
}

#[test]
fn setting_the_clock_back_does_not_reopen_the_ten_switch_allowance() {
    // Ten switches six minutes apart, then a one-hour correction of a fast clock.
    let prior = (1..=10)
        .map(|i| Value::from(1800000000 + 360 * i))
        .collect();
    assert_eq!(switch_requests("clock", prior, &[1800000000.0]), 0);
}

/// ADVE-10's neighbours: the ten ahead of a clock set back age from the correction and are over a day later; a clock two
/// days ahead for one switch does not forget the ten of today; and nine still leave the tenth.
#[test]
fn a_changed_clock_neither_adds_switches_nor_stops_them_for_days() {
    let made = |count: i64, from: i64| -> Vec<Value> {
        (0..count).map(|i| Value::from(from + i)).collect()
    };
    let start = 1_800_000_000;
    let at = |seconds: i64| (start + seconds) as f64;
    let id = |n: usize| usage_wait(&[&format!("wait-{n}")]);
    let each = |n: usize| {
        let rows: Vec<String> = (0..n).flat_map(|n| [id(n), id(n)]).collect();
        format!(r#"{{"records_in":[{}]}}"#, rows.join(","))
    };
    // Ten made ten days ahead. Set back: none now, none an hour later, one a day after the correction. A set of its own
    // for each look.
    let own = format!(r#"{{"records_in":[{}]}}"#, usage_wait(&["wait-{nth}"]));
    let ahead = made(10, start + 864_000);
    let looks = [at(0), at(3_600), at(86_399), at(86_401)];
    let (requests, _) = switches("ahead", &own, ahead, &looks, &mut |_, _| {});
    assert_eq!(requests, 1);
    // Ten made today; the clock says two days on for one look, then is right again.
    let today = made(10, start - 3_600);
    let looks = [at(172_800), at(60)];
    let (requests, times) = switches("forward", &own, today.clone(), &looks, &mut |_, _| {});
    assert_eq!(requests, 1, "{times:?}");
    // Two days back for one look, then right again: today's ten are today's still.
    let looks = [at(-172_800), at(60)];
    let (requests, times) = switches("back", &own, today.clone(), &looks, &mut |_, _| {});
    assert_eq!((requests, &times), (0, &today));
    let (requests, _) = switches(
        "nine",
        &each(2),
        made(9, start - 3_600),
        &[at(0), at(60)],
        &mut |_, _| {},
    );
    assert_eq!(requests, 1);
}

#[path = "../examples/advusage/world.rs"]
#[allow(dead_code)]
mod world;

use car_adv::engine::{supervise::Direct, usage::Bound, usagestop::UsageStop};
use car_adv_policy::statement::Catalogs;
use std::sync::Arc;
use world::{ScriptView, Shared};

#[derive(Debug)]
struct Links;
impl car_config::Links for Links {
    fn is_symlink(&self, path: &std::path::Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

const THREAD: &str = "11111111-1111-4111-8111-111111111111";

fn stop(made: &Case, shared: &Arc<Shared>) -> UsageStop {
    let held = made.held.clone();
    let mut stop = UsageStop::new(made.paths.clone(), shared.world_of());
    stop.bind_to(Bound::new(Arc::new(move |act| {
        held.scoped(act);
        true
    })));
    stop
}

fn turns(status: &str) -> Map {
    car_machine::compat::loads(&format!(
        r#"{{
        "source":{{"latest":{{"{THREAD}":{{}}}}}},
        "turns":{{"running":["{THREAD}"],"latest":{{"{THREAD}":{{
            "status":"{status}","ordinal":42,"turn_id":"22222222-2222-4222-8222-222222222222"
        }}}}}}
    }}"#
    ))
    .unwrap()
    .into_object()
    .unwrap_or_else(|_| unreachable!())
}

fn usage_case(name: &str, run: impl FnOnce(&Case, &Arc<Shared>)) -> Vec<Value> {
    let result = scratch(
        name,
        r#"{
        "capability":"usage_pause","now":1800000000.0,
        "armed":["usage_meter","usage_pause"],
        "setup":[["save_meter",[[{"bucket":"codex","window_minutes":300,
            "used_percent":98,"reset_at":1800003600}]],{}]]
    }"#,
        |case| {
            let made = Case::new(case);
            let shared = Shared::new(
                Value::Object(turns("inProgress")),
                Arc::new(Catalogs::new(
                    car_machine::pytext::py_str(get(case, "home")),
                    Box::new(|| "en".to_owned()),
                )),
            );
            run(&made, &shared);
            made.close();
            common::object(vec![("log", shared.take_log())])
        },
    );
    list(get(&result, "log"))
}

fn calls(log: &[Value], name: &str) -> usize {
    log.iter()
        .filter(|entry| list(entry).first() == Some(&Value::from(name)))
        .count()
}

#[test]
fn a_restart_does_not_resend_an_unconfirmed_after_reset_start() {
    let log = usage_case("restart", |made, shared| {
        made.held
            .state
            .add_continuation(
                &Value::from("a".repeat(64)),
                &Value::from("usage_pause"),
                &Value::from("after_reset"),
                &Value::from(THREAD),
                &Value::from("Continue."),
                &Value::from(42),
                &Value::from(300),
                &Value::Null,
            )
            .unwrap();
        let mut script = turns("interrupted");
        script.insert(
            "ipc".into(),
            car_machine::compat::loads(r#"{"start":["unconfirmed","started"]}"#).unwrap(),
        );
        shared.merge(&script);
        // The first write timed out. Only one second passes and the new turn has not appeared yet.
        for at in [1800003700.0, 1800003701.0] {
            *common::lock(&made.clock) = at;
            stop(made, shared).with(|inner| {
                inner
                    .after_reset(&ScriptView(shared), &mut shared.guards())
                    .unwrap();
            });
        }
    });
    assert_eq!(calls(&log, "ipc.start"), 1, "{log:?}");
}

#[test]
fn the_stop_skips_a_conversation_switched_off_before_the_errand() {
    let log = usage_case("off", |made, shared| {
        let view = ScriptView(shared);
        stop(made, shared).with(|inner| {
            let (targets, window) = inner.tick_errand(&view).unwrap();
            assert_eq!(targets.len(), 1);
            let mut changed = Map::new();
            changed.insert(
                "view".into(),
                common::object(vec![(
                    "enabled",
                    common::object(vec![(THREAD, Value::Bool(false))]),
                )]),
            );
            shared.merge(&changed);
            inner
                .run(&view, &mut shared.guards(), targets, window)
                .unwrap();
        });
    });
    assert_eq!(calls(&log, "ipc.stop"), 0, "{log:?}");
}

#[test]
fn an_unreadable_running_list_does_not_silently_consume_the_stop() {
    let log = usage_case("busy", |made, shared| {
        let view = ScriptView(shared);
        let mut busy = Map::new();
        busy.insert(
            "turns".into(),
            car_machine::compat::loads(r#"{"running":{"raise":"TurnsUnavailable"}}"#).unwrap(),
        );
        shared.merge(&busy);
        stop(made, shared).with(|inner| {
            assert!(inner.tick_errand(&view).is_none());
            assert!(inner.core.holding().unwrap());
            shared.merge(&turns("inProgress"));
            *common::lock(&made.clock) += 30.0;
            if let Some((targets, window)) = inner.tick_errand(&view) {
                inner
                    .run(&view, &mut shared.guards(), targets, window)
                    .unwrap();
            }
            if !inner.notices(1800000030.0).is_empty() {
                shared.note(vec![Value::from("notice")]);
            }
        });
    });
    assert!(
        calls(&log, "ipc.stop") == 1 || calls(&log, "notice") == 1,
        "{log:?}"
    );
}

const OTHER: &str = "44444444-4444-4444-8444-444444444444";

/// Both conversations, each with its latest turn as `status`.
fn both(status: &str) -> Map {
    car_machine::compat::loads(&format!(
        r#"{{
        "source":{{"latest":{{"{THREAD}":{{}},"{OTHER}":{{}}}}}},
        "turns":{{"running":["{THREAD}","{OTHER}"],"latest":{{
            "{THREAD}":{{"status":"{status}","ordinal":42,"turn_id":"22222222-2222-4222-8222-222222222222"}},
            "{OTHER}":{{"status":"{status}","ordinal":42,"turn_id":"55555555-5555-4555-8555-555555555555"}}}}}}
    }}"#
    ))
    .unwrap()
    .into_object()
    .unwrap_or_else(|_| unreachable!())
}

fn merged(shared: &Shared, name: &str, value: &str) {
    let mut change = Map::new();
    change.insert(name.into(), car_machine::compat::loads(value).unwrap());
    shared.merge(&change);
}

/// `answers` of the app to each start, the watcher started anew at each of `looks` (seconds after the first): how many
/// starts were written after each look. Two conversations wait.
fn restarts(name: &str, answers: &str, looks: &[f64]) -> Vec<usize> {
    let mut starts = Vec::new();
    usage_case(name, |made, shared| {
        for (thread, letter) in [(THREAD, "a"), (OTHER, "b")] {
            made.held
                .state
                .add_continuation(
                    &Value::from(letter.repeat(64)),
                    &Value::from("usage_pause"),
                    &Value::from("after_reset"),
                    &Value::from(thread),
                    &Value::from("Continue."),
                    &Value::from(42),
                    &Value::from(300),
                    &Value::Null,
                )
                .unwrap();
        }
        shared.merge(&both("interrupted"));
        merged(shared, "ipc", &format!(r#"{{"start":{answers}}}"#));
        for at in looks {
            *common::lock(&made.clock) = 1800003700.0 + at;
            stop(made, shared).with(|inner| {
                inner
                    .after_reset(&ScriptView(shared), &mut shared.guards())
                    .unwrap();
            });
            starts.push(calls(&list(&shared.take_log()), "ipc.start"));
        }
    });
    starts
}

/// ADVE-6's neighbours, with two that wait: a start whose answer was not seen is asked again once its wait is over and
/// not before, whatever restarts there are; one the app never took is no start, and one that began is over.
#[test]
fn a_start_in_doubt_keeps_its_wait_across_restarts() {
    assert_eq!(
        restarts(
            "doubt",
            r#"["unconfirmed","unconfirmed","started","started"]"#,
            &[0.0, 1.0, 200.0, 299.0, 301.0, 302.0]
        ),
        [2, 0, 0, 0, 2, 0]
    );
    // The second answer not seen either: the wait is the doubled one, as without a restart.
    assert_eq!(
        restarts(
            "doubled",
            r#"["unconfirmed","unconfirmed","unconfirmed","unconfirmed","started"]"#,
            &[0.0, 301.0, 602.0, 900.0, 902.0]
        ),
        [2, 2, 0, 0, 2]
    );
    assert_eq!(
        restarts(
            "mixed",
            r#"["unconfirmed","started","started"]"#,
            &[0.0, 1.0, 301.0]
        ),
        [2, 0, 1]
    );
    assert_eq!(
        restarts(
            "refused",
            r#"["no_client","!no_pipe","started","started"]"#,
            &[0.0, 1.0, 2.0]
        ),
        [2, 2, 0]
    );
}

/// The stop's tick, `between`, then its errand: the log, and whether a person was told.
fn stopped_after(name: &str, between: impl FnOnce(&Case, &Shared)) -> (usize, bool) {
    let mut told = false;
    let log = usage_case(name, |made, shared| {
        shared.merge(&both("inProgress"));
        let view = ScriptView(shared);
        stop(made, shared).with(|inner| {
            let (targets, window) = inner.tick_errand(&view).unwrap();
            assert_eq!(targets.len(), 2);
            between(made, shared);
            inner
                .run(&view, &mut shared.guards(), targets, window)
                .unwrap();
            told = !inner.notices(1800000000.0).is_empty();
        });
    });
    (calls(&log, "ipc.stop"), told)
}

/// ADVE-7's neighbours: one of two switched off leaves the other's stop; whether one is on not being known is no yes,
/// and is said; the whole capability turned off stops nothing.
#[test]
fn each_conversation_is_asked_again_right_before_its_own_stop() {
    assert_eq!(stopped_after("both", |_, _| {}).0, 2);
    let one = format!(r#"{{"enabled":{{"{THREAD}":false}}}}"#);
    let off = stopped_after("one", |_, shared| merged(shared, "view", &one));
    assert_eq!(off.0, 1);
    let unknown = format!(r#"{{"enabled":{{"{THREAD}":"raise"}}}}"#);
    let unread = stopped_after("unread", |_, shared| merged(shared, "view", &unknown));
    assert_eq!(unread, (1, true));
    let turned = stopped_after("turned", |made, _| {
        for state in ["armed", "off"] {
            let dashboard = car_adv_store::state::arming::Move {
                actor: Value::from("dashboard"),
                ..Default::default()
            };
            made.held
                .state
                .move_capability(&Value::from("usage_pause"), &Value::from(state), &dashboard)
                .unwrap();
        }
    });
    assert_eq!(turned, (0, false));
}

/// Ticks thirty seconds apart, the list of running turns unreadable for the first `unread`: the stops asked for and the
/// notices, over `ticks`.
fn owed(name: &str, unread: usize, ticks: usize) -> (usize, usize) {
    let mut notices: Vec<Value> = Vec::new();
    let log = usage_case(name, |made, shared| {
        let view = ScriptView(shared);
        stop(made, shared).with(|inner| {
            for tick in 0..ticks {
                if tick < unread {
                    merged(
                        shared,
                        "turns",
                        r#"{"running":{"raise":"TurnsUnavailable"}}"#,
                    );
                } else {
                    shared.merge(&turns("inProgress"));
                }
                if let Some((targets, window)) = inner.tick_errand(&view) {
                    inner
                        .run(&view, &mut shared.guards(), targets, window)
                        .unwrap();
                }
                for notice in inner.notices(1800000000.0 + 30.0 * tick as f64) {
                    if format!("{notice:?}").contains("not_stopped") && !notices.contains(&notice) {
                        notices.push(notice);
                    }
                }
                *common::lock(&made.clock) += 30.0;
            }
        });
    });
    (calls(&log, "ipc.stop"), notices.len())
}

/// ADVE-8's neighbours: readable at once, one stop; unreadable a while, one stop and nothing said; unreadable for longer
/// than the stop is owed, said once and never stopped late.
#[test]
fn a_stop_owed_is_made_once_or_said_once() {
    assert_eq!(owed("owed-0", 0, 4), (1, 0));
    assert_eq!(owed("owed-3", 3, 6), (1, 0));
    assert_eq!(owed("owed-long", 14, 20), (0, 1));
}

/// The stop owed as the list cannot be read, then `after` seconds later - by a watcher started anew where `restart` - the
/// list readable and a conversation running: the stops asked for, and whether the person was told.
fn owed_after(name: &str, after: f64, restart: bool) -> (usize, bool) {
    let mut told = false;
    let log = usage_case(name, |made, shared| {
        let view = ScriptView(shared);
        merged(
            shared,
            "turns",
            r#"{"running":{"raise":"TurnsUnavailable"}}"#,
        );
        let mut held = stop(made, shared);
        held.with(|inner| assert!(inner.tick_errand(&view).is_none()));
        shared.merge(&turns("inProgress"));
        *common::lock(&made.clock) += after;
        if restart {
            held = stop(made, shared);
        }
        held.with(|inner| {
            for _ in 0..2 {
                if let Some((targets, window)) = inner.tick_errand(&view) {
                    inner
                        .run(&view, &mut shared.guards(), targets, window)
                        .unwrap();
                }
            }
            let said = format!("{:?}", inner.notices(1800000000.0 + after));
            told = said.contains("not_stopped");
        });
        // Whatever came of it, the next watcher owes nothing.
        let next = stop(made, shared);
        next.with(|inner| assert!(inner.tick_errand(&view).is_none()));
    });
    (calls(&log, "ipc.stop"), told)
}

/// ADVE-8: a stop still owed outlives a restart; one owed for too long - the PC slept - stops no work begun since.
#[test]
fn a_stop_owed_outlives_a_restart_and_is_never_made_late() {
    assert_eq!(owed_after("owed-soon", 60.0, false), (1, false));
    assert_eq!(owed_after("owed-restart", 60.0, true), (1, false));
    assert_eq!(owed_after("owed-slept", 600.0, false), (0, true));
    assert_eq!(owed_after("owed-both", 600.0, true), (0, true));
}

/// ADVE-4: turned off after the tick that brought the errand, the stop's window is no reason either.
#[test]
fn a_capability_turned_off_since_the_tick_is_no_reason_to_wake() {
    let due = |name: &str, state: &str| {
        let result = scratch(
            name,
            &format!(
                r#"{{"capability":"wake_for_reset","now":1800000000.0,
                "armed":["wake_for_reset","usage_meter","usage_pause"],
                "setup":[["move",["usage_pause","armed"],{{"actor":"dashboard"}}],
                    ["save_meter",[[{{"bucket":"codex","window_minutes":300,
                        "used_percent":98,"reset_at":1800003600}}]],{{}}],
                    ["mark_meter",["codex",300],{{"paused_reset_at":1800003600}}]],
                "steps":[["tick"],["call","move",["usage_pause","{state}"],{{"actor":"dashboard"}}],
                    ["run"],["due"]]}}"#
            ),
            |case| wake_ops::answer("wk", case).unwrap().unwrap(),
        );
        list(get(&result, "answers"))[3].clone()
    };
    assert_eq!(due("wake-since-on", "armed"), Value::Float(1800003480.0));
    assert_eq!(due("wake-since-off", "off"), Value::Null);
}

/// ADVE-4's neighbours: turned on again, the held window is a reason again; and a reset message's own reason stays when
/// the stop's goes.
#[test]
fn a_held_window_is_a_reason_to_wake_only_while_the_stop_is_on() {
    let result = scratch(
        "wake-again",
        r#"{
        "capability":"wake_for_reset", "now":1800000000.0,
        "armed":["wake_for_reset","usage_meter"],
        "setup":[
            ["save_meter",[[{"bucket":"codex","window_minutes":300,
                "used_percent":98,"reset_at":1800003600}]],{}],
            ["mark_meter",["codex",300],{"paused_reset_at":1800003600}]],
        "steps":[["tick"],["run"],["due"],
            ["armed",["wake_for_reset","usage_meter","usage_pause"]],
            ["tick"],["run"],["due"]]
    }"#,
        |case| wake_ops::answer("wk", case).unwrap().unwrap(),
    );
    let answers = list(get(&result, "answers"));
    assert_eq!(answers[2], Value::Null);
    assert_eq!(answers[6], Value::Float(1800003480.0));
}

/// A frame that comes in parts has the one wait it was asked with, not one for each part.
#[cfg(windows)]
#[test]
fn a_frame_in_slow_parts_is_given_up_at_its_one_deadline() {
    use car_adv_codex::codex::ipc::{Channel, Fail, Stop};
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let name = format!("car-v0629-hunt-adve-{}", std::process::id());
    let script = format!(
        "$p = New-Object IO.Pipes.NamedPipeServerStream('{name}', 'InOut', 1, 'Byte', 'Asynchronous'); \
         $p.WaitForConnection(); $p.Write([byte[]](20,0,0,0), 0, 4); \
         try {{ foreach ($n in 1..20) {{ Start-Sleep -Milliseconds 300; $p.WriteByte(32); $p.Flush() }} }} catch {{}}"
    );
    let serve = || {
        std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .unwrap()
    };
    let mut server = serve();
    let pipe = format!(r"\\.\pipe\{name}");
    let began = std::time::Instant::now();
    let mut channel = loop {
        match Channel::open_trusting(Some(&pipe), &mut |_| true) {
            Ok(channel) => break channel,
            // The script serves one caller and ends: one that ended before we got through is started again. A runner
            // busy with the other tests has taken a minute to start PowerShell.
            Err(_) if began.elapsed().as_secs() < 180 => {
                if server.try_wait().unwrap().is_some() {
                    server = serve();
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(error) => {
                let _ = server.kill();
                panic!("no scripted pipe: {error:?}")
            }
        }
    };
    let asked = std::time::Instant::now();
    let found = channel.read(1.5);
    let took = asked.elapsed().as_secs_f64();
    channel.close();
    let _ = server.kill();
    let _ = server.wait();
    assert!(
        matches!(found, Err(Fail::Word(Stop::NoAnswer))),
        "{found:?}"
    );
    assert!(took < 4.0, "{took}");
}

/// `capability`'s binding to the case's own state.
fn binding(made: &Case) -> car_adv::capabilities::Binding {
    let held = made.held.clone();
    car_adv::capabilities::Binding::scope(
        &made.held.capability,
        Arc::new(move |act| {
            held.scoped(act);
            true
        }),
    )
}

/// The errand `code` answers a tick with, run after `between`.
fn errand_after(
    code: &mut dyn car_adv::capabilities::Code,
    made: &Case,
    shared: &Arc<Shared>,
    between: impl FnOnce(&Case, &Shared),
) {
    use car_adv::capabilities::Said;
    code.bind(binding(made));
    let view = ScriptView(shared);
    let Ok(Said::Errand(errand)) = code.tick(&view) else {
        panic!("no errand");
    };
    between(made, shared);
    errand.run(&view, &mut shared.guards()).unwrap();
}

fn turned_off(made: &Case) {
    for state in ["armed", "off"] {
        let dashboard = car_adv_store::state::arming::Move {
            actor: Value::from("dashboard"),
            ..Default::default()
        };
        made.held
            .state
            .move_capability(
                &Value::from(made.held.capability.as_str()),
                &Value::from(state),
                &dashboard,
            )
            .unwrap();
    }
}

/// The gap of ADVE-3 and ADVE-7 in steer_send and open_to_send: turned off after the tick found something to do, or (a
/// steer) whether its conversation is on not being known, and nothing is written into Codex or opened.
#[test]
fn a_steer_and_an_open_are_asked_again_right_before_they_act() {
    use car_adv::engine::{opentarget, steer};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let steers = |name: &str, between: &dyn Fn(&Case, &Shared)| {
        let sent = Arc::new(AtomicUsize::new(0));
        let count = sent.clone();
        let during = name == "steer-during";
        scratch(
            name,
            r#"{"capability":"steer_send","now":1800000000.0,"armed":["steer_send"]}"#,
            |case| {
                let made = Case::new(case);
                let shared = Shared::new(
                    Value::Object(Map::new()),
                    Arc::new(Catalogs::new(String::new(), Box::new(|| "en".to_owned()))),
                );
                let writing = shared.clone();
                let at_write = name == "steer-at-write";
                let reading = shared.clone();
                let (thread, client) = (Value::from(THREAD), Value::from(OTHER));
                made.held
                    .state
                    .add_steer(
                        &thread,
                        &Value::from("Also this."),
                        &client,
                        &Value::Null,
                        &Value::Null,
                    )
                    .unwrap();
                let world = steer::SteerWorld {
                    steer: Arc::new(move |_, _, _, guard| {
                        if at_write {
                            let off = format!(r#"{{"enabled":{{"{THREAD}":false}}}}"#);
                            merged(&writing, "view", &off);
                        }
                        guard(&mut |permitted| {
                            if permitted {
                                count.fetch_add(1, Ordering::SeqCst);
                            }
                            Value::Null
                        })
                        .unwrap();
                        Ok("steered".to_owned())
                    }),
                    status: Arc::new(|_| Some("inProgress".to_owned())),
                    started: Arc::new(|_| Value::from(1_799_999_000)),
                    holders: Arc::new(|_| Some(1)),
                    app_holds: Arc::new(move |_| {
                        if during {
                            let off = format!(r#"{{"enabled":{{"{THREAD}":false}}}}"#);
                            merged(&reading, "view", &off);
                        }
                        true
                    }),
                    ..steer::SteerWorld::bare()
                };
                let mut code = steer::SteerSend::new(made.paths.clone(), world);
                errand_after(&mut code, &made, &shared, between);
                made.close();
                Value::Object(Map::new())
            },
        );
        sent.load(Ordering::SeqCst)
    };
    assert_eq!(steers("steer-on", &|_, _| {}), 1);
    assert_eq!(steers("steer-off", &|made, _| turned_off(made)), 0);
    let unknown = format!(r#"{{"enabled":{{"{THREAD}":"raise"}}}}"#);
    assert_eq!(
        steers("steer-unknown", &|_, shared| merged(
            shared, "view", &unknown
        )),
        0
    );
    // The conversation turned off while Codex's own state was read.
    assert_eq!(steers("steer-during", &|_, _| {}), 0);
    assert_eq!(steers("steer-at-write", &|_, _| {}), 0);

    let opens = |name: &str, between: &dyn Fn(&Case, &Shared)| {
        let opened = Arc::new(AtomicUsize::new(0));
        let count = opened.clone();
        scratch(
            name,
            r#"{"capability":"open_to_send","now":1800000000.0,"armed":["open_to_send"]}"#,
            |case| {
                let made = Case::new(case);
                let shared = Shared::new(
                    Value::Object(Map::new()),
                    Arc::new(Catalogs::new(String::new(), Box::new(|| "en".to_owned()))),
                );
                merged(
                    &shared,
                    "view",
                    &format!(
                        r#"{{"records":[{{"state":"waiting_reset","thread_id":"{THREAD}","interruption_id":"one",
                        "gate_eval":"{{\"thread_available\":[\"WAIT\",\"notLoaded\"]}}"}}]}}"#
                    ),
                );
                let world = opentarget::OpenWorld {
                    idle_seconds: Arc::new(|| Some(1e6)),
                    handler_registered: Arc::new(|| true),
                    app_running: Arc::new(|| Some(true)),
                    open_link: Arc::new(move |_| {
                        count.fetch_add(1, Ordering::SeqCst);
                        Ok(true)
                    }),
                    app_holds: Arc::new(|_| Some(false)),
                };
                let mut code = opentarget::OpenTarget::new(made.paths.clone(), world);
                errand_after(&mut code, &made, &shared, between);
                made.close();
                Value::Object(Map::new())
            },
        );
        opened.load(Ordering::SeqCst)
    };
    assert_eq!(opens("open-on", &|_, _| {}), 1);
    assert_eq!(opens("open-off", &|made, _| turned_off(made)), 0);
}

#[test]
fn a_stop_completed_before_restart_does_not_stop_the_next_turn() {
    let log = usage_case("case-owed", |made, shared| {
        let view = ScriptView(shared);
        merged(shared, "ipc", r#"{"stop":["stopped","stopped"]}"#);
        for n in 0..2 {
            if n == 1 {
                *common::lock(&made.clock) += 10.0;
                merged(
                    shared,
                    "turns",
                    &format!(
                        r#"{{"running":["{THREAD}"],"latest":{{"{THREAD}":{{
                    "status":"inProgress","ordinal":43,"turn_id":"33333333-3333-4333-8333-333333333333"
                }}}}}}"#
                    ),
                );
            }
            stop(made, shared).with(|inner| {
                if let Some((targets, window)) = inner.tick_errand(&view) {
                    inner
                        .run(&view, &mut shared.guards(), targets, window)
                        .unwrap();
                }
            });
        }
    });
    assert_eq!(calls(&log, "ipc.stop"), 1);
}

#[test]
fn a_stale_stop_does_not_end_the_other_windows_turn() {
    usage_case("case-newer", |made, shared| {
        let state = &made.held.state;
        for (letter, ordinal, minutes) in [("a", 41, 300), ("b", 42, 10080)] {
            assert!(
                state
                    .add_continuation(
                        &letter.repeat(64).into(),
                        &"usage_pause".into(),
                        &"after_reset".into(),
                        &THREAD.into(),
                        &"Continue.".into(),
                        &Value::from(ordinal),
                        &Value::from(minutes),
                        &Value::Null
                    )
                    .unwrap()
            );
        }
        stop(made, shared).with(|inner| {
            inner
                .after_reset(&ScriptView(shared), &mut shared.guards())
                .unwrap();
        });
        let rows = state
            .continuations(&"usage_pause".into(), &THREAD.into(), &Value::Bool(true))
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["ordinal"], Value::from(42));
    });
}

#[test]
fn a_message_one_reset_away_is_reason_enough_to_wake() {
    let result = scratch(
        "case-wake",
        r#"{
        "capability":"wake_for_reset","now":1800000000.0,
        "armed":["wake_for_reset","reset_message"],
        "setup":[["add_reset_rule",["reset_message","codex",300,2],{
            "thread_id":"11111111-1111-4111-8111-111111111111","words":"Continue.",
            "record_id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],
            ["change_rule",[1],{"base":3,"adopted_at":1799999900}],
            ["save_windows",[[{"bucket":"codex","minutes":300,"open_reset_at":1800003600,
                "open_full":0,"last_closed_at":1799999000,"resets":4,"hits":1,"seen_at":1800000000,"misses":0}]],{}]],
        "steps":[["tick"],["run"],["due"]]
    }"#,
        |case| wake_ops::answer("wk", case).unwrap().unwrap(),
    );
    assert_eq!(list(get(&result, "answers"))[2], Value::Float(1800003480.0));
}
