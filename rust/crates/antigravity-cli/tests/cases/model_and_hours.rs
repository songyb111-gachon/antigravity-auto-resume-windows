use super::locks_and_activity::open_cli;
use super::process_handle::{ProcHandle, assert_no_byte_written};
use super::*;
use antigravity_io::clock::Clock;
use app_antigravity::cli::run::RunEnd;
use app_contract::error::Found;
use app_contract::model::{Choice, Look as ModelLook, Return, Selected, Target, When};
use std::sync::atomic::{AtomicU64, Ordering};

struct StepClock(AtomicU64);
impl StepClock {
    fn new(at: f64) -> Self {
        Self(AtomicU64::new(at.to_bits()))
    }
    fn set(&self, at: f64) {
        self.0.store(at.to_bits(), Ordering::Release);
    }
}
impl Clock for StepClock {
    fn wall(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Acquire))
    }
    fn steady(&self) -> Duration {
        Duration::ZERO
    }
    fn sleep(&self, _: Duration) {}
}

fn account_ref(tag: &str) -> AccountRef {
    let mut ids = *tables::SPEC.identities;
    ids.account = Some(Form::Hex(2));
    ids.account(&[tag]).unwrap()
}

fn owner_ref() -> AccountRef {
    account_ref("aa")
}

fn select_claude(
    cli: &Cli,
    check: &Check,
    owner: &AccountRef,
    when: When,
    minimum: u8,
    now: f64,
) -> Selected {
    select_from(app::GEMINI, cli, check, owner, when, minimum, now)
}
fn select_from(
    original: &str,
    cli: &Cli,
    check: &Check,
    owner: &AccountRef,
    when: When,
    minimum: u8,
    now: f64,
) -> Selected {
    let choice = Choice {
        conversation: check.conversation.clone(),
        stop: check.stop.clone(),
        account: owner.clone(),
        original: original.to_owned(),
        from: PoolId::lit("gemini"),
        target: Target::Named {
            id: app::CLAUDE.to_owned(),
            pool: PoolId::lit("claude_gpt"),
            minimum,
        },
        after: if when == When::DueReturn {
            Return::NextRecovery
        } else {
            Return::Stay
        },
        when,
    };
    let windows = [WindowId::lit("5h"), WindowId::lit("weekly")];
    let usage = Usage {
        quota: QuotaKey {
            owner: Answer::Known(owner.clone()),
            pool: PoolId::lit("claude_gpt"),
        },
        live: Answer::Known(Live {
            read_at: time(now),
            blocked: Answer::Known(None),
            windows: windows
                .iter()
                .map(|id| Window {
                    used_percent: Answer::of(None, "no_percentage"),
                    length: Answer::of(None, "no_duration"),
                    id: Answer::Known(id.clone()),
                    remaining: Answer::Known(Remaining::Share(0.6)),
                    reset: Answer::of(None, "none"),
                })
                .collect(),
        }),
        last_stop: Found::whole(vec![]),
        paid: Answer::Known(PaidUse::Excluded),
    };
    let look = ModelLook {
        choice: &choice,
        armed: Answer::Known(true),
        matches_stop: Answer::Known(true),
        current: Answer::Known(original),
        supported: Answer::Known(true),
        listed_at: Answer::Known(time(now)),
        usage: &usage,
        windows: &windows,
        stopped_at: time(EVENING + 2.0),
        now: time(now),
    };
    let _ = cli;
    Selected::new(&look).expect("valid model selection")
}

pub(super) fn write_cli_talk(a: &App, cli_home: &Path, talk: &Talk) {
    let summaries = App::writer(cli_home.join("conversation_summaries.db"));
    let steps_db = App::writer(cli_home.join(format!("conversations/{}.db", talk.id)));
    steps_db
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB, metadata BLOB)",
        )
        .unwrap();
    a.put_steps(&steps_db, &talk.steps);
    let logs = cli_home
        .join("brain")
        .join(talk.id.as_str())
        .join(".system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    let lines: String = talk
        .steps
        .iter()
        .filter_map(app::Entry::line)
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(logs.join("transcript_full.jsonl"), lines).unwrap();
    a.put_summary(&summaries, talk);
    fs::write(cli_home.join(format!("presence/{}.lock", talk.id)), []).unwrap();
}

