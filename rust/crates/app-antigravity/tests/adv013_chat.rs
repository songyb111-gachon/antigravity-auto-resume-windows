use app_antigravity::{
    chat,
    errors::Pool,
    listing::{Read, Row},
    steps::SummaryFacts,
    turns::End,
};
use serde_json::{Value, json};

fn check(which: usize) {
    let cases: Vec<Value> = serde_json::from_str(include_str!("golden/adv013_chat.json")).unwrap();
    for (n, c) in cases.iter().enumerate() {
        if (if n < 8 {
            0
        } else if n < 20 {
            1
        } else if n < 26 {
            2
        } else {
            3
        }) != which
        {
            continue;
        }
        let facts = SummaryFacts {
            kept_out_of_sight: Some(false),
            termination_reason: c[1].as_u64(),
            ..Default::default()
        };
        let Read::Row(row) = Row::read(
            json!({"conversation_id":"00000000-0000-4000-8000-000000000001",
            "status":if c[2]==true {"RUNNING"}else{"IDLE"},"killed":0,"not_fully_idle":0,"nesting_depth":0}),
            facts,
            false,
        ) else {
            panic!()
        };
        let mut bytes = b"partial\n{broken\n".to_vec();
        for r in c[0].as_array().unwrap() {
            let mut v = r.clone();
            if let Some(k) = r["repeat"].as_u64() {
                v["content"] = json!(r["content"].as_str().unwrap().repeat(k as usize));
            }
            bytes.extend(serde_json::to_vec(&v).unwrap());
            bytes.push(b'\n');
        }
        let v = chat::view(&row, &bytes, true).unwrap();
        assert_eq!(json!(v.pool.map(Pool::as_str)), c[4]);
        assert_eq!(v.turns.len(), c[3].as_array().unwrap().len(), "case {n}");
        for (t, w) in v.turns.iter().zip(c[3].as_array().unwrap()) {
            let status = match t.status {
                End::Running => "inProgress",
                End::Completed => "completed",
                End::Failed => "failed",
                End::Interrupted => "interrupted",
                End::Unknown => "unknown",
            };
            assert_eq!(status, w[0]);
            assert_eq!(t.tools, w[1]);
            assert_eq!(t.messages.len(), w[2].as_array().unwrap().len(), "case {n}");
            for (m, e) in t.messages.iter().zip(w[2].as_array().unwrap()) {
                assert_eq!(m.from, e[0]);
                assert_eq!(m.words.len(), e[1], "case {n}");
                assert!(
                    m.words.chars().take(50).eq(e[2].as_str().unwrap().chars()),
                    "case {n}"
                );
            }
        }
    }
}

#[test]
fn newest_status() {
    check(0);
}
#[test]
fn request_notes_and_marker() {
    check(1);
}
#[test]
fn last_twenty() {
    check(2);
}
#[test]
fn byte_budgets() {
    check(3);
}
