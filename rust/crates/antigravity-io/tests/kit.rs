//! The kit over the whole adapter: a scene on disk, the relay's heartbeat in its file, the output of `agy` as bytes.
mod app;
mod tables;
mod world;
use antigravity_io::meter::{Gauge, Reading};
use antigravity_io::sender::receipt;
use app::*;
use app_antigravity::relay::document::{RESULT_FORMAT, Request};
use app_antigravity::relay::name::{HomeKind, home_key};
use app_antigravity::relay::{Outcome, Refusal};
use app_contract::error::{Answer, Reason};
use app_contract::evidence::{Look, QuotaKey, Scope};
use app_contract::ids::{Marker, PoolId, RecordId, Time};
use app_contract::kit::{World, run};
use app_contract::spec::{Edition, validate};
use app_contract::traits::{
    Act, Application, Cause, PrepareRequest, Prepared, Proof, Reader, Receipt, Sender, WireReply,
};
use serde_json::{Value, json};
use std::fs;

fn time(at: f64) -> Time {
    Time::new(at).unwrap()
}
fn quota(pool: &'static str) -> QuotaKey {
    QuotaKey {
        owner: Answer::of(None, "not_said"),
        pool: PoolId::lit(pool),
    }
}

// The kit expects a refusal to prove that no child ran. Only the routed drop
// keeps an older sidecar from taking the same request after cleanup.
fn advertise_bound_drop(app: &App) {
    let path = app.scene.at("heartbeat.json");
    let mut beat: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    beat["takes"] = json!(["requests_bound"]);
    fs::write(path, beat.to_string()).unwrap();
}

#[test]
fn the_adapter_passes_the_kit_over_files() {
    assert_eq!(validate(&tables::SPEC), []);
    let app = App::new("kit");
    advertise_bound_drop(&app);
    let talks: Vec<Talk> = (1..=9).map(Talk::stopped).collect();
    for talk in &talks {
        app.write(talk);
    }
    // 3: a line after the stop that cannot be read.
    app.append(&talks[2].id, b"{\"step_index\": 4, \"type\": \"USER_IN");
    // 4: the newer message stands in the write-ahead log alone, and neither transcript nor list shows it.
    let mut later = talks[3].clone();
    later.turn(EVENING + 60.0, "Again.", None);
    let writer = app.steps(&later.id);
    app.put_steps(&writer, &later.steps[4..]);
    // 5: a state this version does not know. 6: a row that lost one.
    let mut odd = talks[4].clone();
    odd.over = json!({"status": "CASCADE_RUN_STATUS_PONDERING"});
    app.put_summary(&app.summaries(), &odd);
    odd = talks[5].clone();
    odd.over = json!({"killed": null});
    app.put_summary(&app.summaries(), &odd);
    // 7: a person went on. 8: the app did.
    let mut over = talks[6].clone();
    over.turn(EVENING + 60.0, "Again.", None);
    app.put_steps(&app.steps(&over.id), &over.steps[4..]);
    app.put_lines(&over, &over.steps[4..]);
    app.put_summary(&app.summaries(), &over);
    let mut native = talks[7].clone();
    native.push(15, EVENING + 60.0, "Here.", None);
    app.put_steps(&app.steps(&native.id), &native.steps[4..]);
    app.put_lines(&native, &native.steps[4..]);
    // 9: damaged.
    fs::write(app.database(&talks[8].id), vec![7u8; 9000]).unwrap();
    let request = |at: usize| talks[at - 1].request(NOW);

    let desktop = app.desktop();
    let output = json!({"command": {"data": {"groups": [{"buckets": [{"id": "gemini-5h", "window": "5h",
        "remaining_fraction": 0.5, "reset_time": "2027-01-01T00:00:00Z"}]}]}}});
    let reading = Reading::from_output(output.to_string().as_bytes(), time(NOW));
    let gauge = Gauge::new(&desktop, Some(reading));
    let answers = tables::answers();
    let spec = tables::timed_spec();
    let world = World {
        spec: &spec,
        edition: Edition::Standard,
        application: Application {
            reader: Some(&desktop),
            sender: Some(&tables::Fixed(&desktop)),
            meter: Some(&gauge),
            ..Application::default()
        },
        scope: scope(),
        nowhere: Scope {
            surface: scope().surface,
            root: tables::SPEC.identities.root(&"0".repeat(64)).unwrap(),
        },
        since: time(0.0),
        now: time(NOW),
        stopped: vec![request(1), request(2)],
        gaps: vec![request(3), request(4)],
        unclear: vec![request(5), request(6)],
        over: vec![request(7), request(8)],
        unreadable: vec![talks[8].conversation()],
        quotas: vec![quota("gemini")],
        // The output has no window of that pool.
        unread_quotas: vec![quota("claude_gpt")],
        replies: tables::replies(&answers),
    };
    let faults: Vec<String> = run(&world).iter().map(ToString::to_string).collect();
    assert_eq!(faults, Vec::<String>::new());
    drop(writer);
}

