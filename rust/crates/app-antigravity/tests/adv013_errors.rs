use app_antigravity::{
    admission::{Facts, admits, known_tag},
    errors::{Category, Pool, error_shape},
    passed::ErrorStep,
    steps::StepTimes,
    turns::at_capacity,
};
use serde_json::{Value, json};

fn answers() -> Value {
    serde_json::from_str(include_str!("golden/adv013_errors.json")).unwrap()
}
fn payload(c: &Value) -> Vec<u8> {
    c[0].as_str()
        .unwrap()
        .as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn known_names() {
    for c in answers()[2].as_array().unwrap() {
        assert_eq!(known_tag(c[0].as_str().unwrap()), c[1], "{c}");
    }
}

#[test]
fn capacity_is_for_the_named_step_only() {
    for c in answers()[3].as_array().unwrap() {
        let raw = payload(c);
        let step = ErrorStep {
            step_index: 3,
            payload: Some(&raw),
            status: &Value::Null,
            times: &StepTimes::default(),
            user_index: Some(0),
        };
        assert_eq!(json!([2, 3, 4].map(|n| at_capacity(Some(&step), n))), c[5]);
    }
}

#[test]
fn shapes() {
    for c in answers()[3].as_array().unwrap() {
        let p = payload(c);
        let s = error_shape(Some(&p), true);
        assert_eq!(json!(s.grpc), c[1]["grpc"]);
        assert_eq!(json!(s.asked_wait), c[1]["asked_wait"]);
        assert_eq!(json!(s.code), c[1]["code"]);
        assert_eq!(json!(s.status), c[1]["status"]);
        assert_eq!(json!(s.capacity_reason), c[1]["capacity_reason"]);
        let plain = error_shape(Some(&p), false);
        assert_eq!((plain.grpc, plain.asked_wait), (None, None));
    }
}

fn check(group: &str) {
    let a = answers();
    for c in a[3].as_array().unwrap() {
        let s = error_shape(Some(&payload(c)), true);
        let changes = &c[3];
        let pool = |k: &str| match changes[k].as_str() {
            Some("unknown") => Pool::Unknown,
            Some("claude_gpt") => Pool::ClaudeGpt,
            _ => Pool::Gemini,
        };
        let category = match c[2].as_str().unwrap() {
            "unknown" => Category::Unknown,
            "terminal_auth" => Category::TerminalAuth,
            "server_5xx" => Category::Server5xx,
            "terminal_invalid" => Category::TerminalInvalid,
            "terminal_failure" => Category::TerminalFailure,
            _ => panic!(),
        };
        if c[2] != group {
            continue;
        }
        let facts = Facts {
            shape: &s,
            category,
            conversation_pool: pool("conversation_pool"),
            blocked_pool: pool("blocked_pool"),
            turn_id: changes["turn_id"]
                .as_str()
                .unwrap_or(a[0].as_str().unwrap()),
            ordinal: changes.get("ordinal").map_or(Some(0), Value::as_u64),
            retry_after: changes["retry_after"].as_u64(),
        };
        let got: Vec<_> = a[1]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| admits(&facts, v.as_str().unwrap()))
            .collect();
        assert_eq!(json!(got), c[4], "{c}");
    }
}

#[test]
fn unknown() {
    check("unknown");
}
#[test]
fn capacity() {
    check("server_5xx");
}
#[test]
fn authentication() {
    check("terminal_auth");
}
#[test]
fn other_terminal() {
    check("terminal_invalid");
    check("terminal_failure");
}
