use super::locks_and_activity::open_cli;
use super::process_handle::assert_no_byte_written;
use super::*;
use antigravity_cli::ModelLister;
use antigravity_io::clock::Clock;
use app_antigravity::{
    errors::Pool,
    switching::{
        Decision, Facts, FreshListing, Listed, Picks, RecheckFacts, ReturnMode, Why, decide,
        recheck,
    },
};
use app_contract::error::Found;
use app_contract::model::{Choice, Look as ModelLook, Return, Selected, Target, When};
use std::io::Write as _;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
};

struct MoveClock(AtomicU64);
impl MoveClock {
    fn new(at: f64) -> Self {
        Self(AtomicU64::new(at.to_bits()))
    }
    fn set(&self, at: f64) {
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

/// Replace `agy.exe` in place (safe even while a prior child holds the old image via rename)
/// with a distinct PE overlay so both file size and write time change.
fn replace_standin(root: &Path, tag: &[u8], generation: u32) {
    let bin = root.join("agy/bin");
    let target = bin.join("agy.exe");
    let staged = bin.join(format!("agy.new.{generation}.exe"));
    let backup = bin.join(format!("agy.old.{generation}.exe"));
    fs::copy(env!("CARGO_BIN_EXE_standin"), &staged).unwrap();
    let mut f = fs::OpenOptions::new().append(true).open(&staged).unwrap();
    f.write_all(tag).unwrap();
    f.sync_all().unwrap();
    drop(f);
    fs::rename(&target, &backup).unwrap();
    fs::rename(&staged, &target).unwrap();
}

fn counted_program(root: &Path, allow: Arc<AtomicBool>, calls: Arc<AtomicUsize>) -> Program {
    let expected = root.join("agy/bin/agy.exe");
    Program::locate(root, "", root, &root.join("product"), move |path, _| {
        calls.fetch_add(1, Ordering::AcqRel);
        path == expected && allow.load(Ordering::Acquire)
    })
    .unwrap()
}

#[test]
fn agy_replaced_between_prepare_and_send_is_refused() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let allow = Arc::new(AtomicBool::new(true));
    let approve_calls = Arc::new(AtomicUsize::new(0));
    let p = counted_program(root, Arc::clone(&allow), Arc::clone(&approve_calls));
    let cli = open_cli(&p, &CLOCK, &|_| true);

    assert_eq!(approve_calls.load(Ordering::Acquire), 1);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 1);

    let (_, prepared) = prepare(&cli).unwrap();
    let wire = body(&prepared).0;
    assert_eq!(approve_calls.load(Ordering::Acquire), 1);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 1);

    // Replace agy.exe with another valid, approved stand-in while the prepared child is alive.
    replace_standin(root, b"replacement-v2!!", 1);

    // The send prepared before the replacement MUST be refused with 0 bytes written,
    // and signature approval + --version MUST be read anew.
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Refused
    );
    assert_no_byte_written(root, "replaced_between_prepare_and_send");
    assert_eq!(approve_calls.load(Ordering::Acquire), 2);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 2);

    // A fresh prepare against the newly approved binary succeeds and delivers once.
    let (stop, prep2) = prepare(&cli).unwrap();
    let (wire2, msg2) = body(&prep2);
    assert_eq!(cli.write_once(prep2, wire2.as_bytes()), RunAnswer::Accepted);
    wait_for(|| cli.proven(&stop, &marker()).holds(|yes| *yes));
    assert_eq!(fs::read_to_string(root.join("received")).unwrap(), msg2);
    // Unchanged since the replacement check: no redundant approve or --version calls.
    assert_eq!(approve_calls.load(Ordering::Acquire), 2);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 2);
}

#[test]
fn agy_replaced_between_readings_rechecks_signature_and_version() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let allow = Arc::new(AtomicBool::new(true));
    let approve_calls = Arc::new(AtomicUsize::new(0));
    let p = counted_program(root, Arc::clone(&allow), Arc::clone(&approve_calls));

    // Reading 1 & 2 against unchanged binary: approve stays at 1, no --version yet.
    let r1 = p.ask(time(NOW), Duration::from_secs(30));
    assert_eq!(r1.pools().gemini.available, Some(true));
    assert_eq!(approve_calls.load(Ordering::Acquire), 1);
    assert!(!root.join("version-calls").exists());

    let r2 = p.ask(time(NOW + 1.0), Duration::from_secs(30));
    assert_eq!(r2.pools().gemini.available, Some(true));
    assert_eq!(approve_calls.load(Ordering::Acquire), 1);
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 2);

    // Replace binary between two readings (approved): signature AND --version are read anew.
    replace_standin(root, b"reading-v2-extra", 1);
    fs::write(root.join("mode"), "both-ready").unwrap();
    let r3 = p.ask(time(NOW + 2.0), Duration::from_secs(30));
    assert_eq!(r3.pools().gemini.available, Some(true));
    assert_eq!(r3.pools().claude_gpt.available, Some(true));
    assert_eq!(approve_calls.load(Ordering::Acquire), 2);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 1);
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 3);

    // Replace with an older version (1.6.0): probe sees incompatible and prepare refuses.
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let inst = cli.discover().unwrap().items.pop().unwrap();
    let ok_probe = cli.probe(&inst, &route().id).unwrap();
    assert!(ok_probe.evidence[0].1.holds(|yes| *yes));

    fs::write(root.join("mode"), "old").unwrap();
    replace_standin(root, b"reading-v3-downgrade-old", 2);
    let old_probe = cli.probe(&inst, &route().id).unwrap();
    assert!(old_probe.evidence[0].1.holds(|yes| !*yes));
    assert!(prepare(&cli).is_none());
    assert_eq!(approve_calls.load(Ordering::Acquire), 3);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 2);

    // Replace with an unapproved binary: signature check rejects and neither --version nor usage runs.
    allow.store(false, Ordering::Release);
    replace_standin(root, b"reading-v4-unsigned-replacement!", 3);
    let r4 = p.ask(time(NOW + 3.0), Duration::from_secs(30));
    assert_eq!(r4.pools().gemini.available, None);
    assert_eq!(r4.pools().gemini.reason, QuotaReason::AgyFailed);
    assert_eq!(approve_calls.load(Ordering::Acquire), 4);
    assert_eq!(fs::read(root.join("version-calls")).unwrap().len(), 2);
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 3);
}