fn first_failure(cli: &Cli) -> Occurrence {
    cli.scan(cli.scope(), time(0.))
        .unwrap()
        .items
        .into_iter()
        .find_map(|s| match s.look {
            Look::Failure(f) => Some(f.occurrence),
            _ => None,
        })
        .unwrap()
}

fn prep_req<'a>(
    check: &'a Check,
    occ: &'a Occurrence,
    cli_route: &'a RouteSpec,
    proof: &'a Proof,
    at: f64,
) -> PrepareRequest<'a> {
    PrepareRequest {
        check,
        cause: Cause::Stop(occ),
        route: cli_route,
        proof,
        reserved_at: time(at),
        not_before: time(at),
        now: time(at),
    }
}

#[test]
fn send_with_chosen_model_switches_pool_and_keeps_stop_bound() {
    // Gemini stop has reset IN THE FUTURE (EVENING + 10800 > NOW); Claude has no prior stops and 60%/70% room.
    let a = setup("claude-ready", false);
    let root = &a.scene.root;
    let cli_home = root.join(".gemini/antigravity-cli");
    let mut talk = Talk::new(
        1,
        &[
            (EVENING - 900.0, None),
            (
                EVENING,
                Some(app::Error::Limit(app::GEMINI, EVENING + 10800.0)),
            ),
        ],
    );
    talk.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    // Rewrite talk 1 with future reset.
    let _ = fs::remove_file(cli_home.join(format!("conversations/{}.db", talk.id)));
    let _ = fs::remove_file(cli_home.join(format!("conversations/{}.db-wal", talk.id)));
    write_cli_talk(&a, &cli_home, &talk);

    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let mut check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    let occ = first_failure(&cli);
    let owner = owner_ref();
    let selected = select_claude(&cli, &check, &owner, When::Limit, 15, NOW);
    let proof = Proof::Marker(marker());
    let cli_route = route();
    let prep = |c: &Check, sel: &Selected| {
        cli.prepare_model(&prep_req(c, &occ, &cli_route, &proof, NOW), sel)
    };

    // Unbound account is refused with model_unbound; no byte written.
    assert_eq!(
        prep(&check, &selected).unwrap_err().reason.as_str(),
        "model_unbound"
    );
    // Wrong account is refused.
    let mut wrong_acc = check.clone();
    wrong_acc.account = Answer::Known(account_ref("bb"));
    assert_eq!(
        prep(&wrong_acc, &selected).unwrap_err().reason.as_str(),
        "model_unbound"
    );
    // Wrong pool on check is refused.
    let mut wrong_pool = check.clone();
    wrong_pool.account = Answer::Known(owner.clone());
    wrong_pool.pool = Answer::Known(PoolId::lit("claude_gpt"));
    assert_eq!(
        prep(&wrong_pool, &selected).unwrap_err().reason.as_str(),
        "model_unbound"
    );
    // DueReturn before Gemini's reset passes is refused.
    check.account = Answer::Known(owner.clone());
    let due_sel = select_claude(&cli, &check, &owner, When::DueReturn, 15, NOW);
    assert!(prep(&check, &due_sel).is_err());
    assert_no_byte_written(root, "due_return_before_reset");

    // Valid Limit switch succeeds, launches with --model claude-sample, and delivers once.
    let prepared = prep(&check, &selected).unwrap();
    let (wire, msg) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.proven(&occ, &marker()).holds(|yes| *yes));
    assert_eq!(
        fs::read_to_string(root.join("sent-model")).unwrap(),
        app::CLAUDE
    );
    assert_eq!(fs::read_to_string(root.join("received")).unwrap(), msg);
}

