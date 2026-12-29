//! The conversation list against the published Python (`golden/export2_listing.py`).
mod fixtures;
mod listed;
use app_antigravity::{
    listing::{
        Desktop, Labels, LatestStep, Read, StallWindow, cli_labels, ended_by_boot,
        is_counted_elsewhere, is_fully_idle, is_running, is_shown_for_cli, labels,
        projection_agrees, stalled,
    },
    steps::{StepTimes, SummaryFacts},
};
use listed::{cases, facts, read, text, transcript};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn shown(found: &Labels) -> Value {
    json!({"name": found.name, "project": found.project})
}

#[test]
fn golden_listing() {
    let all = cases(include_str!("golden/listing.json"));
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut see = |what, yes: bool| *seen.entry(what).or_default() += usize::from(yes);
    for c in &all {
        for (name, subagents) in [("top", false), ("all", true)] {
            let ours = match read(&c["row"], subagents) {
                Read::Row(_) => Some(1),
                Read::LeftOut => Some(0),
                Read::Damaged => None,
            };
            if ours.is_none() && !c[name].is_null() {
                // Python's `int` reads these; no version of the app writes one.
                let depth = &c["row"]["nesting_depth"];
                assert!(
                    depth.is_string() || depth == &json!(1.5) || depth == &json!(0.0),
                    "{c}"
                );
                see("a depth that is no whole number", true);
                continue;
            }
            assert_eq!(ours, c[name].as_u64(), "{c}");
        }
        let idle = is_fully_idle(&[(&c["row"], &facts(&c["row"]))]);
        assert_eq!(idle, c["idle"] == true, "{c}");
        see("idle", idle);
        let (Read::Row(row), Some(entry)) = (read(&c["row"], true), c["entry"].as_object()) else {
            continue;
        };
        see("rows", true);
        assert_eq!(
            row.nesting_depth,
            entry["nesting_depth"].as_i64().expect("a depth")
        );
        assert_eq!(
            row.parent.as_deref(),
            entry["parent_conversation_id"].as_str()
        );
        assert_eq!(row.status, entry["status"]);
        // The reference's list reads a flag without a value as no; here it is not known.
        for (name, ours) in [
            ("not_fully_idle", row.not_fully_idle),
            ("killed", row.killed),
        ] {
            assert_eq!(json!(ours.unwrap_or(false)), entry[name], "{c}");
            assert_eq!(ours.is_none(), c["row"][name].is_null(), "{c}");
            see("a flag without a value", ours.is_none());
        }
        assert_eq!(json!(row.summary.cut_off), entry["cut_off"]);
        assert_eq!(json!(row.is_subagent()), c["subagent"]);
        assert_eq!(row.modified_at(), c["modified"].as_f64(), "{c}");
        assert_eq!(row.listed_at(), c["listed_at"].as_f64(), "{c}");
        assert_eq!(shown(&labels(Some(&row))), c["labels"], "{c}");
        assert_eq!(shown(&cli_labels(Some(&row))), c["cli_labels"], "{c}");
        let (now, booted) = (
            c["now"].as_f64().expect("now"),
            c["booted"].as_f64().expect("boot"),
        );
        let running = is_running(&row, now, booted);
        if running && c["running"] == false {
            // Work that nobody can rule out counts as work.
            assert_eq!(row.not_fully_idle, None, "{c}");
            see("running by a flag without a value", true);
        } else {
            assert_eq!(json!(running), c["running"], "{c}");
        }
        see("running", running);
        let agrees = projection_agrees(Some(&row), transcript(&c["lines"]).as_ref());
        assert_eq!(json!(agrees), c["agrees"], "{c}");
        see("agrees", agrees);
        let elsewhere = is_counted_elsewhere(&row, c["second"] == true, c["there"] == true);
        assert_eq!(json!(elsewhere), c["elsewhere"], "{c}");
        see("elsewhere", elsewhere);
        assert!(!is_shown_for_cli(&row, false));
        assert_eq!(
            is_shown_for_cli(&row, true),
            c["row"]["app_data_dir"] == "antigravity-cli"
        );
    }
    println!("listing: {} cases, {seen:?}", all.len());
    assert!(seen.len() == 8 && seen.values().all(|n| *n >= 10));
}

#[test]
fn what_is_not_listed_has_no_labels_and_agrees_with_nothing() {
    assert_eq!(labels(None), Labels::default());
    assert_eq!(cli_labels(None), Labels::default());
    assert!(!projection_agrees(None, transcript(&json!([])).as_ref()));
    let row = json!({"conversation_id": "x"});
    let nothing = SummaryFacts::default();
    assert!(!is_fully_idle(&[]));
    assert!(!is_fully_idle(&[(&row, &nothing), (&row, &nothing)]));
    assert!(ended_by_boot(1000.0, 1005.5) && !ended_by_boot(1000.0, 1005.0));
    assert!(!ended_by_boot(-1.0, 1005.5) && !ended_by_boot(1000.0, f64::NAN));
}

#[test]
fn golden_desktop_and_stalled_turns() {
    let all: Value =
        serde_json::from_value(fixtures::read(include_str!("golden/listing_desktop.json")))
            .expect("fixtures");
    let list = |name: &str| all[name].as_array().expect("cases");
    for c in list("desktop") {
        let processes: Option<Vec<Option<u64>>> = c["processes"]
            .as_array()
            .map(|all| all.iter().map(Value::as_u64).collect());
        let ours = Desktop::read(processes.as_deref(), c["beat"].as_f64());
        assert_eq!(json!(ours.running), c["running"], "{c}");
        assert_eq!(ours.started_at, c["started"].as_f64(), "{c}");
    }
    let (mut found, mut doubted) = (0, 0);
    for c in list("stalled") {
        let f = &c["facts"];
        let number = |v: &Value| v.as_f64().expect("a number");
        let window = StallWindow::new(number(&f["since"]), number(&f["quiet"]), number(&f["now"]));
        assert_eq!(window.is_none(), c["found"].is_null(), "{c}");
        let (Some(window), Read::Row(row)) = (window, read(&c["row"], false)) else {
            assert!(c["found"].as_array().is_none_or(Vec::is_empty), "{c}");
            continue;
        };
        let s = &c["step"];
        let step = s.is_object().then(|| LatestStep {
            index: s["idx"].as_u64(),
            status: s["status"].as_u64(),
            times: StepTimes {
                created_at: s["created_at"].as_f64(),
                started_at: s["started_at"].as_f64(),
                completed_at: s["completed_at"].as_f64(),
            },
            user_index: s["user_step_index"].as_u64(),
        });
        let desktop = Desktop {
            running: f["running"].as_bool(),
            started_at: f["started"].as_f64(),
        };
        let ours: Vec<Value> = stalled(&row, step.as_ref(), desktop, window)
            .map(|s| json!({"thread_id": text(&c["row"]["conversation_id"]), "turn_id": s.turn_id, "moved_at": s.moved_at}))
            .into_iter()
            .collect();
        if row.killed.is_none() {
            // A killed turn does not stand still, and here nobody knows.
            assert!(ours.is_empty());
            doubted += usize::from(c["found"] != json!([]));
            continue;
        }
        assert_eq!(json!(ours), c["found"], "{c}");
        found += ours.len();
    }
    println!(
        "desktop: {} cases; stalled: {} cases, {found} stand still, {doubted} differ by `killed` without a value",
        list("desktop").len(),
        list("stalled").len()
    );
    assert!(found >= 100);
}