#[test]
fn live_quota_caches_300s_handles_backwards_clock_and_send_asks_anew() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let clock = MoveClock::new(NOW);
    let cli = open_cli(&p, &clock, &|_| true);

    // Cold look with refresh=false returns None and never starts agy.
    assert!(cli.live_quota(None, false).is_none());
    assert!(!root.join("calls").exists());

    // First refresh starts agy once and caches for 300 s.
    let q1 = cli.live_quota(None, true).unwrap();
    assert_eq!(q1.age, Some(0.0));
    assert_eq!(q1.read_at, time(NOW));
    assert_eq!(q1.reading.pools().gemini.available, Some(true));
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 1);

    // Within 300 s: both refresh=false and refresh=true reuse the cached reading and report its age.
    clock.set(NOW + 120.0);
    let q2 = cli.live_quota(None, false).unwrap();
    assert_eq!(q2.age, Some(120.0));
    let q3 = cli.live_quota(None, true).unwrap();
    assert_eq!(q3.age, Some(120.0));
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 1);

    // Exactly at 300 s: still valid for default window, too old for longest=60 s.
    clock.set(NOW + 300.0);
    assert_eq!(cli.live_quota(None, false).unwrap().age, Some(300.0));
    assert!(cli.live_quota(Some(60.0), false).is_none());
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 1);

    // Refresh with longest=60 s asks anew.
    let q4 = cli.live_quota(Some(60.0), true).unwrap();
    assert_eq!(q4.age, Some(0.0));
    assert_eq!(q4.read_at, time(NOW + 300.0));
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 2);

    // Past 300 s (NOW + 601.0): refresh=false treats it as old and starts nothing.
    clock.set(NOW + 601.0);
    assert!(cli.live_quota(None, false).is_none());
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 2);

    // Backwards clock (NOW + 299.0 < read_at NOW + 300.0): refresh=false returns None without spawning,
    // and refresh=true asks anew and replaces the future-stamped entry.
    clock.set(NOW + 299.0);
    assert!(cli.live_quota(None, false).is_none());
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 2);
    let q5 = cli.live_quota(None, true).unwrap();
    assert_eq!(q5.age, Some(0.0));
    assert_eq!(q5.read_at, time(NOW + 299.0));
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 3);
    clock.set(NOW + 300.5);
    assert_eq!(cli.live_quota(None, false).unwrap().age, Some(1.5));

    // Send path ALWAYS asks agy anew even when a 1.5 s-old cached reading is warm.
    let check = cli
        .check(&[CheckRequest {
            conversation: Conversation::new(cli.scope().clone(), app::id(1)).unwrap(),
            stop: app::anchor(&app::id(1), 3),
            not_older_than: time(NOW + 300.5),
        }])
        .pop()
        .unwrap()
        .unwrap();
    let occ = cli
        .scan(cli.scope(), time(0.))
        .unwrap()
        .items
        .into_iter()
        .find_map(|s| match s.look {
            Look::Failure(f) => Some(f.occurrence),
            _ => None,
        })
        .unwrap();
    let now = time(NOW + 300.5);
    let prep = cli
        .prepare(&PrepareRequest {
            check: &check,
            cause: Cause::Stop(&occ),
            route: &route(),
            proof: &Proof::Marker(marker()),
            reserved_at: now,
            not_before: now,
            now,
        })
        .unwrap();
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 4);
    cli.drop_prepared(prep);
}

