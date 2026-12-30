//! Integration tests for items 1-6 and 8 in `antigravity-io`: project keys, task fingerprints,
//! failure progress, turn `ended_at`, `ActivityReader`, `is_counted_elsewhere`, and `message_claim_binding`.
mod app;
mod world;

use antigravity_io::data::Home;
use antigravity_io::reader::Desktop;
use app::*;
use app_antigravity::relay::document::REQUEST_FORMAT;
use app_antigravity::task::{
    HEAD_NONE, HEAD_UNREADABLE, head_digest, project_key, task_fingerprint,
};
use app_contract::evidence::{Look, Ownership, TurnOutcome};
use app_contract::ids::{Time, TurnId};
use app_contract::traits::{ActivityReader, ActivityRequest, HistoryRequest, Reader};
use serde_json::json;
use std::fs;
use std::os::windows::process::CommandExt;

fn time(at: f64) -> Time {
    Time::new(at).unwrap()
}

#[test]
fn listing_populates_project_key() {
    let app = App::new("project-key");
    app.summaries()
        .execute_batch("ALTER TABLE conversation_summaries ADD COLUMN project_id TEXT")
        .unwrap();

    // 1: workspace_uris only
    let t1 = Talk::stopped(1);
    app.write(&t1);
    // 2: explicit project_id overrides workspace_uris
    let mut t2 = Talk::stopped(2);
    t2.over = json!({"project_id": "  proj-alpha  "});
    app.write(&t2);
    // 3: neither project_id nor workspace_uris
    let mut t3 = Talk::stopped(3);
    t3.over = json!({"workspace_uris": null});
    app.write(&t3);

    let listed = app.desktop().list(&scope()).unwrap();
    let key_of = |n: u32| {
        listed
            .items
            .iter()
            .find(|item| *item.conversation.id() == id(n))
            .unwrap()
            .project
            .as_ref()
            .map(|k| k.as_str().to_owned())
    };
    assert_eq!(key_of(1), project_key(None, Some(r"d:\work\sample")));
    assert_eq!(
        key_of(2),
        project_key(Some("  proj-alpha  "), Some(r"d:\work\sample"))
    );
    assert_eq!(key_of(3), None);
}

#[test]
fn check_task_print_reads_git_head_and_worktree_gitdir() {
    let app = App::new("task-print");
    let root = &app.scene.root;

    // 1: normal repo with .git/HEAD
    let repo = root.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    let head_bytes = b"ref: refs/heads/main\n";
    fs::write(repo.join(".git/HEAD"), head_bytes).unwrap();
    let mut t1 = Talk::stopped(1);
    t1.over = json!({"workspace_uris": repo.to_str().unwrap()});
    app.write(&t1);
    let c1 = app.desktop().check(&[t1.request(NOW)]).remove(0).unwrap();
    let expected1 = task_fingerprint(Some(GEMINI), &head_digest(Some(head_bytes)));
    assert!(c1.task.print.as_ref().holds(|p| p.as_str() == expected1));

    // Changing .git/HEAD changes the task print.
    let new_head = b"ref: refs/heads/feature\n";
    fs::write(repo.join(".git/HEAD"), new_head).unwrap();
    let c1_after = app.desktop().check(&[t1.request(NOW)]).remove(0).unwrap();
    let expected1_after = task_fingerprint(Some(GEMINI), &head_digest(Some(new_head)));
    assert!(
        c1_after
            .task
            .print
            .as_ref()
            .holds(|p| p.as_str() == expected1_after)
    );
    assert_ne!(expected1, expected1_after);

    // 2: git worktree whose .git file uses relative gitdir:
    let wt = root.join("wt");
    let wt_git = repo.join(".git/worktrees/wt");
    fs::create_dir_all(&wt).unwrap();
    fs::create_dir_all(&wt_git).unwrap();
    fs::write(wt.join(".git"), "gitdir: ../repo/.git/worktrees/wt\n").unwrap();
    let wt_head = b"0123456789abcdef0123456789abcdef01234567\n";
    fs::write(wt_git.join("HEAD"), wt_head).unwrap();
    let mut t2 = Talk::stopped(2);
    t2.over = json!({"workspace_uris": wt.to_str().unwrap()});
    app.write(&t2);
    let c2 = app.desktop().check(&[t2.request(NOW)]).remove(0).unwrap();
    let expected2 = task_fingerprint(Some(GEMINI), &head_digest(Some(wt_head)));
    assert!(c2.task.print.as_ref().holds(|p| p.as_str() == expected2));

    // 3: plain directory without .git -> HEAD_NONE
    let plain = root.join("plain");
    fs::create_dir_all(&plain).unwrap();
    let mut t3 = Talk::stopped(3);
    t3.over = json!({"workspace_uris": plain.to_str().unwrap()});
    app.write(&t3);
    let c3 = app.desktop().check(&[t3.request(NOW)]).remove(0).unwrap();
    let expected3 = task_fingerprint(Some(GEMINI), HEAD_NONE);
    assert!(c3.task.print.as_ref().holds(|p| p.as_str() == expected3));

    // 4: oversized HEAD (> 4096 bytes) -> HEAD_UNREADABLE; incomplete transcript -> Unknown
    let big = root.join("big");
    fs::create_dir_all(big.join(".git")).unwrap();
    fs::write(big.join(".git/HEAD"), vec![b'a'; 5000]).unwrap();
    let mut t4 = Talk::stopped(4);
    t4.over = json!({"workspace_uris": big.to_str().unwrap()});
    app.write(&t4);
    let c4 = app.desktop().check(&[t4.request(NOW)]).remove(0).unwrap();
    assert!(
        c4.task
            .print
            .as_ref()
            .holds(|p| p.as_str() == task_fingerprint(Some(GEMINI), HEAD_UNREADABLE))
    );
    app.append(&t3.id, b"{\"type\":");
    let c3_inc = app.desktop().check(&[t3.request(NOW)]).remove(0).unwrap();
    assert_eq!(
        c3_inc.task.print.why_unknown().map(|r| r.as_str()),
        Some("transcript_incomplete")
    );
}

