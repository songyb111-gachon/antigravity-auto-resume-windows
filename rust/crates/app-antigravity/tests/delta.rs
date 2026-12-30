use app_antigravity::{
    delivery::parse_rows,
    errors::Pool,
    models::*,
    quota::parse_usage,
    relay::{Outcome, Refusal, document::*},
    steps::summary_facts,
};
use serde_json::{Value, json};

const MARK: &str = "[antigravity-auto-resume:0123456789abcdef]";
fn golden() -> Value {
    serde_json::from_str(include_str!("golden/models.json")).unwrap()
}

#[test]
fn listed_exact_ids_and_words() {
    let g = golden();
    for case in g["ids"].as_array().unwrap() {
        let id = case[0].as_str().unwrap();
        assert_eq!(valid_id(id), case[1]);
        assert_eq!(prefix(id).as_str(), case[2]);
    }
    assert_eq!(other(Pool::Unknown), None);
    assert_eq!(other(Pool::ClaudeGpt), Some(Pool::Gemini));
    let got = parse_models(g["listing"].as_str().unwrap().as_bytes()).unwrap();
    assert_eq!(json!(got), g["models"]);
    assert!(parse_models(&[0xff]).is_none());
    assert!(parse_models(&vec![0; 262145]).is_none());
    for case in g["words"].as_array().unwrap() {
        assert_eq!(carried(case[0].as_str().unwrap(), MARK).unwrap(), case[1]);
    }
    assert_eq!(carried(MARK, MARK), None);
}

#[test]
fn a_share_in_each_window_even_when_the_reset_is_missing() {
    for case in golden()["room"].as_array().unwrap() {
        let mut buckets = vec![];
        for window in ["5h", "weekly"] {
            let mut b = json!({"id":"gemini-a","window":window,"remaining_fraction":case[0]});
            if !case[1].is_null() {
                b["reset_time"] = json!("2026-12-31T00:00:00Z");
            }
            buckets.push(b);
        }
        let raw = json!({"command":{"data":{"groups":[{"buckets":buckets}]}}});
        let mut q = parse_usage(raw.to_string().as_bytes()).gemini;
        let n = case[2].as_u64().unwrap() as u8;
        let room = pool_room(&q, n);
        if case[1].is_null() {
            assert_eq!(case[3], true);
            assert_eq!(room, Some(false));
        } else if !(1..=100).contains(&n) {
            assert_eq!(room, None);
        } else {
            assert_eq!(json!(room), case[3]);
        }
        q.buckets.push(q.buckets[0].clone());
        assert_eq!(pool_room(&q, 10), None);
        q.buckets.truncate(1);
        assert_eq!(pool_room(&q, 10), None);
    }
}

#[test]
fn the_last_answer_in_the_marked_turn_only() {
    let user = |i, content| {
        Some(json!({"type":"USER_INPUT","source":"USER_EXPLICIT","step_index":i,"content":content}))
    };
    let answer = |i, model| Some(json!({"type":"PLANNER_RESPONSE","step_index":i,"model":model}));
    let mut rows = [
        user(1, MARK),
        answer(2, "gemini-x"),
        answer(3, " claude-b "),
        user(4, "next"),
        answer(5, "gpt-4"),
    ];
    let read = |rows: &[Option<Value>]| {
        answer_model(&parse_rows(rows, true).unwrap(), MARK).map(str::to_owned)
    };
    assert_eq!(json!(read(&rows)), golden()["answer"]);
    rows[3] = user(4, MARK);
    assert_eq!(read(&rows), None);
    rows[3] = user(4, "next");
    rows[2] = answer(3, "");
    assert_eq!(read(&rows), None);
}

#[test]
fn hidden_is_separate_from_idle() {
    let check = |raw: &[u8]| summary_facts("blob", Some(raw)).kept_out_of_sight;
    for raw in [
        &[122, 2, 32, 1][..],
        &[176, 1, 22],
        &[176, 1, 23],
        &[138, 1, 4, 98, 2, 24, 1],
    ] {
        assert_eq!(check(raw), Some(true));
    }
    assert_eq!(check(&[40, 1]), Some(false));
    assert_eq!(check(&[122, 1, 32]), None);
    assert_eq!(check(&[176, 1, 22, 176, 1, 0]), None);
}

