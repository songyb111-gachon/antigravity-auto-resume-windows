#[rustfmt::skip]
#[path="../../antigravity-io/tests/app/mod.rs"] mod app;
#[rustfmt::skip]
#[path="../../antigravity-io/tests/tables/mod.rs"] mod tables;
use antigravity_cli::{Cli, Program};
use app::{App, EVENING, MARK, P, Still, Talk};
use app_antigravity::{cli::run::RunAnswer, quota::QuotaReason};
use app_contract::{
    error::Answer,
    evidence::*,
    ids::*,
    kit::{KnownReply, World},
    spec::*,
    traits::*,
};
use serde_json::json;
use std::{
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
mod world {
    use super::*;
    pub struct Scene {
        pub root: PathBuf,
    }
    impl Scene {
        pub fn new(_: &str) -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .join("target/scratch")
                .join(antigravity_io::nonce().unwrap());
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }
        pub fn folders(&self) -> antigravity_io::relay::Folders {
            antigravity_io::relay::Folders::open(&self.root.join("relay")).unwrap()
        }
        pub fn at(&self, s: &str) -> PathBuf {
            self.root.join("relay").join(s)
        }
    }
    impl Drop for Scene {
        fn drop(&mut self) {
            for _ in 0..80 {
                if fs::remove_dir_all(&self.root).is_ok() || !self.root.exists() {
                    return;
                }
                thread::sleep(Duration::from_millis(25))
            }
            assert!(!self.root.exists());
        }
    }
}
const NOW: f64 = EVENING + 7200.;
static CLOCK: Still = Still(NOW);
fn time(n: f64) -> Time {
    Time::new(n).unwrap()
}
fn fake(root: &Path) -> Program {
    let expected = root.join("agy/bin/agy.exe");
    Program::locate(root, "", root, &root.join("product"), move |path, _| {
        path == expected
    })
    .unwrap()
}
fn setup(mode: &str, kit: bool) -> App {
    let a = App::new("cli");
    let root = &a.scene.root;
    for dir in ["agy/bin", "product", "work 한글"] {
        fs::create_dir_all(root.join(dir)).unwrap()
    }
    fs::copy(env!("CARGO_BIN_EXE_standin"), root.join("agy/bin/agy.exe")).unwrap();
    fs::write(root.join("mode"), mode).unwrap();
    a.summaries()
        .execute_batch("ALTER TABLE conversation_summaries ADD COLUMN app_data_dir TEXT")
        .unwrap();
    fs::create_dir_all(a.home().join("presence")).unwrap();
    for n in 1..=if kit { 6 } else { 1 } {
        let mut talk = Talk::stopped(n);
        talk.over =
            json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
        if n == 4 {
            talk.over["status"] = json!("UNKNOWN")
        }
        if n == 5 {
            talk.turn(EVENING + 90., "more", None)
        }
        a.write(&talk);
        if n == 3 {
            a.append(&talk.id, b"{\"type\":")
        }
        if n == 6 {
            fs::write(a.transcript(&talk.id), b"broken\n").unwrap()
        }
        fs::write(a.home().join(format!("presence/{}.lock", talk.id)), []).unwrap()
    }
    fs::rename(a.home(), a.home().with_file_name("antigravity-cli")).unwrap();
    fs::create_dir_all(a.home().join("conversations")).unwrap();
    a.summaries().execute_batch("CREATE TABLE conversation_summaries(conversation_id TEXT PRIMARY KEY,parent_conversation_id,nesting_depth,status,step_count,last_user_input_step_index,not_fully_idle,killed)").unwrap();
    a
}
const EVIDENCE: &[EvidenceId] = &[EvidenceId::lit("agy")];
fn route() -> RouteSpec {
    RouteSpec {
        id: RouteId::lit("cli"),
        surface: SurfaceId::lit("cli"),
        action: ActionKind::WriteRequest,
        lifetime: Lifetime::AtTheStop,
        as_argument: false,
        max_chars: 30100,
        time_left: None,
        evidence: EVIDENCE,
        ..tables::timed_spec().routes[0].clone()
    }
}
fn request(cli: &Cli, n: u32) -> CheckRequest {
    let id = app::id(n);
    CheckRequest {
        conversation: Conversation::new(cli.scope().clone(), id.clone()).unwrap(),
        stop: app::anchor(&id, 3),
        not_older_than: time(NOW),
    }
}
fn marker() -> Marker {
    Marker::read(P, MARK).unwrap()
}
fn prepare(cli: &Cli) -> Option<(Occurrence, Prepared)> {
    prepare_with(cli, marker())
}
fn prepare_with(cli: &Cli, proof: Marker) -> Option<(Occurrence, Prepared)> {
    try_prepare(cli, proof)?.ok()
}
/// `None` where the stop is not seen at all.
fn try_prepare(
    cli: &Cli,
    proof: Marker,
) -> Option<app_contract::error::Read<(Occurrence, Prepared)>> {
    let check = cli.check(&[request(cli, 1)]).pop().unwrap().unwrap();
    let seen = cli.scan(cli.scope(), time(0.)).unwrap();
    let occ = seen.items.into_iter().find_map(|s| match s.look {
        Look::Failure(f) => Some(f.occurrence),
        _ => None,
    })?;
    let now = time(NOW);
    let p = cli
        .prepare(&PrepareRequest {
            check: &check,
            cause: Cause::Stop(&occ),
            route: &route(),
            proof: &Proof::Marker(proof),
            reserved_at: now,
            not_before: now,
            now,
        })
        .map(|p| (occ.clone(), p));
    Some(p)
}
fn body(p: &Prepared) -> (String, String) {
    let Act::Write(write) = p.act() else { panic!() };
    let msg = format!("-\"계속\"\n{}\r\n{MARK}", "한".repeat(30000));
    (tables::filled(&write.body, &msg), msg)
}
fn wait_for(mut yes: impl FnMut() -> bool) {
    let start = Instant::now();
    while !yes() {
        assert!(start.elapsed() < Duration::from_secs(60));
        thread::sleep(Duration::from_millis(20))
    }
}
#[test]
fn usage() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let mut at = NOW;
    for (i, mode) in [
        "normal", "notice", "child", "login", "credits", "exit", "bom", "cp949", "both", "endless",
        "errors", "slow", "empty",
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(root.join("mode"), mode).unwrap();
        // `endless` and `errors` terminate themselves once the 256 KiB pipe cap closes their pipe;
        // only `slow` (60 s sleep) must hit the timeout, with generous headroom for startup on a busy PC.
        let limit = match mode {
            "slow" => Duration::from_secs(8),
            _ => Duration::from_secs(30),
        };
        let r = p.ask(time(at), limit);
        assert_eq!(fs::read(root.join("calls")).unwrap().len(), i + 1, "{mode}");
        let expected = match mode {
            "normal" | "notice" | "child" => Some(true),
            "empty" => Some(false),
            _ => None,
        };
        assert_eq!(
            r.pools().gemini.available,
            expected,
            "{mode} {:?}",
            r.pools()
        );
        if matches!(mode, "endless" | "errors") {
            assert_ne!(r.pools().gemini.reason, QuotaReason::AgyTimeout, "{mode}");
        }
        if mode == "slow" {
            assert_eq!(r.pools().gemini.reason, QuotaReason::AgyTimeout)
        }
        if mode == "credits" {
            assert_eq!(r.pools().gemini.reason, QuotaReason::AgyFailed)
        }
        if mode == "exit" {
            assert_eq!(
                p.ask(time(at + 299.), Duration::from_secs(1))
                    .pools()
                    .gemini
                    .reason,
                QuotaReason::AgyFailed,
                "the fourth failure in a row, and why"
            )
        }
        at += 400.;
    }
    assert_eq!(fs::read(root.join("calls")).unwrap().len(), 13);
    assert!(!root.join("survived").exists())
}
#[test]
fn search() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let bin = root.join("agy/bin");
    let fallback = root.join("fallback");
    fs::create_dir(&fallback).unwrap();
    let find = |local: &Path| {
        Program::locate(
            local,
            fallback.to_str().unwrap(),
            root,
            &root.join("product"),
            |_, _| true,
        )
    };
    for file in ["agy.cmd", "agy.bat", "other.exe"] {
        fs::write(fallback.join(file), []).unwrap()
    }
    assert!(find(&fallback).is_none());
    fs::write(fallback.join("agy.exe"), []).unwrap();
    assert_eq!(find(root).unwrap().path(), bin.join("agy.exe"));
    assert_eq!(find(&fallback).unwrap().path(), fallback.join("agy.exe"));
    assert!(Program::locate(root, "", root, &root.join("product"), |_, _| false).is_none())
}
#[test]
fn ordinary() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let p = fake(root);
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    let (stop, prepared) = prepare(&cli).unwrap();
    let (wire, msg) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared.clone(), wire.as_bytes()),
        RunAnswer::Accepted
    );
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.proven(&stop, &marker()).holds(|yes| *yes));
    assert_eq!(fs::read_to_string(root.join("received")).unwrap(), msg);
    assert!(prepare(&cli).is_none())
}
#[test]
fn refusals() {
    for mode in [
        "auto", "wrong", "model", "cwd", "held", "early", "old", "empty", "credits",
    ] {
        let a = setup(mode, false);
        let p = fake(&a.scene.root);
        let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
        assert!(prepare(&cli).is_none(), "{mode}");
        assert!(!a.scene.root.join("received").exists());
    }
}
#[test]
fn kit() {
    let a = setup("normal", true);
    let p = fake(&a.scene.root);
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    let spec = Spec {
        routes: Box::leak(Box::new([route()])),
        evidence: EVIDENCE,
        ..tables::SPEC
    };
    let q = |name| QuotaKey {
        pool: PoolId::lit(name),
        owner: Answer::of(None, "not_said"),
    };
    let reply = |bytes, receipt| KnownReply {
        route: route().id,
        reply: WireReply { bytes, exit: None },
        receipt,
    };
    let req = |n| request(&cli, n);
    let world = World {
        spec: &spec,
        edition: Edition::Standard,
        application: Application {
            reader: Some(&cli),
            meter: Some(&cli),
            sender: Some(&cli),
            ..Default::default()
        },
        scope: cli.scope().clone(),
        nowhere: app::scope(),
        since: time(0.),
        now: time(NOW),
        stopped: vec![req(1), req(2)],
        gaps: vec![req(3)],
        unclear: vec![req(4)],
        over: vec![req(5)],
        unreadable: vec![req(6).conversation],
        quotas: vec![q("gemini")],
        unread_quotas: vec![q("claude_gpt")],
        replies: vec![
            reply(b"accepted", Some(Receipt::Accepted(None))),
            reply(b"lost", None),
        ],
    };
    let faults = app_contract::kit::run(&world);
    assert!(faults.is_empty(), "{faults:?}")
}

