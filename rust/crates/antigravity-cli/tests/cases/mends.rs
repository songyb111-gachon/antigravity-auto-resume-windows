use super::locks_and_activity::open_cli;
use super::process_handle::{ProcHandle, assert_no_byte_written};
use super::*;
use antigravity_io::clock::Clock;
use app_contract::error::{Coverage, Found};
use app_contract::model::{Choice, Look as ModelLook, Return, Selected, Target, When};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

pub(super) struct DualClock {
    wall: AtomicU64,
    steady_ms: AtomicU64,
}
impl DualClock {
    pub(super) fn new(at: f64) -> Self {
        Self {
            wall: AtomicU64::new(at.to_bits()),
            steady_ms: AtomicU64::new(0),
        }
    }
    pub(super) fn advance(&self, seconds: f64) {
        let cur = f64::from_bits(self.wall.load(Ordering::Acquire));
        self.wall
            .store((cur + seconds).to_bits(), Ordering::Release);
        self.steady_ms
            .fetch_add((seconds * 1000.0) as u64, Ordering::AcqRel);
    }
}
impl Clock for DualClock {
    fn wall(&self) -> f64 {
        f64::from_bits(self.wall.load(Ordering::Acquire))
    }
    fn steady(&self) -> Duration {
        Duration::from_millis(self.steady_ms.load(Ordering::Acquire))
    }
    fn sleep(&self, _: Duration) {}
}

fn quota_key(pool: &'static str) -> QuotaKey {
    QuotaKey {
        pool: PoolId::lit(pool),
        owner: Answer::of(None, "unbound"),
    }
}

fn account_ref() -> AccountRef {
    let mut ids = *tables::SPEC.identities;
    ids.account = Some(Form::Hex(2));
    ids.account(&["aa"]).unwrap()
}

fn select_claude(check: &Check, owner: &AccountRef, minimum: u8, now: f64) -> Selected {
    let choice = Choice {
        conversation: check.conversation.clone(),
        stop: check.stop.clone(),
        account: owner.clone(),
        original: app::GEMINI.to_owned(),
        from: PoolId::lit("gemini"),
        target: Target::Named {
            id: app::CLAUDE.to_owned(),
            pool: PoolId::lit("claude_gpt"),
            minimum,
        },
        when: When::Limit,
        after: Return::Stay,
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
        current: Answer::Known(app::GEMINI),
        supported: Answer::Known(true),
        listed_at: Answer::Known(time(now)),
        usage: &usage,
        windows: &windows,
        stopped_at: time(EVENING + 2.0),
        now: time(now),
    };
    Selected::new(&look).unwrap()
}

/// Mend 1 & Mend 2:
/// - `stop()` kills a prepared child before `write_once`, and `write_once` writes 0 bytes and says `Refused`.
/// - `stop()` during `write_once` gives `Unknown`, and a second `write_once` on a clone keeps `Unknown` (never `Refused`).
/// - `write_once` on an unknown `Prepared` gives `Unknown`.
#[test]
fn mend1_and_2_stop_prepared_and_repeat_unclear_write() {
    // Part A: stop() while prepared (before write_once) kills the child and refuses with 0 bytes written.
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let (_, prepared) = prepare(&cli).unwrap();
    let wire = body(&prepared).0;
    let proc_handle = ProcHandle::from_pid_file(&root.join("prepared-pid"));
    proc_handle.assert_alive();
    cli.stop();
    proc_handle.assert_exited();
    assert_eq!(
        cli.write_once(prepared.clone(), wire.as_bytes()),
        RunAnswer::Refused
    );
    // Repeat on a proved-refused preparation keeps Refused; 0 bytes reached stdin.
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Refused
    );
    assert_no_byte_written(root, "stop_before_write");

    // Part B: stop() during write_once gives Unknown, and repeat on clone keeps Unknown (never Refused).
    let a2 = setup("during-write", false);
    let root2 = &a2.scene.root;
    let p2 = fake(root2);
    let cli2 = open_cli(&p2, &CLOCK, &|_| true);
    let (_, prep2) = prepare(&cli2).unwrap();
    let wire2 = body(&prep2).0;
    let handle = cli2.stop_handle();
    let partial = root2.join("partial");
    let stopper = thread::spawn(move || {
        wait_for(|| partial.exists());
        handle.stop();
    });
    let first = cli2.write_once(prep2.clone(), wire2.as_bytes());
    stopper.join().unwrap();
    assert_eq!(first, RunAnswer::Unknown);
    assert!(root2.join("received-byte").exists());
    assert_eq!(
        cli2.write_once(prep2.clone(), wire2.as_bytes()),
        RunAnswer::Unknown
    );
    // Unknown Prepared passed to another Cli also returns Unknown (never Refused).
    assert_eq!(cli.write_once(prep2, wire2.as_bytes()), RunAnswer::Unknown);
}

