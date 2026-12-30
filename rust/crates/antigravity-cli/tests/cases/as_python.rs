//! Where a run of `agy` is opened, refused and left behind as `cli_backend.py` does it.
use super::crash::{exit, worker};
use super::locks_and_activity::open_cli;
use super::mends::DualClock;
use super::model_and_hours::write_cli_talk;
use super::process_handle::assert_no_byte_written;
use super::*;

fn cli_home(root: &Path) -> PathBuf {
    root.join(".gemini/antigravity-cli")
}
/// Another conversation of `agy`'s that stopped at `at` and says it comes back at `reset`.
fn other_stop(a: &App, number: u32, at: f64, error: app::Error) -> Talk {
    let root = &a.scene.root;
    let mut talk = Talk::new(number, &[(at, Some(error))]);
    talk.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    write_cli_talk(a, &cli_home(root), &talk);
    talk
}
fn refusal(cli: &Cli) -> String {
    let fault = try_prepare(cli, marker()).unwrap().err().unwrap();
    fault.reason.as_str().to_owned()
}
fn settings_files(root: &Path) -> Vec<String> {
    let all = fs::read_dir(root.join("product")).unwrap().flatten();
    all.map(|e| e.file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect()
}

#[test]
fn the_newest_stop_of_the_pool_says_when_it_comes_back() {
    let week = NOW + 4.0 * 86400.0;
    // An older stop at the weekly limit, which was given back early: the newer stop counts.
    let a = setup("normal", false);
    other_stop(
        &a,
        2,
        EVENING - 86400.0,
        app::Error::Limit(app::GEMINI, week),
    );
    let p = fake(&a.scene.root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    let (_, prepared) = prepare(&cli).expect("an older stop holds nothing");
    cli.drop_prepared(prepared);

    // A newer one that is still ahead holds the pool.
    let a = setup("normal", false);
    other_stop(&a, 2, EVENING + 600.0, app::Error::Limit(app::GEMINI, week));
    let p = fake(&a.scene.root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    assert!(prepare(&cli).is_none());
    assert!(!a.scene.root.join("starts").exists());
}

#[test]
fn a_stop_without_a_time_holds_only_until_its_own_reset() {
    for (reset, opens) in [(EVENING - 3600.0, true), (NOW + 3600.0, false)] {
        let a = setup("normal", false);
        let root = &a.scene.root;
        let limit = app::Error::Limit(app::GEMINI, reset);
        let talk = other_stop(&a, 2, EVENING - 86400.0, limit);
        let db = App::writer(cli_home(root).join(format!("conversations/{}.db", talk.id)));
        let mut payload = talk.steps[1].payload().unwrap();
        let said = b"quotaResetDelay";
        let at = payload
            .windows(said.len())
            .position(|part| part == said)
            .unwrap();
        payload[at + 5] = b'X';
        db.execute(
            "UPDATE steps SET step_payload = ?1, metadata = NULL WHERE idx = 1",
            [payload],
        )
        .unwrap();
        let p = fake(root);
        let cli = open_cli(&p, &CLOCK, &|_| true);
        let key = QuotaKey {
            pool: PoolId::lit("gemini"),
            owner: Answer::of(None, "not_said"),
        };
        let told = cli.usage(cli.scope(), &key).unwrap().last_stop.items;
        assert!(told[0].stopped_at.why_unknown().is_some());
        assert_eq!(prepare(&cli).is_some(), opens, "{reset}");
    }
}

#[test]
fn a_retry_stamp_from_the_future_or_a_torn_one_heals() {
    let a = setup("exit", false);
    let root = &a.scene.root;
    let p = fake(root);
    let limit = Duration::from_secs(30);
    let available = |at: f64| p.ask(time(at), limit).pools().gemini.available;
    assert_eq!(available(NOW + 365.0 * 86400.0), None);
    fs::write(root.join("mode"), "normal").unwrap();
    assert_eq!(available(NOW), Some(true), "the clock was set right");
    for torn in [vec![1; 3], vec![1; 20], f64::NAN.to_le_bytes().to_vec()] {
        fs::write(root.join("product/usage.guard"), &torn).unwrap();
        assert_eq!(available(NOW), Some(true), "{torn:?}");
        assert_eq!(fs::read(root.join("product/usage.guard")).unwrap(), b"");
    }
}

#[test]
fn the_child_gets_the_persons_environment() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    fs::write(root.join("wants-env"), []).unwrap();
    assert_eq!(exit(&mut worker(root, "ask")), 41);
    assert_eq!(exit(&mut worker(root, "proof")), 44);
    assert!(root.join("received").exists());
}

#[test]
fn a_run_that_came_up_wrong_is_told_from_one_never_tried() {
    for (mode, reason) in [
        ("early", "cli_run_refused"),
        ("wrong", "cli_run_refused"),
        ("model", "cli_run_refused"),
        ("held", "queue_consent_refused"),
        ("empty", "queue_consent_refused"),
        ("old", "queue_consent_refused"),
    ] {
        let a = setup(mode, false);
        let p = fake(&a.scene.root);
        let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
        assert_eq!(refusal(&cli), reason, "{mode}");
        assert_no_byte_written(&a.scene.root, mode);
    }
    let a = setup("normal", false);
    let p = fake(&a.scene.root);
    let cli = open_cli(&p, &CLOCK, &|_| false);
    assert_eq!(refusal(&cli), "queue_consent_refused");

    // Too late for a run that is up: it was started, so it counts. A guard that says no comes first.
    for (allowed, answer) in [(true, RunAnswer::NoRun), (false, RunAnswer::Refused)] {
        let a = setup("normal", false);
        let p = fake(&a.scene.root);
        let clock = DualClock::new(NOW);
        let open = std::cell::Cell::new(true);
        let guard = |_: &Occurrence| open.get();
        let cli = open_cli(&p, &clock, &guard);
        let (_, prepared) = prepare(&cli).unwrap();
        let wire = body(&prepared).0;
        clock.advance(46.0);
        open.set(allowed);
        assert_eq!(cli.write_once(prepared, wire.as_bytes()), answer);
        assert_no_byte_written(&a.scene.root, "late");
    }
}

#[test]
fn one_settings_file_serves_every_run() {
    let a = setup("wrong", false);
    let root = &a.scene.root;
    let p = fake(root);
    let cli = open_cli(&p, &CLOCK, &|_| true);
    assert!(prepare(&cli).is_none());
    assert!(prepare(&cli).is_none());
    assert_eq!(settings_files(root), ["cli-run-settings.json"]);
    // What stands there from before is never what a run gets.
    fs::write(
        root.join("product/cli-run-settings.json"),
        "{\"useG1Credits\":true,\"toolPermission\":\"request-review\",\"more\":\"and longer\"}",
    )
    .unwrap();
    fs::write(root.join("mode"), "normal").unwrap();
    let (stop, prepared) = prepare(&cli).unwrap();
    let wire = body(&prepared).0;
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.proven(&stop, &marker()).holds(|yes| *yes));
    assert_eq!(settings_files(root), ["cli-run-settings.json"]);
}

#[test]
fn a_stop_of_agys_that_is_no_limit_is_passed_over() {
    let a = setup("normal", false);
    let talk = other_stop(&a, 2, EVENING, app::Error::Server(app::GEMINI));
    let p = fake(&a.scene.root);
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    let seen = cli.scan(cli.scope(), time(0.)).unwrap().items;
    assert!(
        seen.iter().all(|one| *one.conversation.id() != talk.id),
        "{seen:?}"
    );
    assert_eq!(seen.len(), 1);
}
