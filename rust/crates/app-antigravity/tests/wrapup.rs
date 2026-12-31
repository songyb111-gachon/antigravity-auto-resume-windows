//! What a conversation that was wrapped up goes on with, against the Python program (`golden/export_wrapup.py`).
mod fixtures;
use app_antigravity::{
    errors::Pool,
    models::pool_room,
    quota::{Window, parse_usage},
    switching::{ActiveSwitch, Listed, Picks, ReturnMode, clamp_min_percent},
    wrapup::{Ask, Before, Seen, Taken, Wrapped, switch},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn cases(name: &str) -> Vec<Value> {
    let mut all = fixtures::read(include_str!("golden/wrapup.json"));
    serde_json::from_value(all[name].take()).expect("cases")
}
fn pool(word: &Value) -> Pool {
    match word.as_str() {
        Some("gemini") => Pool::Gemini,
        Some("claude_gpt") => Pool::ClaudeGpt,
        _ => panic!("{word}"),
    }
}
fn taken(said: &Value) -> Option<Taken> {
    Some(Taken {
        age: said.get(0)?.as_f64()?,
        pools: parse_usage(said[1].as_str()?.as_bytes()),
    })
}
fn asked(ask: Ask) -> Value {
    match ask {
        Ask::Held => Value::Null,
        Ask::AtMost(seconds) => json!(seconds),
    }
}
fn wrapped(c: &Value) -> Wrapped {
    Wrapped {
        pool: c.get("pool").map_or(Pool::Gemini, pool),
        window: match c.get("minutes").and_then(Value::as_u64) {
            Some(10080) => Window::Weekly,
            _ => Window::FiveHours,
        },
        reset: c.get("reset").and_then(Value::as_u64),
        created_at: c.get("created").and_then(Value::as_f64).unwrap_or(0.0),
    }
}

#[test]
fn golden_reset_windows() {
    let (mut yes, mut amounts) = (0, 0);
    for c in cases("reset") {
        let mut asks = Vec::new();
        let mut last = None;
        let ours = wrapped(&c).has_reset(&c["options"], c["now"].as_f64().unwrap(), |ask| {
            asks.push(asked(ask));
            last = taken(&c[if ask == Ask::Held { "held" } else { "taken" }]);
            last.clone()
        });
        assert_eq!(json!(asks), c["asked"], "{c}");
        if ours != (c["answer"] == true) {
            // An amount that is left: the reference takes it for a share.
            let w = wrapped(&c);
            let pools = last.expect("a reading").pools;
            let bucket = app_antigravity::limits::bucket_of(&pools, w.pool, w.window).unwrap();
            assert!(!ours && !bucket.fraction, "{c}");
            amounts += 1;
        }
        yes += usize::from(ours);
    }
    println!("{yes} have reset, {amounts} say an amount");
    assert!(yes >= 20 && amounts <= 20);
}

#[test]
fn golden_renewed_rows() {
    let all = cases("renewed");
    for c in &all {
        let ours = Seen::in_row(&c["row"]).is_some_and(|s| wrapped(c).is_renewed(s, &c["options"]));
        assert_eq!(json!(ours), c["answer"], "{c}");
    }
    assert_eq!(all.len(), 420);
    // No recorded row is switched off. The reference refuses one as well.
    let row = json!({"used_percent": 1.0, "reset_at": null});
    assert!(Seen::in_row(&row).is_some());
    let off = json!({"used_percent": 1.0, "reset_at": null, "disabled": true});
    assert_eq!(Seen::in_row(&off), None);
}

/// Our switch for a case, with what was asked for on the way.
fn decided(c: &Value, credits_safe: Option<bool>) -> (Value, Vec<Value>, usize) {
    let words: BTreeMap<String, String> = serde_json::from_value(c["words"].clone()).unwrap();
    let rows = c["rows"].as_array().unwrap();
    let active = c["active"].as_object().map(|a| ActiveSwitch {
        from_model: a["from_model"].as_str(),
        from_pool: pool(&a["from_pool"]),
        to_model: a["to_model"].as_str().unwrap(),
        to_pool: pool(&a["to_pool"]),
    });
    let before = Before {
        wrapped: wrapped(c),
        armed: c["armed"] == true,
        model: c["model"].as_str(),
        model_before_ours: c["before"].as_str(),
        active,
        return_mode: ReturnMode::from_code(c["options"]["pool_return_mode"].as_i64()),
        picks: Picks::from_wordings(&words),
        min_percent: c["options"]["pool_min_percent"].as_i64(),
        credits_safe,
        pausing: c["pausing"] == true,
        rows,
        now: c["now"].as_f64().unwrap(),
    };
    let (mut asks, mut lists) = (Vec::new(), 0);
    let offer = switch(
        &before,
        |ask| {
            asks.push(asked(ask));
            taken(&c["taken"])
        },
        |_| {
            lists += 1;
            match (c["listed"][0] == "ok", c["listed"][1] == true) {
                (false, _) => Listed::Unavailable,
                (true, true) => Listed::Present,
                (true, false) => Listed::Absent,
            }
        },
    );
    let offer = offer.map(|o| {
        json!({"from_model": o.from_model, "from_pool": o.from_pool.as_str(), "to_model": o.model,
               "to_pool": o.pool.as_str(), "returning": o.returning})
    });
    (json!(offer), asks, lists)
}

#[test]
fn golden_switches_after_a_wrap_up() {
    let (mut offered, mut back, mut small) = (0, 0, 0);
    for c in cases("switch") {
        let (ours, asks, lists) = decided(&c, Some(true));
        assert_eq!(json!(asks), c["asked"], "{c}");
        if ours != c["answer"] || lists != c["lists"].as_array().unwrap().len() {
            // The room that `pool_room` asks for in an idle window, and a reading that does not show every window.
            assert!(ours.is_null() && lists == 0, "{ours} in {c}");
            let target = if c["pool"] == "gemini" {
                Pool::ClaudeGpt
            } else {
                Pool::Gemini
            };
            let minimum = clamp_min_percent(c["options"]["pool_min_percent"].as_i64());
            let pools = taken(&c["taken"]).expect("a reading").pools;
            assert_ne!(pool_room(pools.get(target).unwrap(), minimum), Some(true));
            small += 1;
        }
        offered += usize::from(!ours.is_null());
        back += usize::from(ours["returning"] == true);
        // Nothing is read or listed for a switch that could be paid for.
        for unsafe_ in [None, Some(false)] {
            assert_eq!(decided(&c, unsafe_), (Value::Null, vec![], 0), "{c}");
        }
    }
    println!("{offered} offered, {back} of them back, {small} with too little room");
    assert!(offered >= 100 && back >= 10 && small <= 20);
}

#[test]
fn a_time_that_is_no_number_shows_no_reset() {
    let c = cases("reset")
        .into_iter()
        .find(|c| c["answer"] == true)
        .unwrap();
    let read = |_| taken(&c["taken"]).or_else(|| taken(&c["held"]));
    let one = wrapped(&c);
    assert!(!one.has_reset(&c["options"], f64::NAN, read));
    let unknown = Wrapped {
        created_at: f64::NAN,
        ..one
    };
    assert!(!unknown.has_reset(&c["options"], c["now"].as_f64().unwrap(), read));
}