fn prepared(app: &App, talk: &Talk, own: bool) -> Prepared {
    let desktop = app.desktop();
    let check = desktop.check(&[talk.request(NOW)]).remove(0).unwrap();
    let seen = desktop.scan(&scope(), time(0.0)).unwrap().items;
    let stop = seen.into_iter().find_map(|seen| match seen.look {
        Look::Failure(failure) => Some(failure.occurrence),
        _ => None,
    });
    let (stop, record) = (stop.unwrap(), RecordId::read(&"a".repeat(64)).unwrap());
    let proof = Proof::Marker(Marker::read(P, MARK).unwrap());
    let cause = if own {
        Cause::Own(&record)
    } else {
        Cause::Stop(&stop)
    };
    let request = PrepareRequest {
        check: &check,
        cause,
        route: &tables::timed_spec().routes[0],
        proof: &proof,
        reserved_at: time(NOW),
        not_before: time(NOW),
        now: time(NOW),
    };
    desktop.prepare(&request).unwrap()
}

/// What goes into the file is a request the part itself reads, of the relay that beats, and only its own answer counts.
#[test]
fn a_prepared_request_and_its_answer_are_the_relays_own() {
    let app = App::new("prepared");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let desktop = app.desktop();
    let mut names = std::collections::BTreeSet::new();
    for routed in [false, true] {
        let folder = if routed { "requests_bound" } else { "requests" };
        if routed {
            advertise_bound_drop(&app);
        }
        for own in [false, true] {
            let prepared = prepared(&app, &talk, own);
            assert!(desktop.conditional(&prepared), "the relay looks again");
            let Act::Publish(publish) = prepared.act() else {
                panic!()
            };
            let id = prepared.request().unwrap().as_str().to_owned();
            assert!(names.insert(id.clone()));
            assert_eq!(publish.claim.make, format!("claims\\{id}"));
            assert!(publish.claim.body.is_empty());
            assert_eq!(publish.file, format!("{folder}\\{id}.json"));
            let words = format!("say \"yes\"\n\\ 계속\n\n{MARK}");
            let raw = tables::filled(&publish.body, &words);
            let request = Request::read(Some(raw.as_bytes()), &id, NOW).expect("a request");
            assert_eq!(
                (request.text(), request.conversation()),
                (words.as_str(), talk.id.as_str())
            );
            assert_eq!(request.record_claim().is_some(), own);
            let folders = app.scene.folders();
            let watcher = antigravity_io::relay::watcher::Watcher::new(&folders, &app.clock);
            let changed = raw.replace(talk.id.as_str(), app::id(2).as_str());
            assert!(
                watcher
                    .publish_prepared(&prepared, changed.as_bytes(), Some(true), 0.0)
                    .is_err()
            );
            let wait = watcher
                .publish_prepared(&prepared, raw.as_bytes(), Some(true), 0.0)
                .unwrap();
            assert_eq!(wait.request(), &request);
            assert!(app.scene.at(&publish.file).is_file());
            assert_eq!(
                wait.finish(),
                if routed {
                    Outcome::Withdrawn
                } else {
                    Outcome::Unanswered
                }
            );
            assert!(app.scene.at(&publish.claim.make).is_file());
            assert!(!app.scene.at(&publish.file).exists());
            assert_eq!(
                watcher
                    .publish_prepared(&prepared, raw.as_bytes(), Some(true), 0.0)
                    .err(),
                Some(Outcome::Unanswered)
            );
            assert!(!app.scene.at(&publish.file).exists());
            assert_eq!((request.relay().pid, request.expires_at()), (7, NOW + 30.0));
            let row: Value = serde_json::from_str(&raw).unwrap();
            let lower = app.home().display().to_string().to_lowercase();
            assert_eq!(row["target_home_key"], home_key(HomeKind::Relay, &lower));
            let answer_at = |id: &str, outcome: &str, pid: u64, at: f64| {
                let raw = json!({"format": RESULT_FORMAT, "request_id": id, "outcome": outcome,
                "relay_identity": [pid, request.relay().started_at],
                "target_home_key": row["target_home_key"], "finished_at": at})
                .to_string();
                desktop.receipt(
                    &prepared,
                    &WireReply {
                        bytes: raw.as_bytes(),
                        exit: None,
                    },
                )
            };
            let answer = |id: &str, outcome: &str, pid: u64| answer_at(id, outcome, pid, NOW);
            assert!(answer(&id, "sent", 7).holds(|one| *one == Receipt::Accepted(None)));
            // A relay in Python is believed at once, and not once the claim that keeps it from a second copy may be gone.
            for word in ["expired", "refused:launch"] {
                for (at, known) in [(NOW, true), (NOW + 1799.0, true), (NOW + 1800.0, routed)] {
                    let end = answer_at(&id, word, 7, at);
                    if known {
                        assert!(
                            end.holds(|one| matches!(one, Receipt::Refused { .. })),
                            "{at}"
                        );
                    } else {
                        assert!(end.why_unknown().is_some(), "{at}");
                    }
                }
            }
            assert!(answer(&id, "timeout", 7).why_unknown().is_some());
            // Another run's, and another request's.
            assert!(answer(&id, "sent", 8).why_unknown().is_some());
            assert!(answer(&"0".repeat(32), "sent", 7).why_unknown().is_some());
        }
    }
    // Without a relay that beats nothing is prepared.
    app.beat(NOW - 60.0);
    let check = desktop.check(&[talk.request(NOW)]).remove(0).unwrap();
    let record = RecordId::read(&"a".repeat(64)).unwrap();
    let request = PrepareRequest {
        check: &check,
        cause: Cause::Own(&record),
        route: &tables::timed_spec().routes[0],
        proof: &Proof::Marker(Marker::read(P, MARK).unwrap()),
        reserved_at: time(NOW),
        not_before: time(NOW),
        now: time(NOW),
    };
    assert_eq!(
        desktop.prepare(&request).unwrap_err().reason,
        Reason::new("no_relay")
    );
}