#[test]
fn failure_progress_reflects_planner_before_error() {
    let app = App::new("failure-progress");

    // 1: failed turn with NO planner response after its user input (prior turn had one) -> false
    let no_prog = Talk::stopped(1);
    app.write(&no_prog);
    // 2: failed turn WITH a planner response between its user input and error step -> true
    let mut with_prog = Talk::new(2, &[(EVENING - 900.0, None)]);
    with_prog.push(14, EVENING, "Continue.", None);
    with_prog.push(15, EVENING + 1.0, "Working...", None);
    with_prog.push(
        17,
        EVENING + 2.0,
        "",
        Some(Error::Limit(GEMINI, EVENING + 3600.0)),
    );
    with_prog.summary[2] = Some(1);
    app.write(&with_prog);

    let seen = app.desktop().scan(&scope(), time(EVENING - 60.0)).unwrap();
    let progress_of = |n: u32| {
        seen.items
            .iter()
            .find(|s| *s.conversation.id() == id(n))
            .and_then(|s| match &s.look {
                Look::Failure(f) => Some(f.progress),
                _ => None,
            })
            .unwrap()
    };
    assert!(progress_of(1).holds(|p| !p));
    assert!(progress_of(2).holds(|p| *p));
}

#[test]
fn turn_outcome_keeps_ended_at_for_failed_and_running_turns() {
    let app = App::new("ended-at");
    let ours = format!("Go on. {MARK}");
    let outcome = |talk: &Talk| {
        let turn = TurnId::read(P, event(&talk.id, talk.steps[4].index).as_str());
        app.desktop()
            .history(&HistoryRequest {
                proof: None,
                conversation: talk.conversation(),
                after: anchor(&talk.id, 3),
                outcome_of: turn,
            })
            .unwrap()
            .outcome
    };

    // Completed turn: newest epoch is planner at EVENING + 62.0.
    let mut done = Talk::stopped(1);
    done.turn(EVENING + 60.0, &ours, None);
    app.write(&done);
    assert!(outcome(&done).holds(|end| {
        end.outcome == TurnOutcome::Completed && end.ended_at.holds(|t| *t == time(EVENING + 62.0))
    }));

    // Failed turn (type-17 in DB, user step at EVENING + 60.0): ended_at is kept!
    let mut failed = Talk::stopped(2);
    failed.turn(
        EVENING + 60.0,
        &ours,
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&failed);
    assert!(outcome(&failed).holds(|end| {
        end.outcome == TurnOutcome::Failed && end.ended_at.holds(|t| *t == time(EVENING + 60.0))
    }));

    // Running turn (only user step at EVENING + 60.0): ended_at is kept!
    let mut runs = Talk::stopped(3);
    runs.push(14, EVENING + 60.0, &ours, None);
    app.write(&runs);
    assert!(outcome(&runs).holds(|end| {
        end.outcome == TurnOutcome::Running && end.ended_at.holds(|t| *t == time(EVENING + 60.0))
    }));
}

