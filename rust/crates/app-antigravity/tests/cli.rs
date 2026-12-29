//! Conversations and runs of `agy` against the published Python (`golden/export2_cli.py`).
mod fixtures;
use app_antigravity::{
    cli::{
        gate::{
            Claim, EngineState, Facts, MIN_VERSION, Target, credits_safe, credits_safe_from,
            engine_state, hold, parse_version, quota_allows, settings_document,
        },
        run::{Init, LastLook, Matched, Mismatch, Plan, Planned, RunAnswer, read_init},
        store::Holder,
    },
    errors::Pool,
    folder,
    listing::{Read, Row, labels},
    quota::{Pools, parse_usage},
    steps::SummaryFacts,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const UUID: &str = "12345678-1234-4234-8234-123456789abc";
const FOLDER: &str = "C:\\Work\\Sample Project";
const MARK: &str = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";
fn cases(text: &str) -> Vec<Value> {
    serde_json::from_value(crate::fixtures::read(text)).expect("fixtures")
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn pool(v: &Value) -> Pool {
    match text(v) {
        "gemini" => Pool::Gemini,
        "claude_gpt" => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}
fn count(seen: &mut BTreeMap<String, usize>, why: impl Into<String>) {
    *seen.entry(why.into()).or_default() += 1;
}

#[test]
fn golden_versions() {
    let all = cases(include_str!("golden/cli_version.json"));
    let (mut read, mut differ) = (0, 0);
    for c in &all {
        let ours = parse_version(text(&c["raw"]).as_bytes());
        if ours.is_none() && !c["version"].is_null() {
            assert_eq!(text(&c["raw"]), "99999999999.1.1"); // no such version, and more than this counts to
            differ += 1;
            continue;
        }
        assert_eq!(json!(ours), c["version"], "{c}");
        read += usize::from(ours.is_some());
        let enough = engine_state(true, ours) == EngineState::Checked;
        assert_eq!(enough, c["enough"] == true, "{c}");
    }
    println!(
        "versions: {} cases, {read} read, {differ} differ",
        all.len()
    );
    assert_eq!(differ, 1);
    assert_eq!(
        engine_state(true, Some((1, 6, 0))),
        EngineState::Incompatible
    );
    assert_eq!(engine_state(false, Some(MIN_VERSION)), EngineState::Unknown);
    assert_eq!(engine_state(true, None).reason(), Some("engine_unknown"));
}

#[test]
fn golden_workspaces() {
    let all = cases(include_str!("golden/cli_workspace.json"));
    let mut found = 0;
    let mut differ = BTreeMap::new();
    for c in &all {
        let ours = folder::workspace(&json!({"workspace_uris": c["raw"]}));
        if ours.as_deref() == c["folder"].as_str() {
            found += usize::from(ours.is_some());
        } else {
            assert_eq!(
                ours, None,
                "accepted where the reference refuses or another folder: {c}"
            );
            assert!(text(&c["folder"]).contains('\0'), "{c}");
            count(&mut differ, "a NUL in the folder");
        }
        let columns = json!({"conversation_id": UUID, "workspace_uris": c["raw"]});
        let Read::Row(row) = Row::read(columns, SummaryFacts::default(), false) else {
            panic!("a row");
        };
        let project = labels(Some(&row)).project;
        assert_eq!(project.as_deref(), c["project"].as_str(), "{c}");
    }
    println!(
        "workspaces: {} cases, {found} folders, differ {differ:?}",
        all.len()
    );
    assert!(found >= 50);
}

fn held(word: &str) -> Holder {
    [Holder::Session, Holder::Nobody]
        .into_iter()
        .find(|h| h.as_str() == word)
        .unwrap_or(Holder::Unknown)
}
#[test]
fn golden_hold_and_bound_stop() {
    let all = cases(include_str!("golden/cli_hold.json"));
    let mut seen = BTreeMap::new();
    let mut bound = 0;
    for c in &all {
        let f = &c["facts"];
        let target = Target::new(
            f["found"]["category"] == "usage_limit",
            f["found"]["conversation_model"].as_str(),
            f["folder"].as_str(),
        );
        let why = hold(&Facts {
            conversation: text(&f["thread"]),
            live_run: f["live_run"] == true,
            same_engine: f["engine"].as_bool(),
            desktop_history: f["desktop_history"].as_bool(),
            listed: f["listed"].as_bool(),
            holder: held(text(&f["holder"])),
            idle: f["idle"].as_bool(),
            credits_safe: f["credits"] == true,
            target: target.as_ref(),
        });
        let word = why.map_or("loaded", |why| why.loaded().as_str());
        assert_eq!(word, c["loaded"], "{why:?} {c}");
        count(&mut seen, format!("{why:?}"));
        let claim = Claim {
            interruption_id: text(&c["claim"]["interruption_id"]).to_owned(),
            conversation: UUID.to_owned(),
            home_key: "h".to_owned(),
            marker: MARK.to_owned(),
            blocked_pool: pool(&c["claim"]["blocked_pool"]),
            ordinal: 7,
        };
        let at = claim.is_at(
            why,
            f["same_stop"].as_bool(),
            f["id"].as_str(),
            target.as_ref(),
            f["latest"].as_u64(),
        );
        assert_eq!(at, c["bound"] == true, "{c}");
        bound += usize::from(at);
    }
    println!(
        "holds: {} cases, {bound} still at the stop, {seen:?}",
        all.len()
    );
    assert!(bound >= 100 && seen.len() == 11);
}

/// Pools whose readings have only the availability that is asked for.
fn pools(gemini: Option<bool>, other: Option<bool>) -> Pools {
    let mut pools = parse_usage(b"");
    pools.gemini.available = gemini;
    pools.claude_gpt.available = other;
    pools
}
#[test]
fn golden_quota_now() {
    let all = cases(include_str!("golden/cli_quota.json"));
    let mut yes = 0;
    for c in &all {
        let f = &c["facts"];
        let reading = pools(f["available"].as_bool(), f["other"].as_bool());
        let ours = quota_allows(
            f["now"].as_f64().expect("now"),
            f["age"].as_f64(),
            Some(&reading),
            pool(&f["pool"]),
            f["safe"].as_bool(),
            f["stopped"].as_f64(),
        );
        assert_eq!(ours, c["allowed"] == true, "{c}");
        yes += usize::from(ours);
    }
    println!("quota now: {} cases, {yes} allowed, 0 differ", all.len());
    assert!(yes >= 100);
}

fn target() -> Target {
    Target::new(true, Some("gemini-sample-1"), Some(FOLDER)).expect("a target")
}
fn claim() -> Claim {
    Claim {
        interruption_id: "c3".repeat(32),
        conversation: UUID.to_owned(),
        home_key: "h".to_owned(),
        marker: MARK.to_owned(),
        blocked_pool: Pool::Gemini,
        ordinal: 7,
    }
}

#[test]
fn golden_runs() {
    let all = cases(include_str!("golden/cli_run.json"));
    let mut seen = BTreeMap::new();
    let mut words = 0;
    for c in &all {
        let f = &c["facts"];
        let (target, claim) = (target(), claim());
        let at = |i: usize| (f["bound"][i] == true).then_some(&target);
        let quota = |i: usize| f["quota"][i] == true;
        let mut launched = Vec::new();
        let mut written = Vec::new();
        let ours = Planned::new(Plan {
            conversation: text(&f["thread"]),
            text: text(&f["text"]),
            claim: (f["claim"] == true).then_some(&claim),
            home_key: text(&f["home"]),
            credits_safe: f["credits"] == true,
            target: at(0).filter(|_| quota(0)),
            hours: f["hours"].as_i64().unwrap_or_default(),
        })
        .and_then(|planned| match f["model"].as_str() {
            Some(model) => planned.with_model(model),
            None => Ok(planned),
        })
        .and_then(|planned| {
            let mut line: Vec<String> = planned
                .arguments("settings.json")
                .iter()
                .map(|a| a.to_string())
                .collect();
            line.push(planned.folder().to_owned());
            let permitted = f["start"].as_bool();
            let in_time = f["late"] != 0;
            let there = f["child"] == true;
            let started = planned.start(permitted, in_time, there)?;
            launched.push(line);
            Ok(started)
        })
        .and_then(|started| {
            let init = read_init(text(&c["line"]).as_bytes());
            started.matches(init.as_ref()).map_err(|_| RunAnswer::NoRun)
        })
        .and_then(|matched| matched.still(at(1), quota(1)))
        .and_then(|matched| {
            matched.last_look(LastLook {
                permitted: f["launch"].as_bool(),
                target: at(2),
                quota: quota(2),
                in_time: f["late"] != 2,
            })
        })
        .map(|writing| {
            written.push(String::from_utf8(writing.line()).expect("UTF-8"));
            writing.done(f["written"] == true)
        })
        .unwrap_or_else(|refused| refused);
        assert_eq!(json!(launched), c["launched"], "{c}");
        assert_eq!(json!(written), c["written"], "{c}");
        assert_eq!(ours.outcome(), c["outcome"], "{ours:?} {c}");
        if ours.error_code() == c["code"].as_str() {
            count(&mut seen, format!("{ours:?}"));
        } else {
            // A read that raised is `cli_run_refused` there and a moved stop here, and a look that is both late and
            // moved can be told by either word. Nothing was written in any of them.
            let raised = (0..3).any(|i| f["bound"][i].is_null());
            assert!(raised || f["late"] == 2, "{ours:?} {c}");
            assert!(written.is_empty());
            words += 1;
        }
    }
    println!(
        "runs: {} cases, {seen:?}, {words} differ in the word alone",
        all.len()
    );
    assert_eq!(words, 39);
    assert!(seen["Accepted"] >= 100 && seen["Unknown"] >= 5 && seen["NoRun"] >= 50);
}

fn started() -> app_antigravity::cli::run::Started {
    let claim = claim();
    let target = target();
    Planned::new(Plan {
        conversation: UUID,
        text: &format!("Go on. {MARK}"),
        claim: Some(&claim),
        home_key: "h",
        credits_safe: true,
        target: Some(&target),
        hours: 1,
    })
    .and_then(|p| p.start(Some(true), true, true))
    .expect("started")
}
fn init(cwd: &str) -> Init {
    Init {
        conversation: Some(UUID.to_owned()),
        cwd: Some(cwd.to_owned()),
        model: Some("gemini-sample-1".to_owned()),
        permission_mode: Some("request-review".to_owned()),
    }
}

#[test]
fn golden_folder_comparison() {
    let all = cases(include_str!("golden/cli_folder.json"));
    let (mut same, mut refused) = (0, 0);
    for c in &all {
        let claim = claim();
        let target = Target::new(true, Some("gemini-sample-1"), c["wanted"].as_str());
        let started = Planned::new(Plan {
            conversation: UUID,
            text: MARK,
            claim: Some(&claim),
            home_key: "h",
            credits_safe: true,
            target: target.as_ref(),
            hours: 1,
        })
        .and_then(|p| p.start(Some(true), true, true))
        .expect("started");
        let ours = started.matches(Some(&init(text(&c["said"])))).is_ok();
        assert!(!ours || c["same"] == true, "two folders taken for one: {c}");
        same += usize::from(ours);
        refused += usize::from(ours != (c["same"] == true));
    }
    println!(
        "folders: {} cases, {same} the same, {refused} the same only for Windows",
        all.len()
    );
    assert_eq!(refused, 455);
}

/// The fold leaves a letter alone where two capitals share a small one. Folders in Korean and in any common script
/// still match in another case, which is what Windows makes of a typed path.
#[test]
fn differs_only_rare_letters_need_the_same_case() {
    let is_same = |a: &str, b: &str| {
        let target = Target::new(true, Some("gemini-sample-1"), Some(b)).expect("a target");
        let claim = claim();
        Planned::new(Plan {
            conversation: UUID,
            text: MARK,
            claim: Some(&claim),
            home_key: "h",
            credits_safe: true,
            target: Some(&target),
            hours: 1,
        })
        .and_then(|p| p.start(Some(true), true, true))
        .expect("started")
        .matches(Some(&init(a)))
        .is_ok()
    };
    assert!(is_same(
        "c:/work/한글 Folder/ÉTÉ",
        "C:\\Work\\한글 folder\\été"
    ));
    assert!(is_same("C:\\РАБОТА", "c:\\работа"));
    assert!(!is_same("C:\\\u{212a}", "C:\\k"));
}

#[test]
fn a_first_line_is_compared_with_what_was_asked_for() {
    assert!(started().matches(Some(&init(FOLDER))).is_ok());
    let wrong = |change: fn(&mut Init)| {
        let mut it = init(FOLDER);
        change(&mut it);
        started().matches(Some(&it)).err()
    };
    assert_eq!(started().matches(None).err(), Some(Mismatch::NoInit));
    assert_eq!(
        wrong(|i| i.conversation = None),
        Some(Mismatch::Conversation)
    );
    assert_eq!(
        wrong(|i| i.model = Some("other".to_owned())),
        Some(Mismatch::Model)
    );
    assert_eq!(
        wrong(|i| i.permission_mode = Some("always-proceed".to_owned())),
        Some(Mismatch::PermissionMode)
    );
    assert_eq!(
        wrong(|i| i.cwd = Some("C:\\Work".to_owned())),
        Some(Mismatch::Folder)
    );
    // Longer than any first line may be; the same line one byte shorter than the limit is read.
    let line = |n: usize| {
        let head = r#"{"event":"init","init":{},"pad":""#;
        format!("{head}{}\"}}", "x".repeat(n - head.len() - 2))
    };
    assert!(read_init(line(256 * 1024).as_bytes()).is_some());
    assert_eq!(read_init(line(256 * 1024 + 1).as_bytes()), None);
}

/// No answer after a write began says that nothing was sent, whatever part of it failed.
#[test]
fn after_a_write_began_nothing_is_called_not_started() {
    let matched: Matched = started().matches(Some(&init(FOLDER))).expect("matched");
    let target = target();
    let writing = matched
        .last_look(LastLook {
            permitted: Some(true),
            target: Some(&target),
            quota: true,
            in_time: true,
        })
        .expect("leave to write");
    assert_eq!(writing.done(false).outcome(), "unknown");
}

/// A local negative measurement overrides the version floor.
#[test]
fn credits_are_safe_only_where_it_was_seen() {
    assert!(credits_safe(None, Some(MIN_VERSION)));
    assert!(!credits_safe(None, Some((1, 6, 0))));
    assert!(credits_safe(Some(true), None));
    assert!(!credits_safe(Some(false), Some((9, 0, 0))));
    assert!(credits_safe_from(Some((1, 7, 0)), None, Some((1, 7, 0))));
    assert!(!credits_safe_from(Some((1, 7, 0)), None, Some((1, 6, 9))));
    assert!(!credits_safe_from(Some((1, 7, 0)), None, None));
    assert_eq!(
        settings_document(),
        json!({"useG1Credits": false, "toolPermission": "request-review"})
    );
}

#[test]
fn changed_model_keeps_the_stop_bound() {
    let target = Target::new(true, Some("gemini-sample-1"), Some(FOLDER)).unwrap();
    let claim = claim();
    let make = || {
        Planned::new(Plan {
            conversation: UUID,
            text: MARK,
            claim: Some(&claim),
            home_key: "h",
            credits_safe: true,
            target: Some(&target),
            hours: 1,
        })
        .unwrap()
    };
    assert!(make().with_model("gemini-wrong").is_err());
    let plan = make().with_model("claude-next").unwrap();
    assert_eq!(plan.arguments("settings")[9], "claude-next");
    let started = plan.start(Some(true), true, true).unwrap();
    assert!(started.matches(Some(&init(FOLDER))).is_err());
    let mut said = init(FOLDER);
    said.model = Some("claude-next".to_owned());
    let started = make()
        .with_model("claude-next")
        .unwrap()
        .start(Some(true), true, true)
        .unwrap();
    assert!(
        started
            .matches(Some(&said))
            .unwrap()
            .still(Some(&target), true)
            .is_ok()
    );
}