/// Mend 3: when a later successful reading exists (from Cli::usage), last look uses it and refuses if spent or low.
#[test]
fn mend3_last_look_uses_latest_successful_reading() {
    // Part A: blocked-pool send refused when a later Cli::usage shows Gemini spent.
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let (_, prepared) = prepare(&cli).unwrap();
    let wire = body(&prepared).0;
    fs::write(root.join("mode"), "empty").unwrap();
    let u = cli.usage(cli.scope(), &quota_key("gemini")).unwrap();
    assert!(u.live.holds(|l| !l.windows.is_empty()));
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Refused
    );
    assert_no_byte_written(root, "later_reading_spent");

    // Part B: chosen-model send refused when a later Cli::usage shows Claude below requested room (5% < 15%).
    let a2 = setup("claude-ready", false);
    let root2 = &a2.scene.root;
    let p2 = fake(root2);
    let cli2 = open_cli(&p2, &CLOCK, &|_| true);
    let mut check = cli2.check(&[request(&cli2, 1)]).pop().unwrap().unwrap();
    let occ = cli2
        .scan(cli2.scope(), time(0.))
        .unwrap()
        .items
        .into_iter()
        .find_map(|s| match s.look {
            Look::Failure(f) => Some(f.occurrence),
            _ => None,
        })
        .unwrap();
    let owner = account_ref();
    check.account = Answer::Known(owner.clone());
    let sel = select_claude(&check, &owner, 15, NOW);
    let proof = Proof::Marker(marker());
    let cli_route = route();
    let prep2 = cli2
        .prepare_model(
            &PrepareRequest {
                check: &check,
                cause: Cause::Stop(&occ),
                route: &cli_route,
                proof: &proof,
                reserved_at: time(NOW),
                not_before: time(NOW),
                now: time(NOW),
            },
            &sel,
        )
        .unwrap();
    let wire2 = body(&prep2).0;
    fs::write(root2.join("mode"), "claude-low").unwrap();
    let _ = cli2.usage(cli2.scope(), &quota_key("claude_gpt")).unwrap();
    assert_eq!(cli2.write_once(prep2, wire2.as_bytes()), RunAnswer::Refused);
    assert_no_byte_written(root2, "later_reading_below_room");
}

/// Mend 4: a 28-second `agy usage` + 18-second init still sends (launch clock starts after usage);
/// a 46-second init refuses with 0 bytes written.
#[test]
fn mend4_slow_usage_does_not_eat_launch_clock() {
    // 28 s usage + 18 s init = 46 s total, 18 s launch (< 45 s) -> succeeds!
    let a = setup("usage-pause", false);
    let root = &a.scene.root;
    let p = fake(root);
    let clock = Arc::new(DualClock::new(NOW));
    let cli = open_cli(&p, clock.as_ref(), &|_| true);
    let clock_bg = Arc::clone(&clock);
    let root_bg = root.clone();
    let driver = thread::spawn(move || {
        wait_for(|| root_bg.join("usage-started").exists());
        clock_bg.advance(28.0);
        fs::write(root_bg.join("usage-resume"), "go").unwrap();
        wait_for(|| root_bg.join("init-started").exists());
        clock_bg.advance(18.0);
        fs::write(root_bg.join("init-resume"), "go").unwrap();
    });
    let (occ, prepared) = prepare(&cli).expect("28s usage + 18s init must succeed");
    driver.join().unwrap();
    let (wire, msg) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.proven(&occ, &marker()).holds(|yes| *yes));
    assert_eq!(fs::read_to_string(root.join("received")).unwrap(), msg);

    // 46 s init alone (> 45 s launch limit) -> refused, 0 bytes written!
    let a2 = setup("usage-pause", false);
    let root2 = &a2.scene.root;
    let p2 = fake(root2);
    let clock2 = Arc::new(DualClock::new(NOW));
    let cli2 = open_cli(&p2, clock2.as_ref(), &|_| true);
    let clock2_bg = Arc::clone(&clock2);
    let root2_bg = root2.clone();
    let driver2 = thread::spawn(move || {
        wait_for(|| root2_bg.join("usage-started").exists());
        clock2_bg.advance(5.0);
        fs::write(root2_bg.join("usage-resume"), "go").unwrap();
        wait_for(|| root2_bg.join("init-started").exists());
        clock2_bg.advance(46.0);
        fs::write(root2_bg.join("init-resume"), "go").unwrap();
    });
    assert!(prepare(&cli2).is_none());
    driver2.join().unwrap();
    assert_no_byte_written(root2, "launch_over_45s");
}

