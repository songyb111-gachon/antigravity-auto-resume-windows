//! Golden verification of project keys, task fingerprints, turn progress and message claim bindings
//! against Python 0.1.2 (`golden/export2_answers.py`).
mod fixtures;
mod listed;

use app_antigravity::{
    listing::{Read, Row},
    passed::{Around, judge},
    task::{
        BindingInput, LastError, StepSummary, failed_turn_progress, gitdir_from_file,
        local_workspace_folder, normal_folder, project_key, row_project_key, task_fingerprint,
        task_print,
    },
};
use listed::{Step, read, text, transcript};
use serde_json::{Value, json};

const UUID: &str = "12345678-1234-4234-8234-123456789abc";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn load() -> Value {
    fixtures::read(include_str!("golden/answers.json"))
}

fn row_of(v: &Value) -> Row {
    match read(v, true) {
        Read::Row(row) => *row,
        other => panic!("expected row, got {other:?}"),
    }
}

#[test]
fn golden_project_keys() {
    let all = load();
    let direct = all["projects"]["direct"].as_array().unwrap();
    let mut keys = 0usize;
    for c in direct {
        let pid = c["project_id"].as_str();
        let cwd = c["cwd"].as_str();
        if let Some(cwd_str) = cwd {
            assert_eq!(
                normal_folder(cwd_str).as_deref(),
                c["normal"].as_str(),
                "{c}"
            );
        }
        let got = project_key(pid, cwd);
        assert_eq!(got.as_deref(), c["key"].as_str(), "{c}");
        keys += usize::from(got.is_some());
    }
    assert!(keys >= 20);
    for c in all["projects"]["rows"].as_array().unwrap() {
        let row = row_of(&c["row"]);
        assert_eq!(
            row_project_key(Some(&row)).as_deref(),
            c["key"].as_str(),
            "{c}"
        );
    }
}

#[test]
fn golden_task_facts_and_gitdir() {
    let all = load();
    for c in all["task"]["local_folders"].as_array().unwrap() {
        let got = local_workspace_folder(text(&c["input"]));
        assert_eq!(got.as_deref(), c["expected"].as_str(), "{c}");
    }
    for c in all["task"]["gitdirs"].as_array().unwrap() {
        let raw = unhex(text(&c["raw_hex"]));
        let got = gitdir_from_file(text(&c["folder"]), &raw);
        assert_eq!(got.as_deref(), c["expected"].as_str(), "{c}");
    }
    for c in all["task"]["fingerprints"].as_array().unwrap() {
        let got = task_fingerprint(c["model"].as_str(), text(&c["head"]));
        assert_eq!(got, text(&c["digest"]), "{c}");
    }
    let dummy_row = row_of(&json!({
        "conversation_id": UUID,
        "parent_conversation_id": "",
        "nesting_depth": 0,
        "status": "CASCADE_RUN_STATUS_IDLE",
        "step_count": 1,
        "last_user_input_step_index": -1,
        "not_fully_idle": 0,
        "killed": 0,
        "raw_summary": "",
        "raw_summary_type": "null"
    }));
    for c in all["task"]["task_facts"].as_array().unwrap() {
        let parsed = transcript(&c["lines"]);
        let got = task_print(Some(&dummy_row), parsed.as_ref(), text(&c["head"]));
        assert_eq!(got.as_deref(), c["expected"].as_str(), "{c}");
    }
}

#[test]
fn golden_turn_progress() {
    let all = load();
    let cases = all["turn_progress"].as_array().unwrap();
    let mut saw_true = false;
    let mut saw_false = false;
    let mut saw_none = false;
    for c in cases {
        let parsed = transcript(&c["lines"]).unwrap();
        let got = failed_turn_progress(
            &parsed,
            c["error_index"].as_u64().unwrap(),
            c["user_index"].as_u64(),
        );
        assert_eq!(got, c["expected"].as_bool(), "{c}");
        match got {
            Some(true) => saw_true = true,
            Some(false) => saw_false = true,
            None => saw_none = true,
        }
    }
    assert!(saw_true && saw_false && saw_none);
}

#[test]
fn golden_message_claim_binding() {
    let all = load();
    let cases = all["binding"].as_array().unwrap();
    let mut allowed = 0usize;
    let mut refused = 0usize;
    for c in cases {
        let row = row_of(&c["row"]);
        let parsed = transcript(&c["lines"]);
        let steps: Vec<StepSummary> = c["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| StepSummary {
                idx: s["idx"].as_i64().unwrap(),
                step_type: s["step_type"].as_i64().unwrap(),
                status: s["status"].clone(),
                has_subtrajectory: s["has_subtrajectory"].as_bool().unwrap(),
                error_details_bytes: s["error_details_bytes"].as_u64().unwrap(),
            })
            .collect();
        let judged = c["error"].is_object().then(|| {
            let step = Step::read(&c["error"]);
            judge(
                &step.lend(),
                &Around {
                    conversation: UUID,
                    transcript: parsed.as_ref(),
                    summary: Some(&row),
                    latest_turn_step: c["latest"].as_u64(),
                    allow_subagent: false,
                    now: c["now"].as_f64().unwrap(),
                },
            )
            .unwrap()
        });
        let last_error = match &judged {
            Some(j) => LastError::Judged(j),
            None => LastError::None,
        };
        let got = app_antigravity::task::message_claim_binding(&BindingInput {
            thread: UUID,
            row: Some(&row),
            idle: true,
            parsed: parsed.as_ref(),
            steps: &steps,
            last_error,
            marker: text(&c["marker"]),
            words: text(&c["words"]),
            home_key: text(&c["home_key"]),
            now: c["now"].as_f64().unwrap(),
            lifted: c["lifted"].as_f64(),
        });
        let expected = &c["expected"];
        if expected.is_null() {
            assert!(
                got.is_none(),
                "case {}: expected None, got {got:?}",
                c["name"]
            );
            refused += 1;
        } else {
            let got = got.unwrap_or_else(|| panic!("case {}: expected Some", c["name"]));
            assert_eq!(
                got.blocked_pool.as_str(),
                text(&expected["blocked_pool"]),
                "{}",
                c["name"]
            );
            assert_eq!(
                got.relay_binding,
                text(&expected["relay_binding"]),
                "{}",
                c["name"]
            );
            allowed += 1;
        }
    }
    assert!(allowed >= 5 && refused >= 4, "{allowed} {refused}");
}
