use super::*;
use antigravity_cli::{ListingProblem, ModelLister};
use antigravity_io::clock::Clock;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

pub(super) struct MoveClock(AtomicU64);
impl MoveClock {
    pub(super) fn new(at: f64) -> Self {
        Self(AtomicU64::new(at.to_bits()))
    }
    pub(super) fn set(&self, at: f64) {
        self.0.store(at.to_bits(), Ordering::Release);
    }
}
impl Clock for MoveClock {
    fn wall(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Acquire))
    }
    fn steady(&self) -> Duration {
        Duration::ZERO
    }
    fn sleep(&self, _: Duration) {}
}

/// Test-only fallback probe used ONLY when Restart Manager is blocked by Low integrity in a sandbox.
/// Production `Cli::open` never uses this: it always calls Restart Manager (`rm::is_held`).
pub(super) fn sandbox_lock_probe(path: &Path) -> Option<bool> {
    match fs::OpenOptions::new().read(true).share_mode(0).open(path) {
        Ok(_) => Some(false),
        Err(e) if e.raw_os_error() == Some(32) => Some(true),
        _ => None,
    }
}

/// Open `Cli` using real Restart Manager when available; fall back to `sandbox_lock_probe` ONLY
/// when Restart Manager fails at Low integrity (`RmStartSession` -> `ERROR_WRITE_FAULT`).
pub(super) fn open_cli<'a>(
    p: &'a Program,
    clock: &'a dyn Clock,
    guard: &'a dyn Fn(&Occurrence) -> bool,
) -> Cli<'a> {
    let cli = Cli::open(p, clock, guard).unwrap();
    let probe_check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    if probe_check.owner.why_unknown().map(|r| r.as_str()) == Some("lock_unknown") {
        cli.with_test_inventory(&sandbox_lock_probe)
    } else {
        cli
    }
}

#[test]
fn presence_lock_uses_restart_manager_without_opening_file() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    // Uses REAL Restart Manager (`Cli::open`, no inventory override).
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    let id1 = app::id(1);
    let lock_path = root.join(format!(".gemini/antigravity-cli/presence/{id1}.lock"));
    let ready = root.join("lock-ready");
    let release = root.join("lock-release");

    // Check whether Restart Manager can create a session at this integrity level.
    let initial = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    let rm_available = initial.owner.holds(|o| *o == Ownership::Exact);

    // 1. While lock() runs repeatedly, another handle can open the file exclusively (share_mode(0)) without conflict.
    let stop_flag = Arc::new(AtomicBool::new(false));
    let flag_bg = Arc::clone(&stop_flag);
    let path_bg = lock_path.clone();
    let opener = thread::spawn(move || {
        let mut opened = 0u32;
        while !flag_bg.load(Ordering::Acquire) || opened < 5 {
            // A virus scanner holds a new file for a moment now and then. The look would hold it every time.
            let file = (0..5).find_map(|attempt| {
                thread::sleep(Duration::from_millis(40 * attempt));
                fs::OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&path_bg)
                    .ok()
            });
            drop(file.expect("exclusive open must not collide with Restart Manager look"));
            opened += 1;
            thread::sleep(Duration::from_millis(2));
        }
        opened
    });
    for _ in 0..8 {
        let _ = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    }
    stop_flag.store(true, Ordering::Release);
    assert!(opener.join().unwrap() >= 5);

    // 2. Child process holds the lock file: detected as Elsewhere (or lock_unknown in Low-integrity sandbox).
    let mut holder = Command::new(env!("CARGO_BIN_EXE_standin"))
        .args([
            "hold-lock",
            lock_path.to_str().unwrap(),
            ready.to_str().unwrap(),
            release.to_str().unwrap(),
        ])
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
    wait_for(|| ready.exists());
    let checked = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    if rm_available {
        assert!(checked.owner.holds(|o| *o == Ownership::Elsewhere));
    } else {
        assert_eq!(
            checked.owner.why_unknown().map(|r| r.as_str()),
            Some("lock_unknown")
        );
    }
    assert!(prepare(&cli).is_none());
    fs::write(&release, "go").unwrap();
    wait_for(|| holder.try_wait().unwrap().is_some());
    assert!(lock_path.is_file());
    let checked = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    if rm_available {
        assert!(checked.owner.holds(|o| *o == Ownership::Exact));
    } else {
        assert_eq!(
            checked.owner.why_unknown().map(|r| r.as_str()),
            Some("lock_unknown")
        );
    }

    // 3. Child holding the lock exclusively is still detected as Elsewhere when RM is available.
    if rm_available {
        fs::remove_file(&ready).unwrap();
        fs::remove_file(&release).unwrap();
        let mut excl = Command::new(env!("CARGO_BIN_EXE_standin"))
            .args([
                "hold-lock",
                lock_path.to_str().unwrap(),
                ready.to_str().unwrap(),
                release.to_str().unwrap(),
                "exclusive",
            ])
            .creation_flags(0x08000000)
            .spawn()
            .unwrap();
        wait_for(|| ready.exists());
        let checked = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
        assert!(checked.owner.holds(|o| *o == Ownership::Elsewhere));
        fs::write(&release, "go").unwrap();
        wait_for(|| excl.try_wait().unwrap().is_some());
    }

    // 4. Missing lock file -> Unknown; non-file (directory) at lock path -> Unknown.
    fs::remove_file(&lock_path).unwrap();
    let checked = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    assert_eq!(
        checked.owner.why_unknown().map(|r| r.as_str()),
        Some("lock_unknown")
    );
    fs::create_dir(&lock_path).unwrap();
    let checked = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    assert_eq!(
        checked.owner.why_unknown().map(|r| r.as_str()),
        Some("lock_unknown")
    );
}

