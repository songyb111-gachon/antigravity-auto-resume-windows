//! The newest stop of each quota in real databases against the published Python (`app-antigravity/golden/export_reads.py`).
mod app;
#[path = "../../app-antigravity/tests/fixtures/mod.rs"]
mod fixtures;
mod world;
use antigravity_io::meter::Gauge;
use app::*;
use app_antigravity::errors::Pool;
use app_antigravity::quota::{ResetEvidence, combined, parse_usage};
use app_contract::error::{Answer, Coverage};
use app_contract::evidence::{QuotaKey, Reset};
use app_contract::ids::PoolId;
use app_contract::traits::Meter;
use rusqlite::params;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;

fn bytes_of(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

/// One world of the fixtures, and whether it has an error whose words nobody can read.
fn write(app: &App, world: &Value) -> bool {
    let mut odd = false;
    for (n, talk) in (1..).zip(world["talks"].as_array().unwrap()) {
        let one = Talk::new(n, &[]);
        app.put_summary(&app.summaries(), &one);
        if talk["missing"] == true {
            continue;
        }
        if talk["broken"] == true {
            fs::write(app.database(&one.id), [7; 5000]).unwrap();
            continue;
        }
        let steps = app.steps(&one.id);
        for row in talk["rows"].as_array().unwrap() {
            let words = row[2].as_str();
            let payload = match words {
                Some("null") => "NULL",
                Some("text") => "'words'",
                Some("long") => "zeroblob(1048577)",
                _ => "?3",
            };
            odd |= payload != "?3";
            let raw = words.filter(|_| payload == "?3").map(bytes_of);
            let query = format!(
                "INSERT INTO steps (idx, step_type, status, step_payload, metadata)
                 VALUES (?1, ?2, 3, coalesce(?3, {payload}), ?4)"
            );
            let time = row[3].as_str().map(bytes_of);
            let (index, kind) = (row[0].as_i64(), row[1].as_i64());
            steps
                .execute(&query, params![index, kind, raw, time])
                .unwrap();
        }
    }
    odd
}

#[test]
fn golden_stops() {
    let all = fixtures::read(include_str!(
        "../../app-antigravity/tests/golden/stops.json"
    ));
    let live = parse_usage(all["live"].as_str().unwrap().as_bytes());
    let mut same = 0;
    let mut differ: BTreeMap<&str, usize> = BTreeMap::new();
    for (n, world) in all["worlds"].as_array().unwrap().iter().enumerate() {
        let app = App::new(&format!("stops-{n}"));
        let odd = write(&app, world);
        let desktop = app.desktop();
        for (pool, name) in [(Pool::Gemini, "gemini"), (Pool::ClaudeGpt, "claude_gpt")] {
            let key = QuotaKey {
                owner: Answer::of(None, "not_said"),
                pool: PoolId::lit(name),
            };
            let found = Gauge::new(&desktop, None)
                .usage(&scope(), &key)
                .unwrap()
                .last_stop;
            let evidence = match found.items.first().map(|stop| stop.reset) {
                None => ResetEvidence::NoStop,
                Some(Answer::Known(Reset::At(at))) => ResetEvidence::Agreed(at.seconds()),
                Some(Answer::Known(Reset::NotBefore(at))) => ResetEvidence::Conflicting {
                    latest_reset: at.seconds(),
                },
                Some(_) => ResetEvidence::Unknown,
            };
            let stopped = found.items.first().and_then(|stop| match stop.stopped_at {
                Answer::Known(at) => Some(at.seconds()),
                Answer::Unknown(_) => None,
            });
            assert_eq!(
                stopped,
                world["stopped"][name].as_f64(),
                "{name} in {world}"
            );
            let unread = found.coverage != Coverage::Whole;
            for (reading, word) in [(None, "alone"), (Some(live.get(pool).unwrap()), "beside")] {
                let now = world["now"].as_f64().unwrap();
                let ours = combined(pool, evidence, reading, now, unread);
                let theirs = &world[word][name];
                if ours.available == theirs["available"].as_bool()
                    && ours.reset_at == theirs["reset_at"].as_f64()
                    && ours.reason.as_str() == theirs["reason"]
                {
                    same += 1;
                    continue;
                }
                // Never open where the reference is not, but for resets that do not agree and are all over.
                let why = if let ResetEvidence::Conflicting { latest_reset } = evidence {
                    if now < latest_reset {
                        assert_eq!(ours.available, Some(false), "{name} {word}: {world}");
                        // Which of them is right is not said.
                        assert_eq!(ours.reset_at, None, "{name} {word}: {world}");
                    } else {
                        let agreed = ResetEvidence::Agreed(latest_reset);
                        assert_eq!(ours, combined(pool, agreed, reading, now, unread));
                    }
                    "resets that do not agree"
                } else {
                    assert!(odd && unread, "{name} {word}: {ours:?} in {world}");
                    assert_eq!((ours.available, &theirs["available"]), (None, &true.into()));
                    "an error nobody can read"
                };
                *differ.entry(why).or_default() += 1;
            }
        }
    }
    println!("{same} the same, differ {differ:?}");
    assert!(same >= 400);
}