/// Mend 6: listed conversations without a steps file (or absent desktop summaries) allow sending;
/// corrupt desktop and CLI databases are refused and told apart by coverage reason.
#[test]
fn mend6_missing_steps_allow_send_and_unread_stores_distinguished() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let cli_home = root.join(".gemini/antigravity-cli");
    let desktop_home = root.join(".gemini/antigravity");

    // 1. Add an unbegun CLI conversation (no .db) and an unbegun desktop conversation (no .db).
    let cli_sums = App::writer(cli_home.join("conversation_summaries.db"));
    let mut cli_empty = Talk::new(20, &[(EVENING - 100.0, None)]);
    cli_empty.over = json!({"app_data_dir":"antigravity-cli"});
    a.put_summary(&cli_sums, &cli_empty);
    let desk_sums = App::writer(desktop_home.join("conversation_summaries.db"));
    desk_sums
        .execute(
            "INSERT INTO conversation_summaries(conversation_id,parent_conversation_id,nesting_depth,status,step_count,last_user_input_step_index,not_fully_idle,killed) VALUES(?1,'',0,'CASCADE_RUN_STATUS_IDLE',0,-1,0,0)",
            [app::id(21).as_str()],
        )
        .unwrap();

    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let u = cli.usage(cli.scope(), &quota_key("gemini")).unwrap();
    assert_eq!(u.last_stop.coverage, Coverage::Whole);
    let (_, prepared) = prepare(&cli).expect("missing steps files must not block send");
    cli.drop_prepared(prepared);

    // 2. Corrupt desktop steps DB -> Partial("unknown_desktop_stops") and refuses send.
    fs::write(
        desktop_home.join(format!("conversations/{}.db", app::id(21))),
        b"corrupt",
    )
    .unwrap();
    let u_desk = cli.usage(cli.scope(), &quota_key("gemini")).unwrap();
    assert!(
        matches!(u_desk.last_stop.coverage, Coverage::Partial(r) if r.as_str() == "unknown_desktop_stops"),
        "{:?}",
        u_desk.last_stop.coverage
    );
    assert!(prepare(&cli).is_none());
    fs::remove_file(desktop_home.join(format!("conversations/{}.db", app::id(21)))).unwrap();

    // 3. Corrupt CLI steps DB -> Partial("unknown_cli_stops") and refuses send.
    fs::write(
        cli_home.join(format!("conversations/{}.db", cli_empty.id)),
        b"corrupt",
    )
    .unwrap();
    let u_cli = cli.usage(cli.scope(), &quota_key("gemini")).unwrap();
    assert!(
        matches!(u_cli.last_stop.coverage, Coverage::Partial(r) if r.as_str() == "unknown_cli_stops"),
        "{:?}",
        u_cli.last_stop.coverage
    );
    assert!(prepare(&cli).is_none());
    fs::remove_file(cli_home.join(format!("conversations/{}.db", cli_empty.id))).unwrap();

    // 4. Absent desktop summaries DB -> Whole and allows send.
    drop(desk_sums);
    let _ = fs::remove_file(desktop_home.join("conversation_summaries.db-wal"));
    let _ = fs::remove_file(desktop_home.join("conversation_summaries.db-shm"));
    fs::remove_file(desktop_home.join("conversation_summaries.db")).unwrap();
    let u_nodesk = cli.usage(cli.scope(), &quota_key("gemini")).unwrap();
    assert_eq!(u_nodesk.last_stop.coverage, Coverage::Whole);
    let (_, prepared) = prepare(&cli).expect("missing desktop summaries must not block send");
    cli.drop_prepared(prepared);
}
