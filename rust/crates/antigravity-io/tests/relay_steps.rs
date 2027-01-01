//! Both ends' steps with real files and a real child, one case at a time, each beside the ordinary case.
mod pair;
mod world;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::nonce;
use antigravity_io::relay::worker::{Handled, Relay};
use antigravity_io::relay::{Step, watcher::Watcher};
use app_antigravity::relay::document::{RESULT_FORMAT, RecordClaim};
use app_antigravity::relay::watcher::{Draft, DraftFacts};
use app_antigravity::relay::{Outcome, Refusal};
use pair::*;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{Mutex, atomic::Ordering};
use std::time::{Duration, SystemTime};
use world::*;

const DELETE: u32 = 0x0001_0000;
const DELETE_ON_CLOSE: u32 = 0x0400_0000;

#[test]
fn an_ordinary_request_is_sent_once_and_leaves_only_its_markers() {
    let pair = Pair::new("ordinary");
    let relay = pair.relay();
    let (end, handled) = pair.send(&relay, 7);
    assert_eq!(end, Outcome::Sent);
    let done = Handled::Done {
        outcome: Outcome::Sent,
        answered: true,
    };
    assert_eq!(handled, [done]);
    let given = format!("{CONVERSATION}\n{}", text(&marker(7)));
    assert_eq!(pair.scene.starts(&marker(7)), [given], "word for word");
    assert!(pair.scene.names("requests_bound").is_empty());
    assert!(
        pair.scene.names("results").is_empty(),
        "the answer is read and removed"
    );
    let claims = pair.scene.names("claims");
    assert_eq!(
        claims.len(),
        2,
        "the ID's marker and the reservation's: {claims:?}"
    );
    assert!(claims.contains(&attempt_of(&marker(7))));
    let log = fs::read_to_string(pair.scene.at("relay.jsonl")).unwrap();
    assert!(log.contains("\"sent\"") && !log.contains("Go on"), "{log}");
}

#[test]
fn every_refusal_reaches_the_watcher_and_starts_nothing() {
    type Turn = (&'static str, fn(&Yes));
    let turns: [Turn; 5] = [
        ("agentapi_unavailable", |yes| {
            yes.launches.store(false, Ordering::SeqCst)
        }),
        ("conversation_unavailable", |yes| {
            yes.idle.store(false, Ordering::SeqCst)
        }),
        ("consent", |yes| yes.consent.store(false, Ordering::SeqCst)),
        ("app_exited", |yes| yes.alive.store(false, Ordering::SeqCst)),
        ("disabled", |yes| yes.enabled.store(false, Ordering::SeqCst)),
    ];
    for (word, turn) in turns {
        let pair = Pair::new("refused");
        let relay = pair.relay();
        turn(&pair.ground);
        let (end, _) = pair.send(&relay, 1);
        assert_eq!(end.text(), format!("refused:{word}"));
        assert!(pair.scene.starts(&marker(1)).is_empty());
    }
}

#[test]
fn a_request_nobody_takes_is_withdrawn_for_good_and_a_copy_of_it_is_never_sent() {
    let pair = Pair::new("withdrawn");
    let relay = pair.relay();
    let id = nonce().unwrap();
    let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
    let waiting = Watcher::new(&pair.folders, &SystemClock)
        .publish(one, Some(true), 0.2)
        .unwrap();
    let file = pair.scene.at("requests_bound").join(format!("{id}.json"));
    let copy = fs::read(&file).unwrap();
    assert_eq!(waiting.finish(), Outcome::Withdrawn);
    assert!(!file.exists());
    fs::write(&file, copy).unwrap();
    assert_eq!(relay.handle(&format!("{id}.json")), Handled::EndedBefore);
    assert!(pair.scene.starts(&marker(1)).is_empty());
    assert!(pair.scene.names("results").is_empty(), "nobody is answered");
    // The next request of the same recovery goes through.
    assert_eq!(pair.send(&relay, 1).0, Outcome::Sent);
    assert_eq!(pair.scene.starts(&marker(1)).len(), 1);
}

#[test]
fn a_second_request_for_one_reservation_is_unclear_and_starts_nothing() {
    let pair = Pair::new("second");
    let relay = pair.relay();
    assert_eq!(pair.send(&relay, 1).0, Outcome::Sent);
    assert_eq!(pair.send(&relay, 1).0, Outcome::Unanswered);
    assert_eq!(pair.scene.starts(&marker(1)).len(), 1);
    assert_eq!(pair.send(&relay, 2).0, Outcome::Sent, "another reservation");
}

/// The edition's own message: the relay looks at the reservation's marker itself, whatever the ground says of it.
#[test]
fn a_record_that_was_attempted_is_never_attempted_again() {
    let pair = Pair::new("record");
    let relay = pair.relay();
    let record = "ab".repeat(32);
    let mark = format!("[antigravity-auto-resume:{}]", &record[..16]);
    let claim = RecordClaim {
        record_id: record,
        claimed_at: CLAIMED,
    };
    let send = || {
        let id = nonce().unwrap();
        let one = Draft::new(DraftFacts {
            id: &id,
            conversation: CONVERSATION,
            text: &text(&mark),
            relay: Some(relay.identity()),
            home_key: Some(&pair.ground.home_key()),
            record_claim: Some(claim.clone()),
        });
        let watcher = Watcher::new(&pair.folders, &SystemClock);
        let waiting = watcher.publish(one.unwrap(), Some(true), 25.0).unwrap();
        pair.handle_all(&relay);
        waiting.finish()
    };
    assert_eq!(send(), Outcome::Sent);
    assert_eq!(send(), Outcome::Unanswered);
    // Consent that was taken back since is no proof that nothing was started: one was.
    pair.ground.consent.store(false, Ordering::SeqCst);
    assert_eq!(send(), Outcome::Unanswered);
    assert_eq!(pair.scene.starts(&mark).len(), 1);
}

/// The relay answers between the watcher's last look and its marker.
#[test]
fn an_answer_that_comes_while_the_request_is_withdrawn_is_read() {
    let pair = Pair::new("late");
    let relay = pair.relay();
    for (number, answers, wanted) in [(1, true, Outcome::Sent), (2, false, Outcome::Unanswered)] {
        let id = nonce().unwrap();
        let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(number));
        let own = relay.identity();
        let late = |step| {
            if step == Step::Published {
                fs::write(pair.scene.at("claims").join(&id), "").unwrap();
            }
            if step == Step::TakenBack && answers {
                // Its time is after the request's, or it is an answer to none.
                let row = serde_json::json!({"format": RESULT_FORMAT, "request_id": id, "outcome": "sent",
                        "relay_identity": [own.pid, own.started_at], "target_home_key": pair.ground.home_key(),
                        "finished_at": SystemClock.wall()});
                let name = format!("{id}.json");
                fs::write(pair.scene.at("results").join(name), row.to_string()).unwrap();
            }
        };
        let watcher = Watcher::new(&pair.folders, &SystemClock).telling(&late);
        let waiting = watcher.publish(one, Some(true), 0.2).unwrap();
        assert_eq!(waiting.finish(), wanted);
    }
}