#[test]
fn send_with_chosen_model_refusals_write_no_byte() {
    let cli_route = route();
    let proof = Proof::Marker(marker());
    let owner = owner_ref();
    // 1. Sending pool below threshold, spent, or init naming original model instead of sending model.
    for mode in ["claude-low", "claude-spent", "claude-ready-wrong-init"] {
        let a = setup(mode, false);
        let root = &a.scene.root;
        let p = fake(root);
        let cli = open_cli(&p, &CLOCK, &|_| true);
        let mut check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
        let occ = first_failure(&cli);
        check.account = Answer::Known(owner.clone());
        let selected = select_claude(&cli, &check, &owner, When::Limit, 15, NOW);
        let req = prep_req(&check, &occ, &cli_route, &proof, NOW);
        assert!(cli.prepare_model(&req, &selected).is_err(), "{mode}");
        // Only the wrong-init mode gets past quota and launches agy before refusing its init line.
        assert_eq!(
            root.join("starts").exists(),
            mode == "claude-ready-wrong-init",
            "{mode}"
        );
        assert_no_byte_written(root, mode);
    }

    // 2. Sending pool with a newer stop than the reading is refused at prepare and at last look;
    //    an older stop on the sending pool is allowed.
    let a = setup("claude-ready", false);
    let root = &a.scene.root;
    let cli_home = root.join(".gemini/antigravity-cli");
    // Put a Claude stop at NOW + 10.0 (after the reading at NOW) in conversation 2.
    let mut claude_stop = Talk::new(
        2,
        &[(
            NOW + 8.0,
            Some(app::Error::Limit(app::CLAUDE, NOW + 3600.0)),
        )],
    );
    claude_stop.over =
        json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    write_cli_talk(&a, &cli_home, &claude_stop);

    let p = fake(root);
    let clock = StepClock::new(NOW);
    let cli = open_cli(&p, &clock, &|_| true);
    let mut check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    let occ = first_failure(&cli);
    check.account = Answer::Known(owner.clone());
    let selected = select_claude(&cli, &check, &owner, When::Limit, 15, NOW);
    assert!(
        cli.prepare_model(&prep_req(&check, &occ, &cli_route, &proof, NOW), &selected)
            .is_err()
    );
    assert_no_byte_written(root, "newer_claude_stop_prepare");

    // Advance clock past the Claude stop so reading is AFTER that stop -> prepare_model succeeds!
    let later = NOW + 60.0;
    clock.set(later);
    let mut check2 = cli
        .check(&[CheckRequest {
            conversation: check.conversation.clone(),
            stop: check.stop.clone(),
            not_older_than: time(later),
        }])
        .pop()
        .unwrap()
        .unwrap();
    check2.account = Answer::Known(owner.clone());
    let selected2 = select_claude(&cli, &check2, &owner, When::Limit, 15, later);
    let prepared = cli
        .prepare_model(
            &prep_req(&check2, &occ, &cli_route, &proof, later),
            &selected2,
        )
        .unwrap();

    // Before write_once, add a newer Claude stop at later + 10.0 (after the reading at `later`) -> last look refuses!
    let mut newer_claude = Talk::new(
        3,
        &[(
            later + 8.0,
            Some(app::Error::Limit(app::CLAUDE, later + 3600.0)),
        )],
    );
    newer_claude.over =
        json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    write_cli_talk(&a, &cli_home, &newer_claude);
    let (wire, _) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Refused
    );
    assert_no_byte_written(root, "newer_claude_stop_last_look");

    // Also test stale reading (> 300 s) at write_once -> last look refuses, 0 bytes written.
    let a2 = setup("claude-ready", false);
    let root2 = &a2.scene.root;
    let p2 = fake(root2);
    let clock2 = StepClock::new(NOW);
    let cli2 = open_cli(&p2, &clock2, &|_| true);
    let mut c2 = cli2.check(&[request(&cli2, 1)]).pop().unwrap().unwrap();
    let occ2 = first_failure(&cli2);
    c2.account = Answer::Known(owner.clone());
    let sel2 = select_claude(&cli2, &c2, &owner, When::Limit, 15, NOW);
    let prep2 = cli2
        .prepare_model(&prep_req(&c2, &occ2, &cli_route, &proof, NOW), &sel2)
        .unwrap();
    clock2.set(NOW + 301.0);
    let (wire2, _) = body(&prep2);
    assert_eq!(cli2.write_once(prep2, wire2.as_bytes()), RunAnswer::Refused);
    assert_no_byte_written(root2, "stale_reading_last_look");

    // Stop model changed between prepare_model and write_once -> last look refuses, 0 bytes written.
    let a3 = setup("claude-ready", false);
    let root3 = &a3.scene.root;
    let p3 = fake(root3);
    let cli3 = open_cli(&p3, &CLOCK, &|_| true);
    let mut c3 = cli3.check(&[request(&cli3, 1)]).pop().unwrap().unwrap();
    let occ3 = first_failure(&cli3);
    c3.account = Answer::Known(owner.clone());
    let sel3 = select_claude(&cli3, &c3, &owner, When::Limit, 15, NOW);
    let prep3 = cli3
        .prepare_model(&prep_req(&c3, &occ3, &cli_route, &proof, NOW), &sel3)
        .unwrap();
    // Rewrite the error step to another gemini model so original model no longer matches.
    let mut moved = Talk::new(
        1,
        &[
            (EVENING - 900.0, None),
            (
                EVENING,
                Some(app::Error::Limit("gemini-other-model", EVENING + 3600.0)),
            ),
        ],
    );
    moved.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root3.join("work 한글")});
    let cli3_home = root3.join(".gemini/antigravity-cli");
    let db3 = App::writer(cli3_home.join(format!("conversations/{}.db", moved.id)));
    db3.execute(
        "UPDATE steps SET step_payload = ?1 WHERE idx = 3",
        [moved.steps[3].payload()],
    )
    .unwrap();
    let (wire3, _) = body(&prep3);
    assert_eq!(cli3.write_once(prep3, wire3.as_bytes()), RunAnswer::Refused);
    assert_no_byte_written(root3, "moved_stop_model_last_look");
}

