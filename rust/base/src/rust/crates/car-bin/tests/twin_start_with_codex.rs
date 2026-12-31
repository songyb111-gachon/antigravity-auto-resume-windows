//! Rust twin of what seat amend dropped from tests/test_start_with_codex.py on the Rust core (tests/tag_amendments.json
//! class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01): PlugReasonTests `test_the_mcp_server_asks_for_the_look`
//! (`threading.Thread`'s kwargs: `confirm_seconds=codexstart.CONFIRM_SECONDS`), StarterThreadTests
//! `test_the_start_for_codex_thread_is_a_daemon` (the thread is named "start-for-codex" and is a daemon: a finished
//! server waits STARTER_GRACE_SECONDS for the start and never more) and SurfaceTests
//! `test_the_mcp_server_starts_it_only_for_an_installation` (one start, with the resolved home; none for a checkout).
//! They read a Python thread object and a patched `Control.start_for_codex` the Rust core does not have.
//!
//! * PlugReasonTests is held on car-bin's MCP role's source (src/roles.rs `mcp`) and car-control's constants: only for an
//!   installation the start runs on a thread of its own beside the handshake and asks
//!   `start_for_codex(CONFIRM_SECONDS)` (8 s, the reference's).
//! * The other two run the MCP role in process on tests/twin_machine's host (seat heldfix): the host writes down the
//!   thread each start for Codex asks its first question on (`process_context`) and can make that question slow, and
//!   the log a start writes its line through (the host is asked whether it is a link first) names the home it was made for.

mod twin_machine;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use car_bin::cli::{Io, Machine};
use twin_machine::{Knobs, Recording, fresh, guards, machine};

fn held() -> std::sync::MutexGuard<'static, ()> {
    twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// `codex-auto-resume-mcp <words>` in process, its input at an end at once: (code, how long it took).
fn mcp(machine: &Machine, words: &[&str]) -> (i32, Duration) {
    let all: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    let began = Instant::now();
    let code = car_bin::roles::mcp(machine, &all, &mut io, &mut std::io::empty());
    (code, began.elapsed())
}

/// A home whose logs folder is there (the codex-start log is written only into a folder that exists).
fn with_logs(machine: &Machine, home: Option<&str>) {
    let paths = machine.paths(home).expect("the paths");
    std::fs::create_dir_all(Path::new(&paths.codex_start_log).parent().unwrap()).unwrap();
}

