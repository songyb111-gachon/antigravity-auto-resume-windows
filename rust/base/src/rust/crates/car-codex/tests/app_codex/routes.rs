use super::*;

fn timed(route: RouteSpec) -> RouteSpec {
    RouteSpec {
        look_age: Some(Duration::from_secs(5)),
        ..route
    }
}

#[test]
fn kit_on_the_files() {
    let (disk, s) = Disk::new("kit");
    for n in 1..=6 {
        disk.stopped(n, "usageLimitExceeded");
    }
    disk.later(5, "completed");
    fs::write(disk.path(6), b"broken").unwrap();
    let wal = disk.db(HISTORY);
    wal.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    wal.execute(
        "UPDATE thread_history_projection_state SET next_rollout_byte_offset=1 WHERE thread_id=?",
        [id(3)],
    )
    .unwrap();
    assert!(disk.0.join(format!("{HISTORY}-wal")).is_file());
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let spec = spec::Spec {
        routes: Box::leak(Box::new([timed(CLI), timed(ADD)])),
        ..SPEC
    };
    assert!(spec::validate(&SPEC).is_empty());
    assert!(spec::validate(&spec).is_empty());
    let queue = id(91);
    let cli = format!("Queued message {queue} for thread {}.\r\n", id(1));
    let rpc = format!(r#"{{"id":2,"result":{{"queuedSubmissionId":"{queue}"}}}}"#);
    let mut answers = Vec::new();
    for (route, body, exit) in [
        (CLI.id, cli.as_bytes(), Some(0)),
        (ADD.id, rpc.as_bytes(), None),
    ] {
        let receipt = Receipt::Accepted(SPEC.identities.receipt(&queue));
        answers.push(kit::KnownReply {
            route: route.clone(),
            reply: WireReply { bytes: body, exit },
            receipt: Some(receipt),
        });
        answers.push(kit::KnownReply {
            route,
            reply: WireReply { bytes: b"{}", exit },
            receipt: None,
        });
    }
    let key = QuotaKey {
        pool: POOL,
        owner: unknown(),
    };
    let scope = app.scope().clone();
    let world = kit::World {
        spec: &spec,
        edition: Edition::Standard,
        application: app.application(),
        nowhere: Scope {
            surface: DESKTOP,
            root: SPEC.identities.root(&"a".repeat(64)).unwrap(),
        },
        scope,
        since: at(DONE - 1000),
        now: now(),
        stopped: vec![q(&app, 1), q(&app, 2)],
        gaps: vec![q(&app, 3)],
        unclear: vec![q(&app, 4)],
        over: vec![q(&app, 5)],
        unreadable: vec![q(&app, 6).conversation],
        quotas: vec![key.clone()],
        unread_quotas: vec![QuotaKey {
            pool: PoolId::lit("other"),
            ..key
        }],
        replies: answers,
    };
    let faults = kit::run(&world);
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn both_receipt_classifiers_and_no_unmeasured_act() {
    let (disk, s) = Disk::new("receipts");
    disk.stopped(1, "serverOverloaded");
    let mut replies = Replies;
    let app = bind(&s, &mut replies);
    let check = check(&app, &q(&app, 1)).unwrap();
    let Look::Failure(f) = app
        .scan(app.scope(), at(DONE))
        .unwrap()
        .items
        .pop()
        .unwrap()
        .look
    else {
        panic!()
    };
    let proof = Proof::Marker(Marker::read(PRODUCT, MARK).unwrap());
    for route in [CLI, ADD] {
        let req = PrepareRequest {
            check: &check,
            cause: Cause::Stop(&f.occurrence),
            route: &route,
            proof: &proof,
            reserved_at: now(),
            not_before: now(),
            now: now(),
        };
        assert_eq!(
            app.prepare(&req).unwrap_err().reason.as_str(),
            "look_age_not_measured"
        );
        let measured = timed(route.clone());
        let req = PrepareRequest {
            route: &measured,
            ..req
        };
        let ready = app.prepare(&req).unwrap();
        let queued = id(91);
        match ready.act() {
            Act::Start(start) => {
                assert_eq!(
                    start.arguments.last().unwrap(),
                    &[Piece::Fixed("--message=".into()), Piece::Words]
                );
                for (thread, code) in [(id(1), 0), (id(1), 1), (id(2), 0)] {
                    let line = format!("Queued message {queued} for thread {thread}.");
                    let old = transport::plans::cli_receipt(&id(1), i64::from(code), &line);
                    let answer = app.receipt(
                        &ready,
                        &WireReply {
                            bytes: line.as_bytes(),
                            exit: Some(code),
                        },
                    );
                    assert_eq!(
                        answer.holds(|r| matches!(r, Receipt::Accepted(_))),
                        word(&old, "outcome") == Some("accepted")
                    );
                }
            }
            Act::Write(write) => {
                let body: String = write
                    .body
                    .pieces
                    .iter()
                    .map(|p| match p {
                        Piece::Fixed(s) => s.as_str(),
                        Piece::Words => "words",
                        _ => panic!(),
                    })
                    .collect();
                let Ok(msg) = json(&body).into_object() else {
                    panic!()
                };
                assert_eq!(
                    word(&msg, "method"),
                    crate::appserver::ROUTE_METHODS.first().copied()
                );
                for result in [
                    format!(r#"{{"queuedSubmissionId":"{queued}"}}"#),
                    format!(r#"{{"item":{{"id":"{queued}"}}}}"#),
                    format!(r#"{{"id":"{queued}","_oversize":true}}"#),
                    "{}".to_owned(),
                ] {
                    let old =
                        transport::add_receipt(crate::appserver::AddAnswer::Result(json(&result)));
                    let line = format!(r#"{{"id":2,"result":{result}}}"#);
                    let answer = app.receipt(
                        &ready,
                        &WireReply {
                            bytes: line.as_bytes(),
                            exit: None,
                        },
                    );
                    assert_eq!(
                        answer.holds(|r| matches!(r, Receipt::Accepted(_))),
                        word(&old, "outcome") == Some("accepted")
                    );
                }
                // -32600 can come after a possible write, so it is no proof of a refusal.
                for (seq, code, refused) in [
                    (2, -32600, false),
                    (2, -32601, true),
                    (2, -32602, true),
                    (2, -32000, false),
                    (3, -32600, false),
                ] {
                    let line = format!(r#"{{"id":{seq},"error":{{"code":{code}}}}}"#);
                    let answer = app.receipt(
                        &ready,
                        &WireReply {
                            bytes: line.as_bytes(),
                            exit: None,
                        },
                    );
                    assert_eq!(
                        answer.holds(|r| matches!(r, Receipt::Refused { .. })),
                        refused
                    );
                }
            }
            _ => panic!(),
        }
        app.drop_prepared(ready);
        assert!(app.slot.borrow().open.is_none());
    }
}

#[test]
fn windows_spending_and_the_meter_clock() {
    let high = json(
        r#"{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":9007199254740993,"windowDurationMins":9223372036854775807}}}}"#,
    );
    let live = usage_reply(&high, now()).unwrap().live.needed().unwrap();
    assert!(live.windows[0].used_percent.why_unknown().is_some());
    assert!(live.windows[0].length.why_unknown().is_some());
    let original = json(
        r#"{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":100,"windowDurationMins":300,"resetsAt":1788631600},"secondary":null}},"account":"someone"}"#,
    );
    let reading = usage_reply(&original, now()).unwrap();
    assert!(!format!("{reading:?}").contains("someone"));
    assert_eq!(
        yes(&parse_usage(&original).unwrap(), "available"),
        Some(false)
    );
    assert!(reading.live.needed().unwrap().some_left().holds(|v| !*v));
    let other = json(
        r#"{"rateLimitsByLimitId":{"unrecognized":{"primary":{"usedPercent":100}},"premium":{"secondary":{"usedPercent":25}}}}"#,
    );
    let live = usage_reply(&other, now()).unwrap().live.needed().unwrap();
    assert!(live.some_left().holds(|v| !*v));
    assert!(live.windows.iter().any(|w| w.id.why_unknown().is_some()));
    assert!(
        live.windows
            .iter()
            .any(|w| w.id.holds(|id| id.as_str() == "premium:secondary")
                && w.remaining.holds(|r| *r == Remaining::Share(0.75)))
    );

    for body in [
        r#"{"primary":{"usedPercent":0},"secondary":{"usedPercent":30}}"#,
        r#"{"primary":{"usedPercent":103,"windowDurationMins":300,"resetsAt":1788632000},"secondary":{"usedPercent":100,"resetsAt":1788634000}}"#,
        r#"{"primary":{"usedPercent":5},"secondary":null,"spendControlReached":true}"#,
        r#"{"primary":{"usedPercent":30},"rateLimitReachedType":"rate_limit_reached"}"#,
        r#"{"primary":{"usedPercent":false}}"#,
        r#"{"primary":null,"secondary":null}"#,
        r#"{"primary":{"usedPercent":-1}}"#,
        r#"{"primary":{"usedPercent":1,"resetsAt":42}}"#,
        r#"{"rateLimitReachedType":"workspace_member_credits_depleted"}"#,
        "{}",
    ] {
        let reply = json(&format!(r#"{{"rateLimitsByLimitId":{{"codex":{body}}}}}"#));
        let old = parse_usage(&reply).unwrap();
        let new = usage_reply(&reply, now()).unwrap();
        let left = new.live.as_ref().and_then(Live::some_left);
        assert_eq!(
            match left {
                Answer::Known(v) => Some(v),
                _ => None,
            },
            yes(&old, "available"),
            "{body}"
        );
        if let Answer::Known(live) = new.live {
            assert_eq!(live.read_at, now());
            let Some(Value::Array(windows)) = old.get("windows") else {
                panic!()
            };
            assert_eq!(live.windows.len(), windows.len());
            for (converted, value) in live.windows.iter().zip(windows) {
                let Value::Object(row) = value else { panic!() };
                assert!(
                    converted
                        .id
                        .holds(|w| w.as_str() == format!("codex:{}", word(row, "window").unwrap()))
                );
                assert_eq!(
                    converted.remaining.holds(|v| v.some()),
                    number(row, "used_percent").unwrap() < 100.0
                );
                assert!(
                    converted
                        .used_percent
                        .holds(|n| Some(*n) == number(row, "used_percent"))
                );
                if let Some(n) = int(row, "window_minutes") {
                    assert!(converted.length.holds(|v| v.as_secs() == (n as u64) * 60));
                } else {
                    assert!(converted.length.why_unknown().is_some());
                }
                if let Some(t) = time(row, "reset_at") {
                    assert!(converted.reset.holds(|r| *r == Reset::At(t)))
                }
            }
        }
    }
}