/// An Orchestrator is never chosen. A conversation that stopped on one is left as its quota says.
#[test]
fn a_stop_on_an_orchestrator_can_be_left_for_a_model_of_the_other_quota() {
    const ORCHESTRATOR: &str = "gemini-orchestrator-sample";
    let a = setup("claude-ready", false);
    let root = &a.scene.root;
    let limit = app::Error::Limit(ORCHESTRATOR, EVENING + 10800.0);
    let mut talk = Talk::new(1, &[(EVENING - 900.0, None), (EVENING, Some(limit))]);
    talk.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    let store = root.join(format!(
        ".gemini/antigravity-cli/conversations/{}.db",
        talk.id
    ));
    App::writer(store)
        .execute(
            "UPDATE steps SET step_payload = ?1 WHERE idx = 3",
            [talk.steps[3].payload()],
        )
        .unwrap();
    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let mut check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    let occ = first_failure(&cli);
    let owner = owner_ref();
    check.account = Answer::Known(owner.clone());
    let (route, proof) = (route(), Proof::Marker(marker()));
    let ask = |original: &str| {
        let chosen = select_from(original, &cli, &check, &owner, When::Limit, 15, NOW);
        cli.prepare_model(&prep_req(&check, &occ, &route, &proof, NOW), &chosen)
    };
    let prepared = ask(ORCHESTRATOR).unwrap();
    cli.drop_prepared(prepared);
    // The model that is left is the very one it stopped on.
    assert!(ask(app::GEMINI).is_err());
}

fn start_tree(root: &Path, cli: &Cli) -> (Occurrence, ProcHandle, ProcHandle) {
    let (occ, prep) = prepare(cli).unwrap();
    let wire = body(&prep).0;
    assert_eq!(cli.write_once(prep, wire.as_bytes()), RunAnswer::Accepted);
    wait_for(|| root.join("run-live").exists() && root.join("descendant-started").exists());
    let child = ProcHandle::from_pid_file(&root.join("run-live"));
    let grand = ProcHandle::from_pid_file(&root.join("descendant-started"));
    child.assert_alive();
    grand.assert_alive();
    (occ, child, grand)
}