#[test]
fn is_counted_elsewhere_checks_transcript_not_database() {
    let app = App::new("elsewhere-transcript");

    // 1: CLI source WITH database present, transcript ABSENT -> counted elsewhere!
    let mut db_only = Talk::stopped(1);
    db_only.over = json!({"source": "CORTEX_TRAJECTORY_SOURCE_CLI"});
    app.put_steps(&app.steps(&db_only.id), &db_only.steps);
    app.put_summary(&app.summaries(), &db_only);

    // 2: CLI source WITH database ABSENT, transcript PRESENT -> NOT counted elsewhere!
    let mut tx_only = Talk::stopped(2);
    tx_only.over = json!({"source": "CORTEX_TRAJECTORY_SOURCE_CLI"});
    app.put_lines(&tx_only, &tx_only.steps);
    app.put_summary(&app.summaries(), &tx_only);

    // 3: CLI source whose transcript path is a directory (unreadable as a transcript file)
    // counts as present -> NOT counted elsewhere, and `scan` reports it as Unread instead of skipping.
    let mut bad_tx = Talk::stopped(3);
    bad_tx.over = json!({"source": "CORTEX_TRAJECTORY_SOURCE_CLI"});
    app.put_steps(&app.steps(&bad_tx.id), &bad_tx.steps);
    app.put_summary(&app.summaries(), &bad_tx);
    fs::create_dir_all(app.transcript(&bad_tx.id)).unwrap();

    let desktop = app.desktop().beside_cli_engine();
    let check1 = desktop.check(&[db_only.request(NOW)]).remove(0).unwrap();
    assert!(check1.owner.holds(|o| *o == Ownership::Elsewhere));
    let check2 = desktop.check(&[tx_only.request(NOW)]).remove(0).unwrap();
    assert!(!check2.owner.holds(|o| *o == Ownership::Elsewhere));
    let check3 = desktop.check(&[bad_tx.request(NOW)]).remove(0).unwrap();
    assert!(!check3.owner.holds(|o| *o == Ownership::Elsewhere));

    let scanned = desktop.scan(&scope(), time(0.0)).unwrap();
    assert!(
        !scanned
            .items
            .iter()
            .any(|s| *s.conversation.id() == db_only.id)
    );
    assert!(scanned.items.iter().any(|s| {
        *s.conversation.id() == bad_tx.id
            && matches!(
                &s.look,
                Look::Unread(f) if matches!(f.reason.as_str(), "windows_refused" | "not_a_plain_file")
            )
    }));

    // 4: When junctions are permitted (non-Low integrity), a junction to a forbidden path also counts as present.
    let mut forbidden = Talk::stopped(4);
    forbidden.over = json!({"source": "CORTEX_TRAJECTORY_SOURCE_CLI"});
    app.write(&forbidden);
    let secret = app.home().join("tokens");
    fs::create_dir(&secret).unwrap();
    let brain = app.home().join("brain").join(forbidden.id.as_str());
    fs::rename(&brain, secret.join("real")).unwrap();
    let link = std::process::Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(&brain)
        .arg(secret.join("real"))
        .output()
        .unwrap();
    if link.status.success() {
        let check4 = desktop.check(&[forbidden.request(NOW)]).remove(0).unwrap();
        assert!(!check4.owner.holds(|o| *o == Ownership::Elsewhere));
        let scanned4 = desktop.scan(&scope(), time(0.0)).unwrap();
        assert!(scanned4.items.iter().any(|s| {
            *s.conversation.id() == forbidden.id
                && matches!(&s.look, Look::Unread(f) if f.reason.as_str() == "never_opened")
        }));
        fs::remove_dir(&brain).unwrap();
    }
}

