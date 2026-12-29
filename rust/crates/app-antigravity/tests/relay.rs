//! The relay's documents and steps against the published Python (`golden/export2_relay.py`).
mod fixtures;
use app_antigravity::relay::{
    Meaning, NotStarted, Outcome, SendAnswer,
    document::{BeatFile, Identity, RecordClaim, RelayStatus, Request, relay_status},
    name::{self, HomeKind, Reservation},
    seen::{Kept, RelaySeen},
    watcher::{self, Draft, DraftFacts},
    worker::{
        ChildEnd, ClaimRow, Created, Evidence, Host, Marked, Place, Ready, Taken, plugin_enabled,
    },
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn cases(text: &str) -> Vec<Value> {
    serde_json::from_value(crate::fixtures::read(text)).expect("fixtures")
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}
fn identity(v: &Value) -> Option<Identity> {
    Identity::read(v)
}
fn count(seen: &mut BTreeMap<String, usize>, why: impl Into<String>) {
    *seen.entry(why.into()).or_default() += 1;
}
fn marked(id: &str) -> Marked {
    Taken::new(&format!("{id}.json"), true)
        .and_then(|taken| taken.mark(Created::Made))
        .expect("a taken request")
}

#[test]
fn golden_request_problem() {
    let mut accepted = 0;
    let mut differ = BTreeMap::new();
    let all = cases(include_str!("golden/relay_request.json"));
    for c in &all {
        let deep;
        let raw = match c["raw"].as_str() {
            Some(raw) => raw,
            None => {
                deep = "[".repeat(c["deep"].as_u64().unwrap_or_default() as usize);
                &deep
            }
        };
        let own = Identity {
            pid: 4242,
            started_at: 900.25,
        };
        let place = Place {
            own,
            beat_before: identity(&c["before"]),
            beat_after: identity(&c["after"]),
            home_key: c["home"].as_str(),
            idle: c["idle"].as_bool(),
        };
        let now = num(&c["now"]);
        let ours = Request::read(Some(raw.as_bytes()), text(&c["id"]), now)
            .and_then(|request| Ready::new(request, now, &place, true))
            .err()
            .map(Outcome::text);
        if ours.as_deref() == c["expected"].as_str() {
            accepted += usize::from(ours.is_none());
        } else {
            assert!(ours.is_some(), "accepted what the reference refuses: {c}");
            // Python reads `Infinity`, which is no JSON; the whole document is refused here.
            assert!(
                raw.contains("Infinity") || raw.is_empty() || c["raw"].is_null(),
                "{ours:?} {c}"
            );
            assert_eq!(ours.as_deref(), Some("refused:format"));
            assert!(!c["expected"].is_null());
            count(&mut differ, "not JSON");
        }
    }
    println!(
        "requests: {} cases, {accepted} accepted, differ {differ:?}",
        all.len()
    );
    assert!(all.len() >= 900 && accepted >= 100);
    assert_eq!(differ, BTreeMap::from([("not JSON".to_owned(), 19)]));
}

#[test]
fn golden_heartbeat() {
    let all = cases(include_str!("golden/relay_beat.json"));
    let mut on = 0;
    let mut differ = 0;
    for c in &all {
        let raw = text(&c["raw"]);
        let file = match text(&c["file"]) {
            "missing" => BeatFile::Missing,
            "unreadable" => BeatFile::Unreadable,
            _ => BeatFile::Read(raw.as_bytes()),
        };
        let ours = relay_status(file, num(&c["now"]));
        assert_eq!(ours.as_str(), c["state"], "{c}");
        assert_eq!(ours.identity(), identity(&c["identity"]), "{c}");
        assert_eq!(ours.takes_records(), c["takes"] == true, "{c}");
        if let RelayStatus::On(beat) = ours {
            on += 1;
            if beat.version.as_deref() != c["version"].as_str() {
                differ += 1;
                println!("version {:?} {}", beat.version, c["version"]);
            }
        }
    }
    println!(
        "heartbeats: {} cases, {on} on, {differ} versions differ",
        all.len()
    );
    assert!(all.len() >= 500 && on >= 100);
    assert_eq!(differ, 0);
}

#[test]
fn golden_outcomes_and_answers() {
    let all = cases(include_str!("golden/relay_outcome.json"));
    let mut too_large = 0;
    for c in &all {
        let word = text(&c["text"]);
        let ours = Outcome::from_receipt(word);
        if ours.is_none() && c["receipt"] == true {
            // A code no process has.
            assert_eq!(word, format!("failed:{}", "9".repeat(30)));
            too_large += 1;
            continue;
        }
        assert_eq!(ours.is_some(), c["receipt"] == true, "{c}");
        // The two words only the watcher makes are read here the way it makes them.
        let outcome = if word == "withdrawn" {
            Some(Outcome::Withdrawn)
        } else {
            ours
        };
        let answer = outcome.map_or(SendAnswer::Unknown, Outcome::answer);
        assert_eq!(answer.outcome(), c["outcome"], "{c}");
        assert_eq!(answer.error_code().as_deref(), c["code"].as_str(), "{c}");
    }
    println!("outcomes: {} cases, {too_large} differ", all.len());
    assert_eq!(too_large, 1);
}

#[test]
fn golden_names_and_home_keys() {
    let all = cases(include_str!("golden/relay_name.json"));
    for c in &all {
        let reservation = Reservation::new(text(&c["key"]), num(&c["at"])).expect("a reservation");
        assert_eq!(reservation.marker_file(), c["attempt"], "{c}");
        let folder = text(&c["folder"]);
        let homes =
            [HomeKind::Relay, HomeKind::Record, HomeKind::Cli].map(|k| name::home_key(k, folder));
        assert_eq!(json!(homes), c["homes"], "{c}");
    }
    println!("names: {} cases, 0 differ", all.len());
    assert!(all.len() >= 500);
}

#[test]
fn golden_send_from_the_watcher() {
    let all = cases(include_str!("golden/relay_send.json"));
    let mut seen = BTreeMap::new();
    let mut differ = BTreeMap::new();
    for c in &all {
        let claim = c["claim"].as_object().map(|row| RecordClaim {
            record_id: text(&row["record_id"]).to_owned(),
            claimed_at: num(&row["claimed_at"]),
        });
        let home = "a1".repeat(32);
        let draft = Draft::new(DraftFacts {
            id: &"0123456789abcdef".repeat(2),
            conversation: text(&c["conversation"]),
            text: text(&c["text"]),
            relay: identity(&c["identity"]),
            home_key: Some(&home),
            record_claim: claim,
        });
        let draft = draft.and_then(|draft| {
            let Some(model) = c["model"].as_str() else {
                return Ok(draft);
            };
            let identity = identity(&c["identity"]).unwrap();
            let beat =
                app_antigravity::relay::document::beat_document(identity, num(&c["now"]), "0.1.2")
                    .unwrap();
            let status = relay_status(BeatFile::Read(beat.to_string().as_bytes()), num(&c["now"]));
            draft
                .with_model(model, &status)
                .map_err(|why| Outcome::Refused(why).answer())
        });
        let theirs = text(&c["outcome"]);
        let now = num(&c["now"]);
        let timeout = num(&c["timeout"]);
        let fault = text(&c["fault"]);
        let ours = match draft {
            Err(SendAnswer::NotStarted(NotStarted::Preflight)) => {
                // The backend asks this before `request_send`, which the reference tests on its own here. For a text
                // with no marker the published backend sends nothing either.
                count(&mut differ, "preflight");
                continue;
            }
            Err(SendAnswer::NotStarted(NotStarted::Relay(outcome))) => outcome,
            Err(other) => panic!("{other:?}"),
            Ok(_) if fault == "guard" => watcher::publish_failed(false),
            Ok(draft) => match draft.publish(c["permitted"].as_bool(), now, timeout) {
                Err(outcome) => outcome,
                Ok(_) if fault == "write" => watcher::publish_failed(true),
                Ok(request) => {
                    assert_eq!(request.document(), c["request"], "{c}");
                    if fault == "leave" {
                        watcher::publish_failed(true)
                    } else {
                        let raw = c["answer"].to_string();
                        (timeout >= 20.0)
                            .then(|| request.read_answer(raw.as_bytes()))
                            .flatten()
                            .unwrap_or_else(|| {
                                let at = request.created_at();
                                // The reference goes by the removal and makes no marker. Where it has none to
                                // go by, a relay came first here: the marker is there.
                                let removed = c["removed"] == true;
                                let marker = if removed {
                                    Created::Made
                                } else {
                                    Created::Exists
                                };
                                watcher::withdraw(removed, marker, at, at + 50.0)
                            })
                    }
                }
            },
        };
        assert_eq!(ours.text(), theirs, "{c}");
        count(&mut seen, theirs);
    }
    assert_eq!(differ["preflight"], 286);
    assert_eq!(seen["refused:model"], 1);
    println!("sends: {} cases, {seen:?}, differ {differ:?}", all.len());
    assert!(seen["sent"] >= 50 && seen["withdrawn"] >= 50 && seen["unanswered"] >= 50);
}

fn evidence<'a>(
    record: bool,
    rows: &'a [ClaimRow<'a>],
    home: &'a str,
    facts: &Value,
) -> Evidence<'a> {
    let fact = |name: &str| facts[name].as_bool();
    if record {
        Evidence::Record {
            attempted: fact("attempted"),
            bound: fact("bound"),
            permitted: fact("permitted"),
            still_bound: fact("still_bound"),
        }
    } else {
        Evidence::Recovery {
            rows,
            record_home_key: home,
            permitted: fact("permitted"),
            unchanged: fact("unchanged"),
            same_stop: fact("same_stop"),
        }
    }
}