#[test]
fn switching_offer_through_selected_and_cli_send_enforces_paid_use_guard() {
    let a = setup("claude-ready", false);
    let root = &a.scene.root;
    let p = fake(root);
    let clock = MoveClock::new(NOW);
    let cli = open_cli(&p, &clock, &|_| true);
    let lister = ModelLister::new(&p, &clock);

    let live = cli.live_quota(None, true).unwrap();
    let picks = Picks {
        to_claude: Some(app::CLAUDE),
        to_gemini: Some(app::GEMINI),
    };
    let make_facts = |credits_safe| Facts {
        model_due: false,
        blocked_pool: Pool::Gemini,
        conversation_model: Some(app::GEMINI),
        model_before_ours: None,
        ours: &[],
        primary_home: false,
        relay_takes_model: None,
        credits_safe,
        live_reading: Some(live.reading.pools()),
        reading_at: Some(live.read_at.seconds()),
        stop_at: Some(EVENING + 2.0),
        now: NOW,
        min_percent: Some(15),
        return_mode: ReturnMode::Back,
        picks,
        active: None,
    };

    // Uncertain or unsafe paid use defers before listing.
    let mut lister_called = false;
    assert_eq!(
        decide(&make_facts(None), |_| {
            lister_called = true;
            Listed::Present
        }),
        Decision::Defer {
            why: Some(Why::AiCreditsNotSafe),
            mark_returned: false,
        }
    );
    assert!(!lister_called);
    assert!(!root.join("model-calls").exists());

    // With credits_safe = Some(true), decide asks ModelLister and offers claude-sample.
    let Decision::Offer(offer) = decide(&make_facts(Some(true)), |model| {
        match lister.list_models(Some(NOW), true) {
            Ok(list) if list.models.contains_key(model) => Listed::Present,
            Ok(_) => Listed::Absent,
            Err(antigravity_cli::ListingProblem::Unavailable) => Listed::Unavailable,
            Err(antigravity_cli::ListingProblem::Stale) => Listed::Stale,
        }
    }) else {
        panic!("expected Offer");
    };
    assert_eq!(offer.model, app::CLAUDE);
    assert_eq!(offer.pool, Pool::ClaudeGpt);
    assert!(offer.early);
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 1);

    // Build app_contract::model::Selected from the Offer; paid use must be Excluded.
    let mut check = cli.check(&[request(&cli, 1)]).pop().unwrap().unwrap();
    let occ = cli
        .scan(cli.scope(), time(0.))
        .unwrap()
        .items
        .into_iter()
        .find_map(|s| match s.look {
            Look::Failure(f) => Some(f.occurrence),
            _ => None,
        })
        .unwrap();
    let mut ids = *tables::SPEC.identities;
    ids.account = Some(Form::Hex(2));
    let owner = ids.account(&["aa"]).unwrap();
    check.account = Answer::Known(owner.clone());
    let choice = Choice {
        conversation: check.conversation.clone(),
        stop: check.stop.clone(),
        account: owner.clone(),
        original: offer.from_model.clone().unwrap(),
        from: PoolId::lit("gemini"),
        target: Target::Named {
            id: offer.model.clone(),
            pool: PoolId::lit("claude_gpt"),
            minimum: offer.minimum,
        },
        after: Return::NextRecovery,
        when: When::Limit,
    };
    let windows = [WindowId::lit("5h"), WindowId::lit("weekly")];
    let make_usage = |paid| Usage {
        quota: QuotaKey {
            owner: Answer::Known(owner.clone()),
            pool: PoolId::lit("claude_gpt"),
        },
        live: Answer::Known(Live {
            read_at: live.read_at,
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
        paid,
    };
    let try_select = |usage: &Usage| {
        Selected::new(&ModelLook {
            choice: &choice,
            armed: Answer::Known(true),
            matches_stop: Answer::Known(true),
            current: Answer::Known(app::GEMINI),
            supported: Answer::Known(true),
            listed_at: Answer::Known(time(NOW)),
            usage,
            windows: &windows,
            stopped_at: time(EVENING + 2.0),
            now: time(NOW),
        })
    };
    assert!(try_select(&make_usage(Answer::of(None, "unknown"))).is_none());
    assert!(try_select(&make_usage(Answer::Known(PaidUse::Possible))).is_none());
    let excluded_usage = make_usage(Answer::Known(PaidUse::Excluded));
    let selected = try_select(&excluded_usage).unwrap();

    // Launch-guard recheck uses cached fresh listing (never spawns agy models again).
    let fresh = lister.fresh(Some(NOW)).unwrap();
    assert!(recheck(&RecheckFacts {
        armed: Some(true),
        credits_safe: Some(true),
        from_pool: offer.from_pool,
        target_pool: offer.pool,
        model: &offer.model,
        returning: offer.returning,
        return_mode: Some(ReturnMode::Back),
        active: None,
        picks,
        fresh_listing: Some(FreshListing {
            taken_at: fresh.taken_at,
            models: &fresh.models,
        }),
        now: NOW,
    }));
    assert_eq!(fs::read(root.join("model-calls")).unwrap().len(), 1);

    // Send through Cli::prepare_model + write_once and verify delivery on the switched model.
    let proof = Proof::Marker(marker());
    let cli_route = route();
    let prepared = cli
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
            &selected,
        )
        .unwrap();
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
