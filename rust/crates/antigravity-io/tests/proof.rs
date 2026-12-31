mod app;
mod world;
use app::*;
use app_contract::error::Coverage;
use app_contract::evidence::{Copies, FirstMessage, TurnOutcome};
use app_contract::ids::Marker;
use app_contract::traits::{HistoryRequest, Proof, Reader};

#[test]
fn ordered_turns_and_global_copies() {
    let app = App::new("proof");
    let mut talk = Talk::stopped(1);
    let after = anchor(&talk.id, talk.stop());
    talk.turn(EVENING + 60.0, "hello", None);
    talk.turn(EVENING + 90.0, &MARK.repeat(2), None);
    app.write(&talk);
    let desktop = app.desktop();
    let proof = Proof::Marker(Marker::read(P, MARK).unwrap());
    let counts = || desktop.proof_counts(&talk.conversation(), &proof).unwrap();
    let history = |proof| {
        desktop
            .history(&HistoryRequest {
                proof,
                conversation: talk.conversation(),
                after: after.clone(),
                outcome_of: None,
            })
            .unwrap()
    };
    let seen = counts();
    assert!(seen.raw_history.holds(|v| *v == 1));
    assert!(seen.copies.holds(|v| *v == Copies::Multiple));
    assert!(seen.raw_pending.holds(|n| *n == 0));
    let instance = desktop.discover().unwrap().items.remove(0);
    assert!(instance.companion.why_unknown().is_some());
    // The relay stands for the app that runs it.
    assert!((instance.process).holds(|one| one.is_some_and(|one| one.pid() == 7)));
    let beat = app.scene.at("heartbeat.json");
    let kept = std::fs::read(&beat).unwrap();
    std::fs::remove_file(&beat).unwrap();
    let instance = desktop.discover().unwrap().items.remove(0);
    assert!(instance.process.why_unknown().is_some());
    std::fs::write(&beat, kept).unwrap();
    let key = antigravity_io::home::key(app_antigravity::relay::name::HomeKind::Relay, &app.home())
        .unwrap();
    let id = "a".repeat(32);
    let path = app.scene.at("requests_bound").join(format!("{id}.json"));
    let doc = serde_json::json!({
        "format": app_antigravity::relay::document::REQUEST_FORMAT, "request_id": id,
        "conversation_id": talk.id.as_str(), "text": format!("go {MARK}"),
        "target_home_key": key, "relay_identity": [7, EVENING],
        "created_at": NOW, "expires_at": NOW + 1.0,
    });
    std::fs::write(&path, doc.to_string()).unwrap();
    let ours = counts();
    assert!(ours.raw_pending.holds(|n| *n == 1));
    assert_eq!(
        ours.foreign_pending.why_unknown().map(|r| r.as_str()),
        Some("app_queue_unread")
    );
    let other =
        Proof::Marker(Marker::read(P, "[antigravity-auto-resume:ffffffffffffffff]").unwrap());
    let foreign = desktop.proof_counts(&talk.conversation(), &other).unwrap();
    assert!(foreign.foreign_pending.holds(|n| *n == 1));
    std::fs::write(&path, "{").unwrap();
    assert!(counts().raw_pending.why_unknown().is_some());
    assert!(counts().foreign_pending.why_unknown().is_some());
    let turns = history(Some(proof.clone())).later.needed().unwrap();
    assert_eq!(turns.coverage, Coverage::Whole);
    assert_eq!(turns.items.len(), 2);
    assert!(turns.items[0].first.holds(|v| *v == FirstMessage::Other));
    let second = &turns.items[1];
    assert!(second.position.holds(|v| v.index.get() == 6));
    assert!(
        second
            .turn
            .holds(|v| v.as_str() == event(&talk.id, 6).as_str())
    );
    assert!(second.outcome.holds(|v| *v == TurnOutcome::Completed));
    assert!(second.first.holds(|v| *v == FirstMessage::MatchesProof));
    let plain = history(None);
    assert_eq!(plain.messages.items[1].markers.len(), 2);
    assert!(
        plain
            .later
            .holds(|v| v.items[1].first.why_unknown().is_some())
    );
    app.append(&talk.id, b"{");
    assert!(history(Some(proof.clone())).later.why_unknown().is_some());
    assert!(counts().copies.why_unknown().is_some());
    assert!(counts().raw_history.why_unknown().is_some());
}

#[test]
fn a_turn_before_its_first_line_is_not_absent() {
    let app = App::new("turn-gap");
    let mut talk = Talk::stopped(2);
    app.write(&talk);
    let after = anchor(&talk.id, talk.stop());
    talk.push(14, EVENING + 60.0, MARK, None);
    app.put_steps(&app.steps(&talk.id), &talk.steps[4..]);
    let result = app
        .desktop()
        .history(&HistoryRequest {
            proof: Some(Proof::Marker(Marker::read(P, MARK).unwrap())),
            conversation: talk.conversation(),
            after,
            outcome_of: None,
        })
        .unwrap();
    let turns = result.later.needed().unwrap();
    assert_ne!(turns.coverage, Coverage::Whole);
    assert_eq!(turns.items.len(), 1);
    assert!(turns.items[0].first.why_unknown().is_some());
    assert!(turns.items[0].outcome.why_unknown().is_some());
}

#[test]
fn a_file_no_relay_takes_hides_no_count() {
    let app = App::new("pending");
    let talk = Talk::stopped(3);
    app.write(&talk);
    let desktop = app.desktop();
    let proof = Proof::Marker(Marker::read(P, MARK).unwrap());
    let pending = || {
        let counts = desktop.proof_counts(&talk.conversation(), &proof).unwrap();
        counts.raw_pending.needed().ok()
    };
    let key = antigravity_io::home::key(app_antigravity::relay::name::HomeKind::Relay, &app.home())
        .unwrap();
    let put = |folder: &str, id: &str, made: f64, ends: f64| {
        let doc = serde_json::json!({
            "format": app_antigravity::relay::document::REQUEST_FORMAT, "request_id": id,
            "conversation_id": talk.id.as_str(), "text": format!("go {MARK}"),
            "target_home_key": key, "relay_identity": [7, EVENING],
            "created_at": made, "expires_at": ends,
        });
        let path = app.scene.at(folder).join(format!("{id}.json"));
        std::fs::write(&path, doc.to_string()).unwrap();
        path
    };
    for folder in ["requests", "requests_bound"] {
        for name in ["tmpab12_d34.part", "desktop.ini", "notes.json"] {
            std::fs::write(app.scene.at(folder).join(name), "{").unwrap();
        }
        std::fs::create_dir(app.scene.at(folder).join("old")).unwrap();
    }
    assert_eq!(pending(), Some(0));
    put("requests", &"b".repeat(32), NOW - 20.0, NOW - 5.0);
    assert_eq!(pending(), Some(0), "it has run out");
    put("requests_bound", &"c".repeat(32), NOW, NOW + 5.0);
    assert_eq!(pending(), Some(1));
    // A request from later than now has no age, and one that cannot be read may be anybody's.
    let doubtful = put("requests", &"d".repeat(32), NOW + 60.0, NOW + 65.0);
    assert_eq!(pending(), None);
    std::fs::write(&doubtful, "{").unwrap();
    assert_eq!(pending(), None);
    std::fs::remove_file(&doubtful).unwrap();
    std::fs::create_dir(&doubtful).unwrap();
    assert_eq!(pending(), None);
}