#[test]
fn hours_ceiling_run_facts_stop_and_drop() {
    // 1. Hours bounds: 0, -1, 13 refused; 4 passes --print-timeout 4h and records Completed.
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    for bad in [-1, 0, 13] {
        assert!(
            Cli::open(&p, &CLOCK, &|_| true)
                .unwrap()
                .with_hours(bad)
                .is_err()
        );
    }
    let cli = open_cli(&p, &CLOCK, &|_| true).with_hours(4).unwrap();
    assert_eq!(cli.hours(), 4);
    assert!(cli.run().is_none());
    let (occ, prepared) = prepare(&cli).unwrap();
    let wire = body(&prepared).0;
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.run().is_some_and(|f| f.end.is_some()));
    let facts = cli.run().unwrap();
    assert_eq!(facts.run, *occ.failed());
    assert_eq!(facts.started_at, time(NOW));
    assert_eq!(facts.ends_by, time(NOW + 4.0 * 3600.0));
    assert_eq!(facts.end, Some(RunEnd::Completed));
    assert_eq!(
        fs::read_to_string(root.join("print-timeout")).unwrap(),
        "4h"
    );

    // 2. Non-zero exit -> RunEnd::Failed.
    let a_fail = setup("fail-exit", false);
    let p_fail = fake(&a_fail.scene.root);
    let cli_fail = open_cli(&p_fail, &CLOCK, &|_| true);
    let (_, prep_fail) = prepare(&cli_fail).unwrap();
    let wire_fail = body(&prep_fail).0;
    assert_eq!(
        cli_fail.write_once(prep_fail, wire_fail.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli_fail.run().is_some_and(|f| f.end.is_some()));
    assert_eq!(cli_fail.run().unwrap().end, Some(RunEnd::Failed));

    // 3. Ceiling reached via clock + tend() -> kills child & grandchild (OS handles) -> Capped.
    let a_cap = setup("hold-run-tree", false);
    let p_cap = fake(&a_cap.scene.root);
    let clock_cap = StepClock::new(NOW);
    let cli_cap = open_cli(&p_cap, &clock_cap, &|_| true)
        .with_hours(2)
        .unwrap();
    let (occ_cap, child_cap, grand_cap) = start_tree(&a_cap.scene.root, &cli_cap);
    assert!(cli_cap.has_live_run());
    let live_facts = cli_cap.run().unwrap();
    assert_eq!(live_facts.run, *occ_cap.failed());
    assert_eq!(live_facts.ends_by, time(NOW + 2.0 * 3600.0));
    assert_eq!(live_facts.end, None);
    clock_cap.set(NOW + 2.0 * 3600.0);
    assert_eq!(cli_cap.tend().unwrap().end, Some(RunEnd::Capped));
    assert!(!cli_cap.has_live_run());
    child_cap.assert_exited();
    grand_cap.assert_exited();

    // 4. Person's stop() kills child & grandchild (OS handles) -> Interrupted.
    let a_stop = setup("hold-run-tree", false);
    let p_stop = fake(&a_stop.scene.root);
    let cli_stop = open_cli(&p_stop, &CLOCK, &|_| true);
    let (_, child_stop, grand_stop) = start_tree(&a_stop.scene.root, &cli_stop);
    assert_eq!(cli_stop.stop().unwrap().end, Some(RunEnd::Interrupted));
    assert!(!cli_stop.has_live_run());
    child_stop.assert_exited();
    grand_stop.assert_exited();

    // 5. Dropping Cli while a run is live kills child & grandchild (OS handles) -> Interrupted.
    let a_drop = setup("hold-run-tree", false);
    let p_drop = fake(&a_drop.scene.root);
    let cli_drop = open_cli(&p_drop, &CLOCK, &|_| true);
    let watch = cli_drop.run_watch();
    let (_, child_drop, grand_drop) = start_tree(&a_drop.scene.root, &cli_drop);
    drop(cli_drop);
    assert_eq!(watch.current().unwrap().end, Some(RunEnd::Interrupted));
    child_drop.assert_exited();
    grand_drop.assert_exited();
}