/// Finding 8 of the review: a watcher of the published version has the request open for removal. Before the relay takes it,
/// it is left to that watcher; afterwards it is not read.
#[test]
fn a_file_somebody_is_removing_is_neither_taken_nor_read() {
    for taken in [false, true] {
        let pair = Pair::new("removing");
        let relay = pair.relay();
        let id = nonce().unwrap();
        let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
        let waiting = Watcher::new(&pair.folders, &SystemClock)
            .publish(one, Some(true), 5.0)
            .unwrap();
        let name = format!("{id}.json");
        let removing = Mutex::new(None);
        let remove = |folder: &str, file: &str| {
            let held = OpenOptions::new()
                .access_mode(DELETE)
                .custom_flags(DELETE_ON_CLOSE)
                .open(pair.scene.at(folder).join(file))
                .unwrap();
            *removing.lock().unwrap() = Some(held);
        };
        let at_taken = |step| {
            if taken && step == Step::Taken {
                let claims = pair.scene.names("claims");
                let file = claims.iter().find(|one| one.ends_with(".part")).unwrap();
                remove("claims", file);
            }
            if step == Step::Marked {
                // It closes while the relay still tries to read.
                let held = removing.lock().unwrap().take();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(300));
                    drop(held);
                });
            }
        };
        if !taken {
            remove("requests_bound", &name);
        }
        let wanted = if taken {
            Handled::Removed
        } else {
            Handled::NotTaken
        };
        assert_eq!(relay.telling(&at_taken).handle(&name), wanted);
        drop(removing);
        assert!(pair.scene.starts(&marker(1)).is_empty());
        assert!(!pair.scene.names("requests_bound").contains(&name));
        drop(waiting);
    }
}

/// A scanner holds the file without letting it be renamed, then lets it go; or reads it while it is taken.
#[test]
fn a_request_a_scanner_holds_is_taken_when_it_lets_go() {
    let pair = Pair::new("scanner");
    let relay = pair.relay();
    let id = nonce().unwrap();
    let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
    let waiting = Watcher::new(&pair.folders, &SystemClock)
        .publish(one, Some(true), 25.0)
        .unwrap();
    let name = format!("{id}.json");
    let file = pair.scene.at("requests_bound").join(&name);
    let holds = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&file)
        .unwrap();
    assert_eq!(relay.handle(&name), Handled::NotTaken);
    drop(holds);
    let reads = OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(&file)
        .unwrap();
    assert!(matches!(
        relay.handle(&name),
        Handled::Done {
            outcome: Outcome::Sent,
            ..
        }
    ));
    drop(reads);
    assert_eq!(waiting.finish(), Outcome::Sent);
    assert_eq!(pair.scene.starts(&marker(1)).len(), 1);
}