#[test]
fn cli_activity_counts_open_running_queued_live_and_unbegun() {
    let a = setup("hold-run", false);
    let root = &a.scene.root;
    let cli_home = root.join(".gemini/antigravity-cli");
    let booted = EVENING - 1200.0;
    let summaries = App::writer(cli_home.join("conversation_summaries.db"));

    // Add a non-CLI row (ignored) and an unbegun CLI row (no db, no transcript).
    let mut foreign = Talk::new(10, &[(EVENING - 100.0, None)]);
    foreign.over = json!({"app_data_dir":"antigravity","status":"CASCADE_RUN_STATUS_RUNNING"});
    a.put_summary(&summaries, &foreign);

    let mut unbegun = Talk::new(11, &[(EVENING - 100.0, None)]);
    unbegun.over = json!({"app_data_dir":"antigravity-cli"});
    a.put_summary(&summaries, &unbegun);

    // Add a running CLI conversation (2) with a queued step since boot, plus a running subagent (3) under (2).
    let mut busy = Talk::new(2, &[(EVENING - 200.0, None)]);
    busy.over = json!({"app_data_dir":"antigravity-cli","status":"CASCADE_RUN_STATUS_RUNNING"});
    busy.push(14, booted - 100.0, "old queued", None);
    busy.steps.last_mut().unwrap().status = 11;
    busy.push(14, EVENING - 50.0, "queued msg", None);
    busy.steps.last_mut().unwrap().status = 11;
    let steps2 = App::writer(cli_home.join(format!("conversations/{}.db", busy.id)));
    steps2
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER, has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB, metadata BLOB)",
        )
        .unwrap();
    a.put_steps(&steps2, &busy.steps);
    let logs2 = cli_home
        .join("brain")
        .join(busy.id.as_str())
        .join(".system_generated/logs");
    fs::create_dir_all(&logs2).unwrap();
    let lines2: String = busy
        .steps
        .iter()
        .filter_map(app::Entry::line)
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(logs2.join("transcript_full.jsonl"), lines2).unwrap();
    a.put_summary(&summaries, &busy);
    let lock2 = cli_home.join(format!("presence/{}.lock", busy.id));
    fs::write(&lock2, []).unwrap();

    let mut sub = Talk::new(3, &[(EVENING - 40.0, None)]);
    sub.over = json!({
        "app_data_dir":"antigravity-cli",
        "parent_conversation_id": busy.id.as_str(),
        "nesting_depth": 1,
        "status":"CASCADE_RUN_STATUS_RUNNING"
    });
    a.put_summary(&summaries, &sub);

    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let req = |own| ActivityRequest {
        scope: cli.scope().clone(),
        since_boot: time(booted),
        own,
    };

    // Nobody holds lock2 yet: neither busy nor its subagent nor busy's queued step counts.
    let act = cli.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    assert!(act.pending.holds(|n| *n == 0), "{act:?}");

    // Unbegun row in `own` counts as history behind -> both unknown.
    let unbegun_conv = Conversation::new(cli.scope().clone(), unbegun.id.clone()).unwrap();
    let act = cli.activity(&req(vec![unbegun_conv])).unwrap();
    assert_eq!(
        act.running.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );
    assert_eq!(
        act.pending.why_unknown().map(|r| r.as_str()),
        Some("history_behind")
    );

    // Hold lock2 via child process: busy + subagent (via parent lock) = 2 running, 1 queued!
    let ready = root.join("act-ready");
    let release = root.join("act-release");
    let mut holder = Command::new(env!("CARGO_BIN_EXE_standin"))
        .args([
            "hold-lock",
            lock2.to_str().unwrap(),
            ready.to_str().unwrap(),
            release.to_str().unwrap(),
        ])
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
    wait_for(|| ready.exists());
    let act = cli.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 2), "{act:?}");
    assert!(act.pending.holds(|n| *n == 1), "{act:?}");

    // Release lock2 -> back to 0 running, 0 pending.
    fs::write(&release, "go").unwrap();
    wait_for(|| holder.try_wait().unwrap().is_some());
    let act = cli.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    assert!(act.pending.holds(|n| *n == 0), "{act:?}");

    // Corrupt steps DB on begun conversation -> pending is Unknown, never zero.
    drop(steps2);
    let _ = fs::remove_file(cli_home.join(format!("conversations/{}.db-wal", busy.id)));
    fs::write(
        cli_home.join(format!("conversations/{}.db", busy.id)),
        b"not a database",
    )
    .unwrap();
    let act = cli.activity(&req(vec![])).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    assert!(act.pending.why_unknown().is_some(), "{act:?}");

    // Live run of ours adds +1 to running from write_once until the process ends.
    let a_live = setup("hold-run", false);
    let root_live = &a_live.scene.root;
    let p_live = fake(root_live);
    let cli_live = open_cli(&p_live, &CLOCK, &|_| true);
    let req_live = ActivityRequest {
        scope: cli_live.scope().clone(),
        since_boot: time(booted),
        own: vec![],
    };
    let act = cli_live.activity(&req_live).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");
    let (_, prepared) = prepare(&cli_live).unwrap();
    let (wire, _) = body(&prepared);
    assert_eq!(
        cli_live.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| root_live.join("run-live").exists());
    assert!(cli_live.has_live_run());
    let act = cli_live.activity(&req_live).unwrap();
    assert!(act.running.holds(|n| *n == 1), "{act:?}");
    fs::write(root_live.join("run-release"), "go").unwrap();
    wait_for(|| !cli_live.has_live_run());
    let act = cli_live.activity(&req_live).unwrap();
    assert!(act.running.holds(|n| *n == 0), "{act:?}");

    // Mend 5: a running subagent whose parent's row is missing probes the named parent's lock,
    // and leaves activity unknown (never zero) when ancestry cannot be followed.
    let a_orphan = setup("normal", false);
    let root_o = &a_orphan.scene.root;
    let cli_o_home = root_o.join(".gemini/antigravity-cli");
    let sums_o = App::writer(cli_o_home.join("conversation_summaries.db"));
    let missing_parent = app::id(42);
    let mut orphan = Talk::new(43, &[(EVENING - 40.0, None)]);
    orphan.over = json!({
        "app_data_dir":"antigravity-cli",
        "parent_conversation_id": missing_parent.as_str(),
        "nesting_depth": 1,
        "status":"CASCADE_RUN_STATUS_RUNNING"
    });
    a_orphan.put_summary(&sums_o, &orphan);
    let parent_lock = cli_o_home.join(format!("presence/{missing_parent}.lock"));
    fs::write(&parent_lock, []).unwrap();

    let p_o = fake(root_o);
    let cli_o = open_cli(&p_o, &CLOCK, &|_| true);
    let req_o = ActivityRequest {
        scope: cli_o.scope().clone(),
        since_boot: time(booted),
        own: vec![],
    };
    // While the named missing parent's lock IS held, the orphan subagent counts as running (1).
    let o_ready = root_o.join("orphan-ready");
    let o_release = root_o.join("orphan-release");
    let mut o_holder = Command::new(env!("CARGO_BIN_EXE_standin"))
        .args([
            "hold-lock",
            parent_lock.to_str().unwrap(),
            o_ready.to_str().unwrap(),
            o_release.to_str().unwrap(),
        ])
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
    wait_for(|| o_ready.exists());
    let act = cli_o.activity(&req_o).unwrap();
    assert!(act.running.holds(|n| *n == 1), "{act:?}");

    // Once the parent lock is free, missing parent row means ancestry cannot be followed -> unknown, never 0.
    fs::write(&o_release, "go").unwrap();
    wait_for(|| o_holder.try_wait().unwrap().is_some());
    let act = cli_o.activity(&req_o).unwrap();
    assert_eq!(
        act.running.why_unknown().map(|r| r.as_str()),
        Some("lock_unknown"),
        "{act:?}"
    );
}

