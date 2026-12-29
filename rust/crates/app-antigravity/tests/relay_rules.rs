//! The relay protocol's own rules, and the attempt files of the published version (`golden/export2_relay.py`).
use app_antigravity::relay::{
    MAX_RECORD, MAX_TEXT, Meaning, NotStarted, Outcome, PROOF_LASTS, Refusal, SendAnswer,
    document::{
        BeatFile, Identity, RESULT_FORMAT, RecordClaim, RelayStatus, Request, beat_document,
        may_beat, relay_status,
    },
    name::{self, FileKind, Folder},
    watcher::{self, Draft, DraftFacts},
    worker::{ClaimRow, Created, Evidence, Place, Ready},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
fn cases(text: &str) -> Vec<Value> {
    serde_json::from_str(text).expect("fixtures")
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn count(seen: &mut BTreeMap<String, usize>, why: impl Into<String>) {
    *seen.entry(why.into()).or_default() += 1;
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
const ID: &str = "0123456789abcdef0123456789abcdef";
const UUID: &str = "12345678-1234-4234-8234-123456789abc";
fn draft(text: &str, relay: Option<Identity>) -> Result<Draft, SendAnswer> {
    Draft::new(DraftFacts {
        id: ID,
        conversation: UUID,
        text,
        relay,
        home_key: Some(&"a1".repeat(32)),
        record_claim: None,
    })
}
const RUN: Identity = Identity {
    pid: 7,
    started_at: 900.0,
};
fn message(length: usize) -> String {
    let mark = "[antigravity-auto-resume:0123456789abcdef]";
    format!(
        "{mark}{}",
        "\u{1f600}".repeat(length.saturating_sub(mark.len()))
    )
}

/// The reference takes any whole number that Python can compare. Here one that a float cannot hold exactly is
/// refused, since two of them could look equal. Every time a clock gives is far below that.
#[test]
fn differs_times_a_float_cannot_hold() {
    let raw = |at: &str| {
        format!(
            r#"{{"format":"antigravity-auto-resume-relay-heartbeat-v2","pid":7,"started_at":{at},"last_beat_at":{at}}}"#
        )
    };
    let status = |at: &str, now: f64| relay_status(BeatFile::Read(raw(at).as_bytes()), now);
    assert_eq!(
        status("9007199254740993", 9_007_199_254_740_994.0),
        RelayStatus::Stale
    );
    assert!(
        status("253402300799", 253_402_300_800.0)
            .identity()
            .is_some()
    );
    assert!(status("1.5", 2.0).identity().is_some());
}

/// The reference calls a copy it could remove `withdrawn`. Here the marker of the ID decides, made by the watcher:
/// a second copy of a request that a relay has taken proves nothing about the first, and a removal and a relay's
/// rename can both succeed.
#[test]
fn differs_withdrawal_needs_the_marker() {
    let end = |removed, marker, after| watcher::withdraw(removed, marker, 1000.0, 1000.0 + after);
    // The ordinary case stays: nobody took it, and the wait was its 50 seconds, or some minutes with a short sleep.
    for after in [0.0, 50.0, 600.0, PROOF_LASTS] {
        assert_eq!(end(true, Created::Made, after), Outcome::Withdrawn);
        // The file was gone: no relay had made the marker, so none starts a child any more.
        assert_eq!(end(false, Created::Made, after), Outcome::Withdrawn);
    }
    for removed in [false, true] {
        for marker in [Created::Exists, Created::Failed, Created::Unknown] {
            assert_eq!(end(removed, marker, 50.0), Outcome::Unanswered);
        }
    }
    // An hour later a relay's own marker would be gone, so the watcher's says nothing. Nor does a clock set back.
    for after in [PROOF_LASTS + 1.0, 4000.0, -1.0, f64::NAN] {
        assert_eq!(end(true, Created::Made, after), Outcome::Unanswered);
        assert_eq!(end(false, Created::Made, after), Outcome::Unanswered);
    }
}

/// "Nothing was sent" is believed from an answer of the ordinary time, and not from one given when the marker of an
/// earlier copy may be gone. An answer that it was sent is believed whenever it comes.
#[test]
fn differs_a_late_refusal_proves_nothing() {
    let request = draft(&message(100), Some(RUN))
        .expect("a draft")
        .publish(Some(true), 1000.0, 50.0)
        .expect("published");
    let read = |outcome: &str, after: f64| {
        let row = json!({"format": RESULT_FORMAT, "request_id": ID, "outcome": outcome, "finished_at": 1000.0 + after,
                         "relay_identity": [RUN.pid, RUN.started_at], "target_home_key": request.document()["target_home_key"]});
        request
            .read_answer(row.to_string().as_bytes())
            .map(Outcome::meaning)
    };
    for after in [0.0, 31.0, 900.0, PROOF_LASTS] {
        assert_eq!(read("expired", after), Some(Meaning::NotStarted));
        assert_eq!(read("refused:consent", after), Some(Meaning::NotStarted));
    }
    for after in [PROOF_LASTS + 1.0, 4000.0] {
        assert_eq!(read("expired", after), Some(Meaning::Unclear));
        assert_eq!(read("refused:consent", after), Some(Meaning::Unclear));
        assert_eq!(read("sent", after), Some(Meaning::Accepted));
    }
}

/// The longest text is counted in characters, as the reference counts it, and still fits the document's size.
#[test]
fn the_longest_text_passes_and_one_more_does_not() {
    let longest = message(MAX_TEXT);
    let request = draft(&longest, Some(RUN))
        .expect("the longest text")
        .publish(Some(true), 1000.0, 50.0)
        .expect("published");
    let raw = request.document().to_string();
    assert!(raw.len() <= MAX_RECORD);
    assert_eq!(Request::read(Some(raw.as_bytes()), ID, 1001.0), Ok(request));
    assert_eq!(
        draft(&message(MAX_TEXT + 1), Some(RUN)),
        Err(SendAnswer::NotStarted(NotStarted::Relay(Outcome::Refused(
            Refusal::Text
        ))))
    );
}

#[test]
fn a_draft_needs_one_short_marker_and_a_relay() {
    let mark = "[antigravity-auto-resume:0123456789abcdef]";
    assert!(draft(mark, Some(RUN)).is_ok());
    let long = format!("[antigravity-auto-resume:{}]", "a1".repeat(32));
    for text in ["Go on.", &format!("{mark}{mark}"), &long] {
        assert_eq!(
            draft(text, Some(RUN)),
            Err(SendAnswer::NotStarted(NotStarted::Preflight)),
            "{text}"
        );
    }
    assert_eq!(
        draft(mark, None),
        Err(SendAnswer::NotStarted(NotStarted::Relay(Outcome::Refused(
            Refusal::Unbound
        ))))
    );
}

#[test]
fn files_are_known_by_name_and_kept_for_their_time() {
    let part = name::taken_file(ID, &"f".repeat(32)).expect("a name");
    let request = name::document_file(ID).expect("a name");
    for (folder, file, kind, kept) in [
        (Folder::Requests, request.as_str(), FileKind::Request, None),
        (Folder::Results, &request, FileKind::Result, Some(86400.0)),
        (Folder::Claims, ID, FileKind::Marker, Some(3600.0)),
        (Folder::Claims, &part, FileKind::Taken, Some(30.0)),
    ] {
        assert_eq!(name::file_kind(folder, file), Some(kind), "{file}");
        assert_eq!(kind.kept_for(), kept);
        assert!(!kind.may_remove(kept.unwrap_or(1e9)));
        assert_eq!(kind.may_remove(kept.unwrap_or(1e9) + 1.0), kept.is_some());
        assert!(!kind.may_remove(f64::NAN));
    }
    for file in [
        "heartbeat.json",
        "x.part",
        "",
        &format!("{ID}.json.json"),
        &format!("{ID}-x.part"),
    ] {
        for folder in [Folder::Requests, Folder::Claims, Folder::Results] {
            assert_eq!(name::file_kind(folder, file), None, "{file}");
        }
    }
    assert_eq!(name::document_file("x"), None);
    assert_eq!(name::taken_file(ID, "x"), None);
}

#[test]
fn only_the_newest_relay_of_a_living_app_beats() {
    let older = beat_document(RUN, 901.0, "0.1.2")
        .expect("a heartbeat")
        .to_string();
    let RelayStatus::On(beat) = relay_status(BeatFile::Read(older.as_bytes()), 902.0) else {
        panic!("its own heartbeat is not read as on");
    };
    assert_eq!(
        (beat.identity, beat.version.as_deref(), beat.takes_records),
        (RUN, Some("0.1.2"), true)
    );
    let raw = older.as_bytes();
    let older = Some(raw);
    assert!(may_beat(None, 900.0, Some(true), 902.0));
    assert!(may_beat(older, 900.0, Some(true), 902.0));
    assert!(may_beat(older, 950.0, Some(true), 951.0));
    assert!(!may_beat(older, 900.0, Some(false), 902.0));
    assert!(!may_beat(older, 900.0, None, 902.0));
    assert!(!may_beat(older, 900.0, Some(true), f64::NAN));
    // One that started before the relay that runs now keeps out, for as long as that one is on.
    let on = |now| relay_status(BeatFile::Read(raw), now).identity();
    let mut turned = 0;
    for tenths in 9010..9500 {
        let now = f64::from(tenths) / 10.0;
        assert_eq!(
            may_beat(older, 899.0, Some(true), now),
            on(now).is_none(),
            "{now}"
        );
        turned += usize::from(on(now).is_none());
    }
    assert!(turned > 10 && turned < 480);
    // Written while the clock was ahead: no relay is on, so none is kept out.
    assert!(may_beat(older, 800.0, Some(true), 850.0));
    assert_eq!(beat_document(RUN, f64::NAN, "1"), None);
}

/// The marker's name is the published one for every number Python can spell, or an upgrade would forget an attempt.
#[test]
fn golden_attempt_file() {
    let all = cases(include_str!("golden/relay_attempt.json"));
    let mut spelled = BTreeMap::new();
    for c in &all {
        // Read the moment from Python's own spelling, not from the file's number.
        let at: f64 = text(&c["spelled"]).parse().expect("a number");
        assert_eq!(
            name::attempt_file(text(&c["key"]), at).as_deref(),
            c["file"].as_str(),
            "{c}"
        );
        let word = text(&c["spelled"]);
        count(
            &mut spelled,
            if word.contains("e+") {
                "large"
            } else if word.contains("e-") {
                "small"
            } else {
                "plain"
            },
        );
    }
    println!("attempt files: {} cases, {spelled:?}, 0 differ", all.len());
    assert!(all.len() >= 500 && spelled.len() == 3);
    for (key, at) in [
        ("", 1.0),
        ("a b", 1.0),
        ("a\0b", 1.0),
        ("k", f64::NAN),
        ("k", f64::INFINITY),
    ] {
        assert_eq!(name::attempt_file(key, at), None);
    }
}

/// An attempt file the Python version left stops this version's relay before any child, for a recovery and for a
/// message of the edition's own. The names are the golden ones, not made here.
#[test]
fn an_attempt_file_of_the_published_version_stops_the_send() {
    let left = cases(include_str!("golden/relay_attempt.json"));
    let key = "c3".repeat(32);
    let mark = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";
    let home = "a1".repeat(32);
    let mut stopped = 0;
    for c in left.iter().filter(|c| c["key"] == key.as_str()) {
        let at: f64 = text(&c["spelled"]).parse().expect("a number");
        if !(1.0..9e15).contains(&at) {
            continue; // no clock gives it, and a request with it is refused before this
        }
        let claims = [text(&c["file"]).to_owned()];
        for record in [false, true] {
            let request = Draft::new(DraftFacts {
                id: ID,
                conversation: UUID,
                text: &format!("Go on. {mark}"),
                relay: Some(RUN),
                home_key: Some(&home),
                record_claim: record.then(|| RecordClaim {
                    record_id: key.clone(),
                    claimed_at: at,
                }),
            })
            .expect("a draft")
            .publish(Some(true), at + 1.0, 50.0)
            .expect("published");
            let place = Place {
                own: RUN,
                beat_before: Some(RUN),
                beat_after: Some(RUN),
                home_key: Some(&home),
                idle: Some(true),
            };
            let rows = [ClaimRow {
                interruption_id: &key,
                marker: mark,
                home_key: "h",
                submitting: true,
                legacy: false,
                submitted_at: Some(at),
            }];
            let facts = json!({"attempted": false, "bound": true, "permitted": true, "still_bound": true, "unchanged": true, "same_stop": true});
            let ready = Ready::new(request, at + 2.0, &place, true).expect("ready");
            let permitted = ready
                .permit(&evidence(record, &rows, "h", &facts))
                .expect("permitted");
            // What creating the file finds, with the old version's file in the folder.
            let made = if claims.iter().any(|file| file == permitted.marker_file()) {
                Created::Exists
            } else {
                Created::Made
            };
            assert_eq!(
                permitted.attempt(made).err(),
                Some(Outcome::Unanswered),
                "{c}"
            );
            stopped += 1;
        }
    }
    println!("old attempt files that stop a send: {stopped}");
    assert!(stopped >= 200);
}