#[test]
fn request_and_capability_are_independent() {
    let own = Identity {
        pid: 20,
        started_at: 900.0,
    };
    let mut beat = beat_document(own, 1000.0, "0.1.2").unwrap();
    let reads = |v: &Value| relay_status(BeatFile::Read(v.to_string().as_bytes()), 1001.0);
    assert!(reads(&beat).takes_model());
    beat["takes"] = json!(["record_claim"]);
    assert!(!reads(&beat).takes_model());
    let id = "01".repeat(16);
    let mut row = json!({"format":REQUEST_FORMAT,"request_id":id,
        "conversation_id":"12345678-1234-4234-8234-123456789abc",
        "text":MARK,"relay_identity":[20,900],"target_home_key":"ab".repeat(32),
        "created_at":1000,"expires_at":1002});
    let read = |r: &Value| Request::read(Some(r.to_string().as_bytes()), &id, 1001.0);
    assert_eq!(read(&row).unwrap().model(), None);
    for bad in [json!("--flag"), json!("gpt-x y"), json!(true), Value::Null] {
        row["model"] = bad;
        assert_eq!(read(&row), Err(Outcome::Refused(Refusal::Model)));
    }
    row["model"] = json!("gpt-safe");
    assert_eq!(read(&row).unwrap().document()["model"], "gpt-safe");
}

#[test]
fn picks_and_verified_returns() {
    let listing = parse_models(b"gemini-x\tX\nclaude-b\tB\n").unwrap();
    let buckets =
        ["5h", "weekly"].map(|w| json!({"id":"3p-b","window":w,"remaining_fraction":0.5}));
    let raw = json!({"command":{"data":{"groups":[{"buckets":buckets}]}}});
    let pools = parse_usage(raw.to_string().as_bytes());
    let mut o = Offer {
        current: "gemini-x",
        blocked: Pool::Gemini,
        listing: &listing,
        listed_at: 400.,
        read_at: 700.,
        stopped_at: 699.,
        now: 1000.,
        target: &pools.claude_gpt,
        minimum: 50,
        route_support: Some(true),
    };
    let pick = Some("claude-b");
    let accepts = |o: &Offer| o.accepts("claude-b", pick, None);
    assert!(accepts(&o));
    assert!(!o.accepts("claude-b", None, None));
    assert!(!o.accepts("gpt-other", Some("gpt-other"), None));
    o.minimum = 51;
    assert!(!accepts(&o));
    o.minimum = 10;
    let back = || {
        Some(Previous {
            original: "claude-b",
            replacement: "gemini-x",
        })
    };
    assert!(o.accepts("claude-b", None, back()));
    o.current = "gemini-y";
    assert!(!o.accepts("claude-b", None, back()));
    o.current = "gemini-x";
    o.now = 1001.;
    assert!(!accepts(&o));
    o.now = 699.;
    assert!(!accepts(&o));
    o.now = 1000.;
    o.route_support = None;
    assert!(!accepts(&o));
    o.route_support = Some(true);
    o.stopped_at = 701.;
    assert!(!accepts(&o));
}

#[test]
fn an_orchestrator_can_be_left_and_never_chosen() {
    let listing =
        parse_models(b"gemini-pro-orchestrator\tO\nclaude-b\tB\nclaude-orchestrator\tC\n").unwrap();
    let buckets =
        ["5h", "weekly"].map(|w| json!({"id":"3p-b","window":w,"remaining_fraction":0.5}));
    let raw = json!({"command":{"data":{"groups":[{"buckets":buckets}]}}});
    let pools = parse_usage(raw.to_string().as_bytes());
    let mut o = Offer {
        current: "gemini-pro-orchestrator",
        blocked: Pool::Gemini,
        listing: &listing,
        listed_at: 400.,
        read_at: 700.,
        stopped_at: 699.,
        now: 1000.,
        target: &pools.claude_gpt,
        minimum: 50,
        route_support: Some(true),
    };
    assert!(o.accepts("claude-b", Some("claude-b"), None));
    assert!(!o.accepts("claude-orchestrator", Some("claude-orchestrator"), None));
    // The model that is left still has to be of the quota that is used up.
    for other in ["claude-orchestrator", "orchestrator", "sample-1", ""] {
        o.current = other;
        assert!(!o.accepts("claude-b", Some("claude-b"), None), "{other}");
    }
}

#[test]
fn request_times_keep_unknown_separate_from_zero() {
    use app_antigravity::text::asked_at;
    let mut unknown = 0;
    for case in golden()["asked"].as_array().unwrap() {
        let found = asked_at(case[0].as_str().unwrap());
        if found.is_none() {
            assert_eq!(case[1].as_f64(), Some(0.0));
            unknown += 1;
        } else {
            assert_eq!(found, case[1].as_f64());
        }
    }
    assert_eq!(unknown, 4);
    assert_eq!(asked_at("0 rescan"), Some(0.0));
}