/// The lines of the codex-start log of `home` (none where it was never written).
fn start_lines(machine: &Machine, home: Option<&str>) -> Vec<String> {
    let paths = machine.paths(home).expect("the paths");
    std::fs::read_to_string(&paths.codex_start_log)
        .map(|found| found.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The start's lines in `home`'s log, waited for up to `seconds`.
fn start_lines_within(machine: &Machine, home: &str, seconds: f64) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    loop {
        let found = start_lines(machine, Some(home));
        if !found.is_empty() || Instant::now() > deadline {
            return found;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_mcp_role_asks_for_the_look_on_its_own_thread_and_waits_the_grace_at_most() {
    assert_eq!(car_control::codexstart::CONFIRM_SECONDS, 8.0);
    assert_eq!(car_control::mcp::server::STARTER_GRACE_SECONDS, 3.0);
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("roles.rs"),
    )
    .expect("car-bin's roles.rs");
    let start = source.find("pub fn mcp(").expect("the MCP role");
    let body = &source[start..];
    let body = &body[..body.find("\n}\n").expect("its end")];
    let spawned = body
        .find("spawn_deep(")
        .expect("the start runs on a thread of its own");
    let asked = body
        .find("starter.start_for_codex(car_control::codexstart::CONFIRM_SECONDS)")
        .expect("it asks for the look, with CONFIRM_SECONDS");
    let served = body
        .find(".serve(stdin, io.out)")
        .expect("the server serves");
    let waited = body
        .find("recv_timeout(")
        .expect("a finished server waits with a timeout");
    assert!(spawned < asked && asked < served && served < waited);
    assert!(
        body[waited..].contains("car_control::mcp::server::STARTER_GRACE_SECONDS"),
        "the grace, never more"
    );
    assert!(
        !body.contains(".join()"),
        "never an unbounded wait for the start"
    );
    assert!(
        body[..spawned].contains("home.is_some().then("),
        "only for an installation (a home)"
    );
}

#[test]
fn the_start_for_codex_thread_is_named_and_the_finished_server_waits_the_grace_at_most() {
    let _one = held();
    let place = guards("startwith");
    let home = text(&fresh(&place, "slow-start"));
    let host = Knobs::new();
    // A start for Codex that takes longer than the grace: the server, done at once, must not wait it out.
    *host.context_delay.lock().unwrap() = Some(Duration::from_secs(6));
    let made = machine(
        Arc::clone(&host),
        Recording::new(),
        car_watcher::api::null,
        &[],
    );
    with_logs(&made, Some(&home));
    let (code, took) = mcp(&made, &["--home", &home]);
    assert_eq!(code, 0);
    assert_eq!(
        *host.contexts.lock().unwrap(),
        vec![Some("start-for-codex".to_owned())],
        "the start runs on a thread of its own, named as the reference names it"
    );
    assert!(
        took >= Duration::from_secs_f64(2.5) && took < Duration::from_secs_f64(5.0),
        "the finished server waits STARTER_GRACE_SECONDS for the start, never more: {took:?}"
    );
    assert!(
        start_lines(&made, Some(&home)).is_empty(),
        "the start had not finished when the server ended"
    );
    // The start goes on without the server and still says its line.
    let lines = start_lines_within(&made, &home, 10.0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    twin_machine::nothing_else_reached(&place);
}

#[test]
fn the_mcp_server_starts_it_only_for_an_installation() {
    let _one = held();
    let place = guards("startwith");
    let home = fresh(&place, "installed");
    let host = Knobs::new();
    let made = machine(
        Arc::clone(&host),
        Recording::new(),
        car_watcher::api::null,
        &[],
    );
    // The home as given is a spelling of it that is not its resolved one (as TEMP's 8.3 spelling is on a runner): the
    // start is made for `Path(home).resolve()`, the tag's `calls == [Path(home).resolve()]`.
    let given = format!(r"{}\.\..\installed", text(&home));
    let resolved = text(&std::fs::canonicalize(&home).unwrap());
    let resolved = resolved
        .strip_prefix(r"\\?\")
        .expect("canonicalize's verbatim prefix")
        .to_owned();
    assert_ne!(given, resolved);
    with_logs(&made, Some(&given));
    let (code, _) = mcp(&made, &["--home", &given]);
    assert_eq!(code, 0);
    assert_eq!(host.contexts.lock().unwrap().len(), 1, "one start");
    let lines = start_lines_within(&made, &resolved, 10.0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("] pid "), "{lines:?}");
    // The log the start wrote its line through names the home it was made for: the resolved one, not the given spelling.
    let wanted = format!(r"{resolved}\logs\codex-start.log").to_lowercase();
    let written: Vec<String> = host
        .start_logs
        .lock()
        .unwrap()
        .iter()
        .map(|each| each.to_lowercase())
        .collect();
    assert!(!written.is_empty(), "the start wrote its line");
    assert!(
        written.iter().all(|each| *each == wanted),
        "made for the resolved home {wanted}: {written:?}"
    );

    // A source checkout: the project root is not an installation's app folder, and no --home is given.
    let checkout = fresh(&place, "checkout");
    let host = Knobs::new();
    let mut made = machine(
        Arc::clone(&host),
        Recording::new(),
        car_watcher::api::null,
        &[],
    );
    made.project_root = text(&checkout);
    assert_eq!(car_config::paths::installed_home(&made.project_root), None);
    let default = made.paths(None).expect("the default home").home;
    // The place as the product spells a home it resolves (the long spelling), or TEMP's own (8.3 on a runner: RUNNER~1).
    let long = text(&std::fs::canonicalize(&place).unwrap());
    let long = long.strip_prefix(r"\\?\").unwrap_or(&long).to_lowercase();
    let spelled = default.to_lowercase();
    assert!(
        spelled.starts_with(&text(&place).to_lowercase()) || spelled.starts_with(&long),
        "the default home is the scratch place's: {default}"
    );
    with_logs(&made, None);
    let before = start_lines(&made, None);
    let (code, _) = mcp(&made, &[]);
    assert_eq!(code, 0);
    std::thread::sleep(Duration::from_millis(300));
    assert!(host.contexts.lock().unwrap().is_empty(), "no start");
    assert_eq!(start_lines(&made, None), before, "nothing was started");
    twin_machine::nothing_else_reached(&place);
}