#[test]
fn activity_counts_running_queued_relay_and_refuses_unread() {
    let app = App::new("activity");
    let booted = EVENING - 1200.0;
    let idle = Talk::new(1, &[(EVENING - 300.0, None)]);
    app.write(&idle);

    let relay_path = app.scene.root.join("relay");
    let make_desktop = |root: std::path::PathBuf| {
        let home = Home::open(&app.home()).unwrap();
        Desktop::new(scope(), home, &app.clock).with_relay_root(root)
    };
    let req = |own| ActivityRequest {
        scope: scope(),
        since_boot: time(booted),
        own,
    };

    // Relay is on (from App::new), all idle, no pending requests or queued steps.
    let act = make_desktop(relay_path.clone())
        .activity(&req(vec![idle.conversation()]))
        .unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    assert!(act.pending.holds(|n| *n == 0), "{act:?}");

    // Read-only: a missing relay folder returns 0 pending and is NOT created.
    let missing_relay = app.scene.root.join("no-relay-yet");
    let closed_procs = || Some(Vec::new());
    let home = Home::open(&app.home()).unwrap();
    let ro_desktop = Desktop::new(scope(), home, &app.clock)
        .with_relay_root(&missing_relay)
        .with_desktop_processes(&closed_procs);
    let act = ro_desktop.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 0));
    assert!(act.pending.holds(|n| *n == 0));
    assert!(!missing_relay.exists());

    // Without relay_root (and with relay off, no process reader), both are Unknown — never zero!
    let home = Home::open(&app.home()).unwrap();
    let blind = Desktop::new(scope(), home, &app.clock);
    let act = blind.activity(&req(vec![])).unwrap();
    assert!(act.running.why_unknown().is_some());
    assert!(act.pending.why_unknown().is_some());

    // Add a running conversation since boot, a queued step from BEFORE boot (ignored),
    // a queued step (status 11) since boot, a pending relay request, and a taken .part claim.
    let mut busy = Talk::new(2, &[(EVENING - 200.0, None)]);
    busy.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    busy.push(14, booted - 100.0, "old queued", None);
    busy.steps.last_mut().unwrap().status = 11; // STEP_QUEUED before boot (ended_by_boot)
    busy.push(14, EVENING - 100.0, "queued msg", None);
    busy.steps.last_mut().unwrap().status = 11; // STEP_QUEUED since boot
    // Keep transcript aligned with users (steps 0, 2, 3) for _history_agrees!
    app.write(&busy);

    let req_id = "b".repeat(32);
    let old_req_id = "c".repeat(32);
    let write_req = |dir: &str, id: &str, text: &str, at: f64| {
        let doc = json!({
            "format": REQUEST_FORMAT, "request_id": id,
            "conversation_id": idle.id.as_str(), "text": text,
            "created_at": at, "expires_at": at + 30.0,
        });
        fs::write(
            relay_path.join(dir).join(format!("{id}.json")),
            doc.to_string(),
        )
        .unwrap();
    };
    write_req("requests_bound", &req_id, "go", NOW - 5.0);
    write_req("requests", &old_req_id, "old", booted - 100.0);
    fs::write(
        relay_path
            .join("claims")
            .join(format!("{req_id}-{old_req_id}.part")),
        "{}",
    )
    .unwrap();

    let act = make_desktop(relay_path.clone())
        .activity(&req(vec![]))
        .unwrap();
    // 1 running conversation (busy); 3 pending (1 live request + 1 .part claim + 1 live queued step).
    assert!(act.running.holds(|n| *n == 1), "{act:?}");
    assert!(act.pending.holds(|n| *n == 3), "{act:?}");

    // When Desktop is closed (relay off + empty process list), running is 0 even though row says RUNNING.
    fs::remove_file(relay_path.join("heartbeat.json")).unwrap();
    let home = Home::open(&app.home()).unwrap();
    let closed = Desktop::new(scope(), home, &app.clock)
        .with_relay_root(&relay_path)
        .with_desktop_processes(&closed_procs);
    let act = closed.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    assert!(act.pending.holds(|n| *n == 3), "{act:?}");

    // History behind (own conversation transcript incomplete) -> both running and pending Unknown!
    app.beat(NOW - 1.0);
    app.append(&idle.id, b"{\"broken\":");
    let act = make_desktop(relay_path.clone())
        .activity(&req(vec![idle.conversation()]))
        .unwrap();
    assert_eq!(
        act.running.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );
    assert_eq!(
        act.pending.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );

    // Unreadable database -> pending Unknown, never 0!
    let app2 = App::new("activity-unread-db");
    let t = Talk::new(1, &[(EVENING - 300.0, None)]);
    app2.write(&t);
    fs::write(app2.database(&t.id), b"not a sqlite database").unwrap();
    let _ = fs::remove_file(app2.database(&t.id).with_extension("db-wal"));
    let home2 = Home::open(&app2.home()).unwrap();
    let d2 =
        Desktop::new(scope(), home2, &app2.clock).with_relay_root(app2.scene.root.join("relay"));
    let act2 = d2.activity(&req(vec![])).unwrap();
    assert!(act2.running.holds(|n| *n == 0), "{act2:?}");
    assert!(act2.pending.why_unknown().is_some(), "{act2:?}");

    // Unlisted recent transcript under brain/<uuid> -> history_behind!
    let app3 = App::new("activity-unlisted-brain");
    let real_now = antigravity_io::clock::Clock::wall(&antigravity_io::clock::SystemClock);
    let real_clock = Still(real_now);
    let unlisted = id(99);
    app3.append(
        &unlisted,
        b"{\"type\":\"USER_INPUT\",\"step_index\":0,\"status\":\"DONE\",\"source\":\"USER_EXPLICIT\",\"content\":\"hi\"}\n",
    );
    let home3 = Home::open(&app3.home()).unwrap();
    let d3 = Desktop::new(scope(), home3, &real_clock)
        .with_relay_root(app3.scene.root.join("relay"))
        .with_desktop_processes(&closed_procs);
    let act3 = d3
        .activity(&ActivityRequest {
            scope: scope(),
            since_boot: time(real_now - 600.0),
            own: vec![],
        })
        .unwrap();
    assert_eq!(
        act3.running.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );
    assert_eq!(
        act3.pending.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );
}