/// A long sleep does not invalidate a marker or a bound refusal.
#[test]
fn a_long_wait_keeps_the_proof() {
    let pair = Pair::new("put-back");
    let relay = pair.relay();
    for (steady, wanted) in [(1740, Outcome::Withdrawn), (432000, Outcome::Withdrawn)] {
        let clock = Moved::new(1);
        let one = draft(
            &pair.folders,
            &pair.ground.home_key(),
            &nonce().unwrap(),
            &marker(1),
        );
        let waiting = Watcher::new(&pair.folders, &clock)
            .publish(one, Some(true), 5.0)
            .unwrap();
        *clock.steady_by.lock().unwrap() = Duration::from_secs(steady);
        assert_eq!(
            waiting.finish(),
            wanted,
            "{steady} s, and the wall clock says none"
        );
    }
    // The same for an answer that nothing was started, and never for one that it was sent.
    for (number, idle, late, wanted) in [
        (
            2,
            false,
            0,
            Outcome::Refused(Refusal::ConversationUnavailable),
        ),
        (
            3,
            false,
            432000,
            Outcome::Refused(Refusal::ConversationUnavailable),
        ),
        (4, true, 1801, Outcome::Sent),
    ] {
        let clock = Moved::new(1);
        pair.ground.idle.store(idle, Ordering::SeqCst);
        let one = draft(
            &pair.folders,
            &pair.ground.home_key(),
            &nonce().unwrap(),
            &marker(number),
        );
        let waiting = Watcher::new(&pair.folders, &clock)
            .publish(one, Some(true), 5.0)
            .unwrap();
        pair.handle_all(&relay);
        *clock.steady_by.lock().unwrap() = Duration::from_secs(late);
        assert_eq!(waiting.finish(), wanted);
    }
    // Put back past the request's own time.
    let clock = Moved::new(1);
    let one = draft(
        &pair.folders,
        &pair.ground.home_key(),
        &nonce().unwrap(),
        &marker(5),
    );
    let waiting = Watcher::new(&pair.folders, &clock)
        .publish(one, Some(true), 0.2)
        .unwrap();
    *clock.wall_by.lock().unwrap() = -3600.0;
    assert_eq!(waiting.finish(), Outcome::Unanswered);
}

#[test]
fn without_consent_nothing_is_written() {
    let pair = Pair::new("no-consent");
    pair.relay();
    for word in [None, Some(false)] {
        let one = draft(
            &pair.folders,
            &pair.ground.home_key(),
            &nonce().unwrap(),
            &marker(1),
        );
        let end = Watcher::new(&pair.folders, &SystemClock)
            .publish(one, word, 5.0)
            .err();
        assert_eq!(end, Some(Outcome::Refused(Refusal::Consent)));
    }
    assert!(pair.scene.names("requests_bound").is_empty() && pair.scene.names("claims").is_empty());
}

#[test]
fn how_the_child_ended_is_told() {
    let mut pair = Pair::new("ends");
    for (number, code, in_order, wanted) in [
        (1, 7, true, "failed:7"),
        // An access violation, as the published relay spells it.
        (2, -1_073_741_819, true, "failed:3221225477"),
        (3, 0, false, "unanswered"),
    ] {
        pair.ground.child_code = code;
        pair.ground.in_order.store(in_order, Ordering::SeqCst);
        let relay = pair.relay();
        assert_eq!(pair.send(&relay, number).0.text(), wanted);
        assert_eq!(pair.scene.starts(&marker(number)).len(), 1);
    }
}

#[test]
fn a_child_that_does_not_end_is_ended_after_its_time() {
    let mut pair = Pair::new("hangs");
    pair.ground.child_wait_ms = 60_000;
    // Twenty seconds go by in five: time enough for the child to say that it was started, on a slow PC too.
    let clock = Moved::new(4);
    let relay = Relay::new(&pair.folders, &pair.ground, &clock, "0.1.4", &GO);
    assert!(relay.beat());
    let begun = SystemTime::now();
    assert_eq!(pair.send(&relay, 1).0, Outcome::Timeout);
    assert!(begun.elapsed().unwrap() < Duration::from_secs(50));
    assert_eq!(pair.scene.starts(&marker(1)).len(), 1);
}

#[test]
fn a_program_that_is_not_there_was_never_started() {
    use antigravity_io::relay::child::Launcher;
    let exe = |path: &str| Launcher::new(path.into(), Vec::new());
    assert!(exe("C:\\nowhere\\language_server.exe").is_some());
    for not in [
        "agentapi",
        "language_server.exe",
        "C:\\bin\\agentapi.bat",
        "C:\\bin\\agentapi",
    ] {
        assert!(exe(not).is_none(), "{not}");
    }
}
