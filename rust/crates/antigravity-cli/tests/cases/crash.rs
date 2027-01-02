use super::*;
use std::process::Child;

pub(super) fn worker(root: &Path, phase: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash::worker_entry"])
        .env("FIXTURE_ROOT", root)
        .env("PHASE", phase)
        .env("PASSED_ON", "to the child")
        .creation_flags(0x08000000)
        .spawn()
        .unwrap()
}
pub(super) fn exit(child: &mut Child) -> i32 {
    wait_for(|| child.try_wait().unwrap().is_some());
    child.wait().unwrap().code().unwrap()
}
#[test]
fn worker_entry() {
    let Some(root) = std::env::var_os("FIXTURE_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    assert!(
        root.starts_with(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .join("target/scratch")
        )
    );
    let phase = std::env::var("PHASE").unwrap();
    let p = fake(&root);
    if phase == "ask" {
        let reading = p.ask(time(NOW), Duration::from_secs(25));
        std::process::exit(if reading.pools().gemini.available == Some(true) {
            41
        } else if reading.pools().gemini.reason == QuotaReason::AgyReadingPending {
            42
        } else {
            43
        });
    }
    let guard = |stop: &Occurrence| {
        if phase == "retry-claimed"
            && root
                .join("product")
                .join(format!("{}.2.claim", stop.failed()))
                .exists()
        {
            pause(&root);
        }
        if phase == "claimed"
            && root
                .join("product")
                .join(format!("{}.claim", stop.failed()))
                .exists()
        {
            std::process::exit(44)
        }
        true
    };
    let cli = Cli::open(&p, &CLOCK, &guard).unwrap();
    if phase == "refused" {
        assert!(prepare(&cli).is_none());
        pause(&root);
    }
    let (stop, prepared) = prepare(&cli).unwrap();
    if phase == "retry-prepared" {
        pause(&root);
    }
    if phase == "prepared" {
        std::process::exit(44)
    }
    let (wire, _) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    if phase == "retry-sent" {
        pause(&root);
    }
    if phase == "proof" {
        wait_for(|| cli.proven(&stop, &marker()).holds(|v| *v))
    }
    std::process::exit(44)
}
fn pause(root: &Path) -> ! {
    fs::write(root.join("paused"), []).unwrap();
    thread::sleep(Duration::from_secs(90));
    panic!("parent did not stop worker");
}

#[test]
fn kill_between_attempts_and_during_retry() {
    for phase in [
        "retry-claimed",
        "retry-prepared",
        "during-write",
        "retry-sent",
    ] {
        let a = setup("wrong", false);
        let root = &a.scene.root;
        let mut first = worker(root, "refused");
        let signal = root.join("paused");
        wait_for(|| signal.exists());
        first.kill().unwrap();
        first.wait().unwrap();
        fs::remove_file(&signal).unwrap();
        let writing = phase == "during-write";
        fs::write(root.join("mode"), if writing { phase } else { "lost" }).unwrap();
        let mut retry = worker(root, phase);
        wait_for(|| {
            if writing {
                root.join("partial").exists()
            } else {
                signal.exists()
            }
        });
        if phase == "retry-prepared" {
            let p = fake(root);
            let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
            assert!(prepare(&cli).is_none());
            assert_eq!(
                fs::File::open(root.join("product/run.guard"))
                    .unwrap_err()
                    .raw_os_error(),
                Some(32)
            );
        }
        retry.kill().unwrap();
        retry.wait().unwrap();
        fs::write(root.join("mode"), "normal").unwrap();
        let p = fake(root);
        let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
        assert!(prepare(&cli).is_none(), "{phase}");
        assert_eq!(
            fs::read(root.join("starts")).unwrap().len(),
            if phase == "retry-claimed" { 1 } else { 2 }
        );
    }
}

#[test]
fn concurrent() {
    let a = setup("pause", false);
    let root = &a.scene.root;
    let mut first = worker(root, "ask");
    wait_for(|| root.join("calls").exists());
    let err = fs::File::open(root.join("product/usage.guard")).unwrap_err();
    assert_eq!(err.raw_os_error(), Some(32));
    let mut second = worker(root, "ask");
    let answer = exit(&mut second);
    fs::write(root.join("resume"), []).unwrap();
    assert_eq!(answer, 42);
    assert_eq!(exit(&mut first), 41);
    assert_eq!(fs::read(root.join("calls")).unwrap(), b"x")
}
#[test]
fn restart() {
    for phase in [
        "claimed",
        "during-init",
        "prepared",
        "during-write",
        "lost",
        "proof",
    ] {
        let a = setup(phase, false);
        let root = &a.scene.root;
        let mut w = worker(root, phase);
        if phase.starts_with("during") {
            let path = root.join(if phase == "during-init" {
                "starts"
            } else {
                "partial"
            });
            wait_for(|| path.exists());
            w.kill().unwrap();
            w.wait().unwrap();
        } else {
            assert_eq!(exit(&mut w), 44, "{phase}")
        }
        fs::write(root.join("mode"), "normal").unwrap();
        let p = fake(root);
        let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
        assert!(prepare(&cli).is_none(), "{phase}");
        if phase == "claimed" {
            assert!(!root.join("starts").exists())
        } else {
            assert_eq!(fs::read(root.join("starts")).unwrap(), b"x", "{phase}")
        }
    }
}
#[test]
fn changed() {
    for mode in ["collision", "cancel", "bad-body", "later", "tree", "middle"] {
        let a = setup(mode, false);
        let root = &a.scene.root;
        let p = fake(root);
        let allowed = std::cell::Cell::new(true);
        let guard = |_: &Occurrence| allowed.get();
        let cli = Cli::open(&p, &CLOCK, &guard).unwrap();
        let (stop, prepared) = prepare(&cli).unwrap();
        let (mut wire, _) = body(&prepared);
        match mode {
            "collision" => fs::write(a.database(&app::id(1)), []).unwrap(),
            "cancel" => allowed.set(false),
            "bad-body" => wire = wire.replace(MARK, ""),
            "later" => {
                let path = a
                    .home()
                    .with_file_name("antigravity-cli")
                    .join(format!("conversations/{}.db", app::id(1)));
                let db = rusqlite::Connection::open(path).unwrap();
                db.execute_batch("insert into steps(idx,step_type,status) values(4,14,3)")
                    .unwrap();
            }
            "tree" => {
                // It ends by itself only after a minute, so what ends it sooner is the run being dropped.
                let started = root.join("descendant-started");
                wait_for(|| fs::read(&started).is_ok_and(|pid| !pid.is_empty()));
                let grand = process_handle::ProcHandle::from_pid_file(&started);
                grand.assert_alive();
                cli.drop_prepared(prepared);
                grand.assert_exited();
                assert!(!root.join("survived").exists());
                continue;
            }
            _ => (),
        }
        let result = cli.write_once(prepared, wire.as_bytes());
        if mode == "middle" {
            assert!(matches!(result, RunAnswer::Unknown | RunAnswer::Accepted))
        } else {
            assert_eq!(result, RunAnswer::Refused, "{mode}")
        }
        assert!(cli.proven(&stop, &marker()).why_unknown().is_some());
        assert!(!root.join("received").exists())
    }
}