#[test]
fn model_lister_caches_backs_off_and_deduplicates_concurrent_callers() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let clock = MoveClock::new(10_000.0);
    let lister = ModelLister::new(&p, &clock);

    // Before first fetch: fresh and list_models(refresh=false) never spawn.
    assert_eq!(lister.fresh(None), Err(ListingProblem::Unavailable));
    assert_eq!(ListingProblem::Unavailable.as_str(), "listing_unavailable");
    assert_eq!(ListingProblem::Stale.as_str(), "listing_stale");
    assert_eq!(
        lister.list_models(None, false),
        Err(ListingProblem::Unavailable)
    );
    assert!(!root.join("model-calls").exists());

    // First refresh fetches once and caches for 600 s.
    let list = lister.list_models(None, true).unwrap();
    assert_eq!(list.taken_at, 10_000.0);
    assert_eq!(
        list.models.get("claude-sample").map(String::as_str),
        Some("Claude Sample")
    );
    assert_eq!(
        list.models.get("gemini-4-hydrogen-low").map(String::as_str),
        Some("Gemini 4 Low")
    );
    assert!(!list.models.contains_key("other-model"));
    assert_eq!(lister.name("claude-sample"), "Claude Sample");
    assert_eq!(lister.name("unlisted"), "unlisted");
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 1);

    // Within 600 s and minor clock jitter (-0.5 s): stays fresh without spawning.
    clock.set(10_600.0);
    assert!(lister.fresh(None).is_ok());
    assert!(lister.list_models(None, true).is_ok());
    clock.set(9_999.5);
    assert!(lister.fresh(None).is_ok());
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 1);

    // Clock back > 1 s makes listing stale without spawning.
    assert_eq!(lister.fresh(Some(9_998.5)), Err(ListingProblem::Stale));
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 1);

    // Past 600 s: stale, failure backs off for 300 s.
    fs::write(root.join("mode"), "models-fail").unwrap();
    clock.set(10_601.0);
    assert_eq!(lister.fresh(None), Err(ListingProblem::Stale));
    assert_eq!(lister.list_models(None, true), Err(ListingProblem::Stale));
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 2);

    clock.set(10_900.0); // 299 s after failure -> still backed off
    assert_eq!(lister.list_models(None, true), Err(ListingProblem::Stale));
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 2);

    fs::write(root.join("mode"), "models-updated").unwrap();
    clock.set(10_901.0); // 300 s after failure -> retries and updates cache
    let updated = lister.list_models(None, true).unwrap();
    assert!(updated.models.contains_key("claude-next"));
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 3);

    // Two concurrent callers on a cold lister start ONE program, not two; fresh() does not block.
    fs::remove_file(root.join("model-calls")).unwrap();
    fs::write(root.join("mode"), "models-pause").unwrap();
    let shared = ModelLister::new(&p, &clock);
    thread::scope(|s| {
        let t1 = s.spawn(|| shared.list_models(None, true));
        let t2 = s.spawn(|| shared.list_models(None, true));
        wait_for(|| root.join("model-calls").exists());
        assert_eq!(shared.fresh(None), Err(ListingProblem::Unavailable));
        fs::write(root.join("models-resume"), "go").unwrap();
        let r1 = t1.join().unwrap().unwrap();
        let r2 = t2.join().unwrap().unwrap();
        assert_eq!(r1.models, r2.models);
    });
    assert_eq!(fs::read(root.join("model-calls")).unwrap(), b"m");
}