#[test]
fn no_unclear_end_of_a_request_becomes_a_refusal() {
    for end in [Outcome::Timeout, Outcome::Unanswered, Outcome::Failed(1)] {
        assert!(receipt(end).why_unknown().is_some());
    }
    assert!(receipt(Outcome::Sent).holds(|one| *one == Receipt::Accepted(None)));
    for why in Refusal::ALL {
        assert!(receipt(Outcome::Refused(why)).holds(|one| matches!(one,
            Receipt::Refused { reason, lasting } if reason.as_str() == why.as_str() && *lasting == why.incurable())));
    }
}

#[test]
fn a_named_request_needs_owner_evidence_and_a_capable_relay() {
    named_request(21, &[None, Some(GEMINI)], GEMINI, CLAUDE);
}
#[test]
fn a_named_request_leaves_the_model_that_stopped() {
    // The first turn stopped; and an answer of the other quota's model stands before the stop.
    named_request(22, &[Some(CLAUDE)], CLAUDE, GEMINI);
    named_request(23, &[None, Some(CLAUDE)], CLAUDE, GEMINI);
}
#[test]
fn a_named_request_can_leave_an_orchestrator() {
    const ALIAS: &str = "gemini-pro-orchestrator";
    named_request(24, &[None, Some(ALIAS)], ALIAS, CLAUDE);
}