#[test]
fn failed_turn_ended_at_uses_error_step_time() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let cli_home = root.join(".gemini/antigravity-cli");
    let mut talk = Talk::stopped(2);
    talk.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    let ours = format!("Go on. {MARK}");
    talk.turn(
        EVENING + 60.0,
        &ours,
        Some(app::Error::Limit(app::GEMINI, EVENING + 7200.0)),
    );
    // Write talk directly into the CLI store.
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
    a.put_summary(&summaries, &talk);
    fs::write(cli_home.join(format!("presence/{}.lock", talk.id)), []).unwrap();

    let p = fake(root);
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    let conv = Conversation::new(cli.scope().clone(), talk.id.clone()).unwrap();
    let turn = TurnId::read(P, app::event(&talk.id, talk.steps[4].index).as_str());
    let hist = cli
        .history(&HistoryRequest {
            proof: None,
            conversation: conv,
            after: app::anchor(&talk.id, 3),
            outcome_of: turn,
        })
        .unwrap();
    // Error step 5 was written at EVENING + 62.0 (user step 4 was at EVENING + 60.0).
    assert!(hist.outcome.holds(|end| {
        end.outcome == TurnOutcome::Failed && end.ended_at.holds(|at| *at == time(EVENING + 62.0))
    }));
}

#[path = "cases/crash.rs"]
mod crash;

#[path = "cases/retry.rs"]
mod retry;

#[path = "cases/locks_and_activity.rs"]
mod locks_and_activity;

#[path = "cases/process_handle.rs"]
mod process_handle;

#[path = "cases/model_and_hours.rs"]
mod model_and_hours;

#[path = "cases/mends.rs"]
mod mends;

#[path = "cases/replace_and_quota.rs"]
mod replace_and_quota;

#[path = "cases/as_python.rs"]
mod as_python;

#[path = "cases/reading.rs"]
mod reading;

#[path = "cases/conversations.rs"]
mod conversations;