#[test]
fn golden_send_from_the_relay() {
    let all = cases(include_str!("golden/relay_worker.json"));
    let mut seen = BTreeMap::new();
    let mut children = 0;
    let (mut differ, mut hidden) = (0, 0);
    for c in &all {
        let facts = &c["facts"];
        let now = num(&c["now"]);
        let home = "a1".repeat(32);
        let own = Identity {
            pid: 4242,
            started_at: 900.25,
        };
        let place = |now: f64, second: &str| {
            let place = Place {
                own,
                beat_before: (second != "refused:relay_changed").then_some(own),
                beat_after: Some(own),
                home_key: Some(&home),
                idle: Some(true),
            };
            (if second == "expired" { now + 28.0 } else { now }, place)
        };
        let rows: Vec<ClaimRow<'_>> = c["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| ClaimRow {
                interruption_id: text(&row["interruption_id"]),
                marker: text(&row["marker"]),
                home_key: text(&row["home_key"]),
                submitting: row["state"] == "submitting",
                legacy: row["legacy"] == true,
                submitted_at: row["submitted_at"].as_f64(),
            })
            .collect();
        let raw = text(&c["request"]);
        let record = raw.contains("record_claim");
        let desktop = "d4".repeat(32);
        let mut started: Vec<Value> = Vec::new();
        let (_, request) = marked(text(&c["id"])).read(Some(raw.as_bytes()), now);
        let allowed = request
            .as_ref()
            .ok()
            .map(|r| r.model() == facts["reserved_model"].as_str());
        let ours = request
            .and_then(|r| Ready::new(r, now, &place(now, "").1, facts["command"] == true))
            .and_then(|ready| ready.permit(&evidence(record, &rows, &desktop, facts)))
            .and_then(|permitted| {
                permitted.attempt(match text(&facts["marker"]) {
                    "made" => Created::Made,
                    "exists" => Created::Exists,
                    _ => Created::Failed,
                })
            })
            .and_then(|attempted| {
                let (now, place) = place(now, text(&facts["second"]));
                attempted.last_check_with_model(
                    now,
                    &place,
                    Host {
                        stopping: facts["stopping"] == true,
                        app_alive: facts["alive"].as_bool(),
                        plugin_enabled: facts["enabled"].as_bool(),
                    },
                    allowed,
                )
            })
            .map(|launch| {
                let end = if facts["launch"] != true {
                    ChildEnd::NeverStarted
                } else {
                    started.push(json!(launch.arguments()));
                    facts["code"]
                        .as_i64()
                        .map_or(ChildEnd::TimedOut, ChildEnd::Exited)
                };
                launch.ended(end, facts["guard_kept"] == true)
            })
            .unwrap_or_else(|refused| refused);
        assert_eq!(json!(started), c["started"], "{c}");
        children += started.len();
        let theirs = text(&c["outcome"]);
        if ours.text() == theirs {
            count(&mut seen, theirs);
        } else {
            // A fault on letting the lock go, before any child: the reference then says only `consent`, even where the
            // reservation's marker showed that a child may have run before. Here that stays unclear.
            assert_eq!(
                (theirs, facts["guard_kept"] == false),
                ("refused:consent", true),
                "{ours:?} {c}"
            );
            assert!(started.is_empty());
            if ours.meaning() != Meaning::NotStarted {
                assert_eq!(ours, Outcome::Unanswered);
                assert!(
                    facts["marker"] == "exists" || facts["attempted"] == true,
                    "{c}"
                );
                hidden += 1;
            }
            differ += 1;
        }
    }
    println!(
        "relay runs: {} cases, {children} children, {seen:?}, {differ} differ, {hidden} unclear only here",
        all.len()
    );
    assert_eq!((children, differ, hidden), (413, 10, 1));
}