/// `turns` in their order, the last one stopped at the limit of the model it names.
fn named_request(number: u32, turns: &[Option<&'static str>], left: &str, chosen: &str) {
    use app_contract::error::{Answer::Known, Found};
    use app_contract::evidence::{Live, PaidUse, Remaining, Usage, Window};
    use app_contract::ids::{Form, WindowId};
    use app_contract::model::{Choice, Look as ModelLook, Return, Selected, Target, When};
    let pool = |model: &str| {
        PoolId::lit(if model.starts_with("gemini-") {
            "gemini"
        } else {
            "claude_gpt"
        })
    };
    let app = App::new("chosen");
    let first = EVENING - 900.0 * (turns.len() - 1) as f64;
    let turns: Vec<_> = (turns.iter().enumerate())
        .map(|(at, model)| {
            let limit = model.map(|model| Error::Limit(model, EVENING + 3600.0));
            (first + 900.0 * at as f64, limit)
        })
        .collect();
    let talk = Talk::new(number, &turns);
    app.write(&talk);
    let desktop = app.desktop();
    let mut check = desktop.check(&[talk.request(NOW)]).remove(0).unwrap();
    let stop = desktop
        .scan(&scope(), time(0.))
        .unwrap()
        .items
        .into_iter()
        .find_map(|s| match s.look {
            Look::Failure(f) => Some(f.occurrence),
            _ => None,
        })
        .unwrap();
    // Synthetic proof for the positive branch. The files cannot supply an account.
    let mut ids = *tables::SPEC.identities;
    ids.account = Some(Form::Hex(2));
    let owner = ids.account(&["aa"]).unwrap();
    let choice = Choice {
        conversation: talk.conversation(),
        stop: check.stop.clone(),
        account: owner.clone(),
        original: left.to_owned(),
        from: pool(left),
        target: Target::Named {
            id: chosen.to_owned(),
            pool: pool(chosen),
            minimum: 15,
        },
        when: When::Limit,
        after: Return::Stay,
    };
    let windows = [WindowId::lit("5h"), WindowId::lit("weekly")];
    let usage = Usage {
        quota: QuotaKey {
            owner: Known(owner.clone()),
            pool: pool(chosen),
        },
        live: Known(Live {
            read_at: time(NOW),
            blocked: Known(None),
            windows: windows
                .iter()
                .map(|id| Window {
                    used_percent: Answer::of(None, "no_percentage"),
                    length: Answer::of(None, "no_duration"),
                    id: Known(id.clone()),
                    remaining: Known(Remaining::Share(0.5)),
                    reset: Answer::of(None, "none"),
                })
                .collect(),
        }),
        last_stop: Found::whole(vec![]),
        paid: Known(PaidUse::Excluded),
    };
    let look = ModelLook {
        choice: &choice,
        armed: Known(true),
        matches_stop: Known(true),
        current: Known(left),
        supported: Known(true),
        listed_at: Known(time(NOW)),
        usage: &usage,
        windows: &windows,
        stopped_at: time(EVENING + 2.),
        now: time(NOW),
    };
    let selected = Selected::new(&look).unwrap();
    let proof = Proof::Marker(Marker::read(P, MARK).unwrap());
    let spec = tables::timed_spec();
    let prepare = |check: &app_contract::evidence::Check| {
        desktop.prepare_model(
            &PrepareRequest {
                check,
                cause: Cause::Stop(&stop),
                route: &spec.routes[0],
                proof: &proof,
                reserved_at: time(NOW),
                not_before: time(NOW),
                now: time(NOW),
            },
            &selected,
        )
    };
    assert!(prepare(&check).is_err());
    check.account = Known(owner);
    assert!(prepare(&check).is_err());
    let beat = app.scene.at("heartbeat.json");
    let mut raw: Value = serde_json::from_slice(&fs::read(&beat).unwrap()).unwrap();
    raw["takes"] = json!(["model"]);
    fs::write(beat, raw.to_string()).unwrap();
    let prepared = prepare(&check).unwrap();
    let Act::Publish(publish) = prepared.act() else {
        panic!()
    };
    let line = tables::filled(&publish.body, MARK);
    let request = Request::read(
        Some(line.as_bytes()),
        prepared.request().unwrap().as_str(),
        NOW,
    )
    .unwrap();
    assert_eq!(request.model(), Some(chosen));
    assert!(selected.recheck(&look));
}
