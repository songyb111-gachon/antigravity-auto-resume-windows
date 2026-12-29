use app_antigravity::{
    anchor::*,
    errors::Pool,
    limits::*,
    quota::{Bucket, Pools, QuotaReason, Window, unread},
};
use serde_json::{Value, json};

fn cases(key: &str) -> Vec<Value> {
    let data: Value = serde_json::from_str(include_str!("golden/adv013_limits.json")).unwrap();
    data[key].as_array().unwrap().clone()
}

#[test]
fn thresholds() {
    for c in cases("limits") {
        assert_eq!(
            json!(percent(
                &c[0],
                c[1].as_str().unwrap(),
                c[2].as_u64().unwrap() as u32
            )),
            c[3]
        );
        assert_eq!(json!(acting(&c[0])), c[4]);
    }
    for c in cases("order") {
        let ms: Vec<u32> = serde_json::from_value(c[1].clone()).unwrap();
        assert_eq!(json!(order_problem(&c[0], &ms)), c[2]);
    }
}

#[test]
fn boundaries() {
    for c in cases("rows") {
        let rows = c[0].as_array().unwrap();
        let now = c[1].as_f64().unwrap();
        assert_eq!(reached(&rows[0], Some(90), now), c[2]);
        assert_eq!(json!(paused_until(true, rows, Pool::Gemini, now)), c[3]);
        assert_eq!(
            json!([None, Some(99.), Some(100.), Some(101.)].map(|v| before_change(&rows[0], v))),
            c[4]
        );
        assert_eq!(json!(windows(rows).collect::<Vec<_>>()), c[5]);
    }
}

fn pool(v: &Value) -> Pool {
    match v.as_str().unwrap() {
        "gemini" => Pool::Gemini,
        "claude_gpt" => Pool::ClaudeGpt,
        _ => Pool::Unknown,
    }
}

#[test]
fn picks() {
    for c in cases("active") {
        assert_eq!(json!(pool_active(pool(&c[0]), &c[1], &c[2])), c[3]);
    }
    for c in cases("encode") {
        assert_eq!(
            json!(encode_time(c[0].as_i64().unwrap(), c[1].as_i64().unwrap())),
            c[2]
        );
    }
    for c in cases("decode") {
        assert_eq!(json!(decode_time(c[0].as_i64().unwrap())), c[1]);
    }
}

#[test]
fn local_calendar() {
    for c in cases("times") {
        let o = &c[0];
        let now = c[1].as_f64().unwrap();
        let zone = |epoch: i64, day: i32, m: i64| {
            assert_eq!(epoch, now as i64);
            c[6].as_array()
                .unwrap()
                .iter()
                .find(|v| v[0] == day && v[1] == m)
                .unwrap()[2]
                .as_i64()
        };
        let s = Stamps {
            slot_done: c[2].as_i64(),
            seen_reset: c[3].as_i64(),
            reset_done: c[4].as_i64(),
            next_look: c[5].as_f64(),
        };
        assert_eq!(json!(picked_times(o)), c[7]);
        assert_eq!(json!(slot_due(o, now, s.slot_done, &zone)), c[8]);
        assert_eq!(json!(reset_due(o, now, s.seen_reset, s.reset_done)), c[9]);
        assert_eq!(json!(next_due_pool(o, now, s, &zone)), c[10]);
        let words = json!({"anchor_gemini":"gemini-test","anchor_claude_gpt":"gpt-test"});
        assert_eq!(next_due_any(o, &words, now, |_| s, &zone), c[11].as_f64());
    }
}

fn reading(bs: &Value) -> Pools {
    let mut p = unread(QuotaReason::PoolAbsent);
    for b in bs.as_array().unwrap() {
        p.gemini.buckets.push(Bucket {
            id: String::new(),
            window: Some(if b["window"] == "5h" {
                Window::FiveHours
            } else {
                Window::Weekly
            }),
            disabled: b["disabled"] == true,
            remaining: b["remaining"].as_f64(),
            fraction: b["fraction"] == true,
            reset_at: b["reset_at"].as_f64(),
        });
    }
    p
}

fn word(s: State) -> &'static str {
    match s {
        State::Idle => "idle",
        State::Running => "running",
        State::WeeklyFull => "weekly",
        State::Unreadable => "unreadable",
    }
}

#[test]
fn two_readings() {
    let g = Pool::Gemini;
    let all = cases("buckets");
    let idle = reading(&all[3][0]);
    for c in all {
        let p = reading(&c[0]);
        assert_eq!(word(judge_one(g, &p)), c[2]);
        let mut pair = vec![];
        for t in [None, Some(299.99), Some(300.), Some(301.)] {
            for (a, b) in [(&p, &idle), (&idle, &p)] {
                pair.push(word(judge_pool(g, (Some(0.), a), (t, b))));
            }
        }
        assert_eq!(json!(pair), c[3]);
        assert_eq!(json!(reset(g, &p, Window::FiveHours, 100.)), c[4]);
        assert_eq!(json!(reset(g, &p, Window::Weekly, 100.)), c[5]);
        assert_eq!(
            bucket_of(&p, g, Window::FiveHours).and_then(|b| b.remaining),
            c[6]["remaining"].as_f64()
        );
    }
}

#[test]
fn live_only() {
    for c in cases("buckets") {
        let p = reading(&c[0]);
        let found = live_windows(&p).map(|ws| {
            ws.into_iter()
                .map(|w| {
                    json!({"bucket":w.pool.as_str(),
            "window":if w.window==Window::Weekly {"secondary"}else{"primary"},
            "used_percent":w.used_percent,"window_minutes":w.window_minutes,"reset_at":w.reset_at})
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(json!(found), c[1], "{c}");
    }
}

#[test]
fn wrap_up() {
    for c in cases("chains") {
        let n = c[0].as_u64().unwrap();
        match unpack_window(n) {
            None => assert_eq!(c[1], json!([null, null, null])),
            Some((pool, w, at)) => {
                assert_eq!(
                    json!([pool.map(Pool::as_str), w.length().as_secs() / 60, at]),
                    c[1]
                );
                if let Some(p) = pool {
                    assert_eq!(pack_window(p, w, at.unwrap()), Some(n));
                }
            }
        }
    }
    for c in cases("await") {
        assert_eq!(json!(after_key(&c[0][0])), c[1]);
        assert_eq!(json!(awaited_resets(c[0].as_array().unwrap())), c[2]);
    }
}

#[test]
fn only_the_latest_matching_pause_holds() {
    for c in cases("pause") {
        let held = paused_until(c[0] == true, c[1].as_array().unwrap(), Pool::Gemini, 159.);
        assert_eq!(json!(held), c[2]);
    }
}