#[test]
fn golden_plugin_switch() {
    let all = cases(include_str!("golden/relay_plugin.json"));
    let mut on = 0;
    for c in &all {
        let ours = plugin_enabled(Some(text(&c["raw"]).as_bytes()));
        assert_eq!(ours, c["enabled"] == true, "{c}");
        on += usize::from(ours);
    }
    assert!(!plugin_enabled(None));
    println!("plugin switch: {} cases, {on} on, 0 differ", all.len());
}

#[test]
fn golden_relay_seen() {
    let all = cases(include_str!("golden/relay_seen.json"));
    let mut said = 0;
    for c in &all {
        let kept = c["kept"]
            .as_str()
            .and_then(|raw| Kept::read(raw.as_bytes()));
        let mut ours = RelaySeen::new(kept, c["version"].as_str());
        assert_eq!(
            json!([ours.seen_current, ours.updated_from]),
            c["start"],
            "{c}"
        );
        for (look, answer) in c["looks"]
            .as_array()
            .into_iter()
            .flatten()
            .zip(c["answers"].as_array().into_iter().flatten())
        {
            let found = ours.look(look[0].as_bool(), look[1].as_bool());
            assert_eq!(
                json!([found.restart_after, found.keep.map(|k| k.document())]),
                *answer,
                "{c}"
            );
            said += usize::from(!answer[0].is_null());
        }
    }
    println!("relay seen: {} cases, {said} told, 0 differ", all.len());
    assert!(said >= 50);
}