#[test]
fn message_claim_binding_matches_idle_and_limit_rules() {
    let app = App::new("binding");
    let key = "a".repeat(64);

    // 1: idle conversation with no error -> binds!
    let clean = Talk::new(1, &[(EVENING - 300.0, None)]);
    app.write(&clean);
    let desktop = app.desktop();
    let b1 = desktop
        .message_claim_binding(&clean.conversation(), MARK, "계속해 줘", &key, None)
        .expect("idle conversation binds");
    assert_eq!(b1.blocked_pool.as_str(), "gemini");
    assert_eq!(b1.relay_binding.len(), 64);

    // Different words -> different digest.
    let b1_other = desktop
        .message_claim_binding(&clean.conversation(), MARK, "다른 말", &key, None)
        .unwrap();
    assert_ne!(b1.relay_binding, b1_other.relay_binding);

    // 2: active usage limit before reset -> None; with lifted after stop -> Some!
    let limited = Talk::stopped(2);
    app.write(&limited);
    assert!(
        desktop
            .message_claim_binding(&limited.conversation(), MARK, "go", &key, None)
            .is_none()
    );
    assert!(
        desktop
            .message_claim_binding(
                &limited.conversation(),
                MARK,
                "go",
                &key,
                Some(EVENING + 100.0)
            )
            .is_some()
    );

    // 3: usage limit whose reset passed -> Some!
    let mut past = Talk::new(
        3,
        &[
            (EVENING - 900.0, None),
            (EVENING, Some(Error::Limit(GEMINI, EVENING + 100.0))),
        ],
    );
    past.summary[2] = Some(1);
    app.write(&past);
    assert!(
        desktop
            .message_claim_binding(&past.conversation(), MARK, "go", &key, None)
            .is_some()
    );

    // A stop on another model than the last answer's binds to the stop's own quota: a message of a person names no model.
    let mut other = Talk::new(
        8,
        &[
            (EVENING - 900.0, None),
            (EVENING, Some(Error::Limit(CLAUDE, EVENING + 100.0))),
        ],
    );
    other.summary[2] = Some(1);
    app.write(&other);
    let own = desktop
        .message_claim_binding(&other.conversation(), MARK, "go", &key, None)
        .expect("the stop's own quota has come back");
    assert_eq!(own.blocked_pool.as_str(), "claude_gpt");

    // 4-5: non-idle or marker already present -> None!
    let mut running = Talk::new(4, &[(EVENING - 300.0, None)]);
    running.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    app.write(&running);
    assert!(
        desktop
            .message_claim_binding(&running.conversation(), MARK, "go", &key, None)
            .is_none()
    );
    let mut marked = Talk::new(5, &[(EVENING - 300.0, None)]);
    marked.steps[0].content = format!("already {MARK}");
    app.write(&marked);
    assert!(
        desktop
            .message_claim_binding(&marked.conversation(), MARK, "go", &key, None)
            .is_none()
    );

    // 6-7: unknown error (code 999) -> None; terminal_auth (401) -> Some!
    let mut unk = Talk::new(6, &[(EVENING - 300.0, None)]);
    unk.push(14, EVENING, "try", None);
    unk.push(17, EVENING + 2.0, "", None);
    unk.summary[2] = Some(1);
    app.write(&unk);
    let err_payload = |code: u64| {
        let inner = [bytes(6, b"tttt-3"), int(7, code)].concat();
        let msg = [bytes(3, &inner), int(5, 1)].concat();
        [int(1, 17), int(4, 3), bytes(24, &msg)].concat()
    };
    app.steps(&unk.id)
        .execute(
            "UPDATE steps SET step_payload = ?1 WHERE idx = 3",
            [err_payload(999)],
        )
        .unwrap();
    assert!(
        desktop
            .message_claim_binding(&unk.conversation(), MARK, "go", &key, None)
            .is_none()
    );
    app.steps(&unk.id)
        .execute(
            "UPDATE steps SET step_payload = ?1 WHERE idx = 3",
            [err_payload(401)],
        )
        .unwrap();
    assert!(
        desktop
            .message_claim_binding(&unk.conversation(), MARK, "go", &key, None)
            .is_some()
    );
}

#[test]
fn a_check_names_the_quota_of_the_model_that_stopped() {
    let app = App::new("stopped-model");
    let desktop = app.desktop();
    let limit = |model| Some(Error::Limit(model, EVENING + 3600.0));
    let pool = |talk: &Talk, stop: u64| {
        let mut request = talk.request(NOW);
        request.stop = anchor(&talk.id, stop);
        let check = desktop.check(&[request]).remove(0).unwrap();
        check.pool.needed().ok().map(|p| p.as_str().to_owned())
    };
    let claude = Some("claude_gpt".to_owned());
    let gemini = Some("gemini".to_owned());

    // No answer has named a model yet, or the last one was given by another.
    let first = Talk::new(1, &[(EVENING, limit(CLAUDE))]);
    app.write(&first);
    assert_eq!(pool(&first, first.stop()), claude);
    let mut picked = Talk::new(2, &[(EVENING - 900.0, None), (EVENING, limit(CLAUDE))]);
    app.write(&picked);
    assert_eq!(pool(&picked, picked.stop()), claude);
    // The scan and the check speak of one quota.
    let seen = desktop.scan(&scope(), time(0.0)).unwrap().items;
    assert_eq!(seen.len(), 2);
    for one in seen {
        let app_contract::evidence::Look::Failure(stop) = one.look else {
            panic!("{:?}", one.look)
        };
        assert!(stop.conversation_pool.holds(|p| p.as_str() == "claude_gpt"));
    }

    // Asked about a step that is not where it stands, the last answer counts.
    assert_eq!(pool(&picked, 1), gemini);
    // So it does once the conversation went on.
    let stop = picked.stop();
    let written = picked.steps.len();
    picked.turn(EVENING + 60.0, "On.", None);
    app.put_steps(&app.steps(&picked.id), &picked.steps[written..]);
    app.put_lines(&picked, &picked.steps[written..]);
    app.put_summary(&app.summaries(), &picked);
    assert_eq!(pool(&picked, stop), gemini);

    // Steps nobody can read may hold such a stop.
    let hidden = Talk::new(3, &[(EVENING - 900.0, None), (EVENING, limit(CLAUDE))]);
    app.write(&hidden);
    app.steps(&hidden.id)
        .execute_batch("ALTER TABLE steps RENAME COLUMN step_payload TO other")
        .unwrap();
    assert_eq!(pool(&hidden, hidden.stop()), None);
}
